use super::DialogsState;
use crate::domain::entities::format_bytes;
use crate::infrastructure::lan_transfer::{
    DEFAULT_PC_TCP_PORT, DiscoveredPeer, LanEvent, LanInterfaceOption, PcLanServiceHandle,
    PhoneHttpServerHandle, QrMatrix, build_qr_matrix, format_wifi_qr_payload,
    is_firewall_configured, list_lan_ipv4_candidates, request_open_windows_firewall,
    send_files_to_peer, start_pc_lan_service, start_phone_http_server,
};
use crate::presentation::theme::C;
use crate::presentation::widgets::steam_button::{SteamIcon, SteamStyle, steam_button_with_icon};
use eframe::egui::{self, Color32, Pos2, Rect, Vec2};
use jwalk::WalkDir;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct LanTransferUiState {
    pub tab: usize, // 0 = Phone QR, 1 = PC-to-PC
    pub recv_dir: String,
    pub wifi_ssid: String,
    pub wifi_pass: String,
    pub show_wifi_qr: bool,
    pub wifi_qr: Option<QrMatrix>,
    pub lan_ifaces: Vec<LanInterfaceOption>,
    pub selected_ip_idx: usize,
    pub user_stopped_http: bool,
    pub firewall_checked: bool,
    pub firewall_ok: bool,
    pub firewall_rx: Option<mpsc::Receiver<bool>>,

    pub http_server: Option<PhoneHttpServerHandle>,
    pub pc_service: Option<PcLanServiceHandle>,
    pub event_rx: Option<mpsc::Receiver<LanEvent>>,
    pub event_tx: Option<mpsc::Sender<LanEvent>>,

    pub peers: Vec<DiscoveredPeer>,
    pub selected_peer_idx: Option<usize>,
    pub manual_peer_addr: String,
    pub send_source_path: String,
    pub send_files_list: Vec<PathBuf>,
    pub sending_busy: bool,
    pub status_line: String,
    pub received_count: usize,
    pub received_bytes: u64,
    pub log_lines: Vec<String>,
}

impl LanTransferUiState {
    pub fn ensure_channel(&mut self) -> mpsc::Sender<LanEvent> {
        if let Some(tx) = &self.event_tx {
            return tx.clone();
        }
        let (tx, rx) = mpsc::channel();
        self.event_tx = Some(tx.clone());
        self.event_rx = Some(rx);
        tx
    }

    pub fn trigger_firewall_check(&mut self) {
        let (tx, rx) = mpsc::channel();
        self.firewall_rx = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(is_firewall_configured());
        });
    }

    pub fn stop_all(&mut self) {
        if let Some(mut srv) = self.http_server.take() {
            srv.stop();
        }
        if let Some(mut pc) = self.pc_service.take() {
            pc.stop();
        }
        self.user_stopped_http = false;
        self.firewall_checked = false;
    }

    pub fn poll_events(&mut self) {
        if let Some(rx) = &self.firewall_rx
            && let Ok(ok) = rx.try_recv()
        {
            self.firewall_ok = ok;
            self.firewall_checked = true;
            self.firewall_rx = None;
        }
        let events: Vec<_> = self
            .event_rx
            .as_ref()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default();
        for ev in events {
            match ev {
                LanEvent::ServerStarted { url, .. } => {
                    self.status_line = format!("Приём активен: {url}");
                    self.push_log(format!("Запущен приём с телефона: {url}"));
                }
                LanEvent::IncomingStarted {
                    source,
                    file_name,
                    total_bytes,
                } => {
                    self.status_line = format!(
                        "Приём от {source}: {file_name} ({})",
                        format_bytes(total_bytes)
                    );
                }
                LanEvent::IncomingProgress {
                    file_name,
                    received_bytes,
                    total_bytes,
                } => {
                    let pct = if total_bytes > 0 {
                        (received_bytes as f64 / total_bytes as f64) * 100.0
                    } else {
                        100.0
                    };
                    self.status_line = format!("Приём {file_name}: {pct:.1}%");
                }
                LanEvent::IncomingCompleted {
                    source,
                    saved_path,
                    size,
                    verified_blake3,
                } => {
                    self.received_count += 1;
                    self.received_bytes = self.received_bytes.saturating_add(size);
                    let tag = if verified_blake3 {
                        "BLAKE3 OK"
                    } else {
                        "размер OK"
                    };
                    let name = saved_path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("файл");
                    self.status_line = format!("Принят: {name} ({tag})");
                    self.push_log(format!(
                        "[{source}] {name} ({}, {tag})",
                        format_bytes(size)
                    ));
                }
                LanEvent::IncomingFailed { file_name, reason } => {
                    self.push_log(format!("Ошибка приёма {file_name}: {reason}"));
                }
                LanEvent::OutgoingProgress {
                    file_name,
                    sent_files,
                    total_files,
                } => {
                    self.status_line =
                        format!("Отправка ({sent_files}/{total_files}): {file_name}");
                }
                LanEvent::OutgoingCompleted {
                    peer_name,
                    files_sent,
                    bytes_sent,
                    errors,
                } => {
                    self.sending_busy = false;
                    self.status_line = format!(
                        "Отправлено на {peer_name}: {files_sent} файлов ({}), ошибок: {errors}",
                        format_bytes(bytes_sent)
                    );
                    self.push_log(self.status_line.clone());
                }
                LanEvent::PeerUpdated(peer) => {
                    if let Some(existing) = self
                        .peers
                        .iter_mut()
                        .find(|p| p.ip == peer.ip && p.tcp_port == peer.tcp_port)
                    {
                        existing.name = peer.name;
                        existing.last_seen = peer.last_seen;
                    } else {
                        self.peers.push(peer);
                    }
                }
                LanEvent::Error(err) => {
                    self.sending_busy = false;
                    self.status_line = format!("Ошибка: {err}");
                    self.push_log(format!("Ошибка: {err}"));
                }
            }
        }
        self.peers
            .retain(|p| p.last_seen.elapsed() < Duration::from_secs(12));
    }

    fn push_log(&mut self, line: String) {
        self.log_lines.push(line);
        if self.log_lines.len() > 200 {
            let drain = self.log_lines.len() - 200;
            self.log_lines.drain(0..drain);
        }
    }
}

fn draw_qr_widget(ui: &mut egui::Ui, qr: &QrMatrix, target_px: f32) {
    let quiet = 3usize;
    let total_modules = qr.width + quiet * 2;
    let cell = (target_px / total_modules as f32).floor().max(3.0);
    let side = cell * total_modules as f32;
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 6.0, Color32::WHITE);
    let dark = Color32::BLACK;
    for r in 0..qr.width {
        for c in 0..qr.width {
            if qr.modules[r * qr.width + c] {
                let x = rect.min.x + (c + quiet) as f32 * cell;
                let y = rect.min.y + (r + quiet) as f32 * cell;
                painter.rect_filled(
                    Rect::from_min_size(Pos2::new(x, y), Vec2::splat(cell)),
                    0.0,
                    dark,
                );
            }
        }
    }
}

fn parse_manual_peer(raw: &str) -> Option<DiscoveredPeer> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (ip, port) = if let Some((h, p)) = trimmed.rsplit_once(':') {
        let port = p.trim().parse::<u16>().ok()?;
        (h.trim().to_owned(), port)
    } else {
        (trimmed.to_owned(), DEFAULT_PC_TCP_PORT)
    };
    if ip.is_empty() {
        return None;
    }
    Some(DiscoveredPeer {
        name: format!("ПК ({ip})"),
        ip,
        tcp_port: port,
        last_seen: Instant::now(),
    })
}

impl DialogsState {
    pub fn show_lan_transfer_dialog(&mut self, ctx: &egui::Context, default_dir: &str) {
        if !self.show_lan_transfer {
            return;
        }
        if self.lan_transfer.recv_dir.trim().is_empty() {
            self.lan_transfer.recv_dir = if !default_dir.trim().is_empty() {
                default_dir.to_owned()
            } else if std::path::Path::new(r"D:\").exists() {
                r"D:\Принято_по_WiFi".to_owned()
            } else if let Some(home) = std::env::var_os("USERPROFILE") {
                PathBuf::from(home)
                    .join("Pictures")
                    .join("Принято_по_WiFi")
                    .to_string_lossy()
                    .into_owned()
            } else {
                r"C:\Принято_по_WiFi".to_owned()
            };
        }
        if self.lan_transfer.lan_ifaces.is_empty() {
            self.lan_transfer.lan_ifaces = list_lan_ipv4_candidates();
        }
        if !self.lan_transfer.firewall_checked && self.lan_transfer.firewall_rx.is_none() {
            self.lan_transfer.trigger_firewall_check();
        }

        self.lan_transfer.poll_events();

        if self.lan_transfer.http_server.is_some()
            || self.lan_transfer.pc_service.is_some()
            || self.lan_transfer.sending_busy
            || self.lan_transfer.firewall_rx.is_some()
        {
            ctx.request_repaint_after(Duration::from_millis(180));
        }

        let mut open = self.show_lan_transfer;
        let max_size = (ctx.screen_rect().size() - egui::Vec2::splat(24.0)).max(egui::Vec2::new(400.0, 300.0));
        let win_size = Vec2::new(780.0_f32.min(max_size.x), 620.0_f32.min(max_size.y));
        egui::Window::new("WI-FI ПЕРЕДАЧА (ПК / ТЕЛЕФОН) — 1-В-1 БЕЗ ПОТЕРЬ")
            .open(&mut open)
            .order(egui::Order::Foreground)
            .movable(false)
            .collapsible(false)
            .fixed_size(win_size)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("lan_transfer_body_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let t0 = steam_button_with_icon(
                        ui,
                        "С телефона (QR-код)",
                        SteamIcon::Bolt,
                        if self.lan_transfer.tab == 0 {
                            SteamStyle::Brass
                        } else {
                            SteamStyle::Dark
                        },
                        Vec2::new(240.0, 28.0),
                        true,
                    );
                    if t0.clicked() {
                        self.lan_transfer.tab = 0;
                    }
                    let t1 = steam_button_with_icon(
                        ui,
                        "ПК <-> ПК (1-В-1)",
                        SteamIcon::Gear,
                        if self.lan_transfer.tab == 1 {
                            SteamStyle::Brass
                        } else {
                            SteamStyle::Dark
                        },
                        Vec2::new(240.0, 28.0),
                        true,
                    );
                    if t1.clicked() {
                        self.lan_transfer.tab = 1;
                    }
                });
                ui.separator();

                // Windows Firewall status & 1-click helper bar
                ui.horizontal(|ui| {
                    if !self.lan_transfer.firewall_checked {
                        ui.label(
                            egui::RichText::new("Проверка Брандмауэра Windows...")
                                .size(11.0)
                                .color(C::TXT_DIM),
                        );
                    } else if self.lan_transfer.firewall_ok {
                        ui.label(
                            egui::RichText::new("Брандмауэр Windows: порты Wi-Fi открыты (45777–45779)")
                                .size(11.5)
                                .color(C::LED_GREEN),
                        );
                    } else {
                        ui.label(
                            egui::RichText::new(
                                "Если телефон не открывает ссылку — разрешите порты в Брандмауэре Windows:",
                            )
                            .size(11.5)
                            .color(C::LED_AMBER),
                        );
                        if steam_button_with_icon(
                            ui,
                            "Разрешить в Брандмауэре",
                            SteamIcon::Check,
                            SteamStyle::Green,
                            Vec2::new(190.0, 23.0),
                            true,
                        )
                        .clicked()
                        {
                            match request_open_windows_firewall() {
                                Ok(()) => {
                                    self.lan_transfer.push_log(
                                        "Запрос на открытие портов 45777–45779 в Брандмауэре Windows отправлен."
                                            .to_owned(),
                                    );
                                    self.lan_transfer.firewall_checked = false;
                                    self.lan_transfer.trigger_firewall_check();
                                }
                                Err(err) => {
                                    self.lan_transfer.push_log(format!("Брандмауэр: {err}"));
                                }
                            }
                        }
                    }
                });
                ui.add_space(4.0);

                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Папка сохранения:").color(C::TXT_CREAM));
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut self.lan_transfer.recv_dir)
                                .desired_width(330.0),
                        )
                        .changed()
                    {
                        let p = PathBuf::from(self.lan_transfer.recv_dir.trim());
                        if let Some(srv) = &self.lan_transfer.http_server {
                            srv.set_dest_dir(p.clone());
                        }
                        if let Some(pc) = &self.lan_transfer.pc_service {
                            pc.set_dest_dir(p);
                        }
                    }
                    if steam_button_with_icon(
                        ui,
                        "Выбрать",
                        SteamIcon::Folder,
                        SteamStyle::Dark,
                        Vec2::new(96.0, 24.0),
                        true,
                    )
                    .on_hover_text("Выбрать папку на компьютере, куда будут сохраняться принятые по Wi-Fi фото и видео.")
                    .clicked()
                        && let Some(dir) = rfd::FileDialog::new().pick_folder()
                    {
                        self.lan_transfer.recv_dir = dir.to_string_lossy().into_owned();
                        if let Some(srv) = &self.lan_transfer.http_server {
                            srv.set_dest_dir(dir.clone());
                        }
                        if let Some(pc) = &self.lan_transfer.pc_service {
                            pc.set_dest_dir(dir);
                        }
                    }
                    if steam_button_with_icon(
                        ui,
                        "Открыть папку",
                        SteamIcon::FolderOpen,
                        SteamStyle::Teal,
                        Vec2::new(132.0, 24.0),
                        !self.lan_transfer.recv_dir.trim().is_empty(),
                    )
                    .on_hover_text("Сразу открыть папку с принятыми по Wi-Fi фотографиями и видео в Проводнике Windows.")
                    .clicked()
                    {
                        let dir = PathBuf::from(self.lan_transfer.recv_dir.trim());
                        let _ = std::fs::create_dir_all(&dir);
                        #[cfg(windows)]
                        {
                            let _ = std::process::Command::new("explorer").arg(&dir).spawn();
                        }
                    }
                });
                ui.add_space(6.0);

                if self.lan_transfer.tab == 0 {
                    ui.label(
                        egui::RichText::new(
                            "Подключите телефон и ПК к одному Wi-Fi роутеру и наведите камеру телефона на QR-код (приложение на телефон не нужно). Файлы передаются 1-в-1 без сжатия.",
                        )
                        .size(11.5)
                        .color(C::TXT_PARCH),
                    );
                    ui.add_space(4.0);

                    if self.lan_transfer.lan_ifaces.len() > 1 {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Сеть ПК (Wi-Fi IP):").color(C::TXT_CREAM));
                            let cur_label = self
                                .lan_transfer
                                .lan_ifaces
                                .get(self.lan_transfer.selected_ip_idx)
                                .map_or_else(
                                    || "Авто".to_owned(),
                                    |o| format!("{} ({})", o.ip, o.name),
                                );
                            let mut switched_ip = None;
                            egui::ComboBox::from_id_salt("lan_ip_picker_phone")
                                .selected_text(cur_label)
                                .show_ui(ui, |ui| {
                                    for (i, opt) in self.lan_transfer.lan_ifaces.iter().enumerate() {
                                        if ui
                                            .selectable_value(
                                                &mut self.lan_transfer.selected_ip_idx,
                                                i,
                                                format!("{} ({})", opt.ip, opt.name),
                                            )
                                            .clicked()
                                        {
                                            switched_ip = Some(opt.ip.clone());
                                        }
                                    }
                                });
                            if let Some(ip) = switched_ip
                                && let Some(srv) = &mut self.lan_transfer.http_server
                            {
                                srv.switch_ip(&ip);
                            }
                        });
                    }

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            if let Some(srv) = &self.lan_transfer.http_server {
                                ui.label(
                                    egui::RichText::new("1. Наведите камеру телефона на QR-код:")
                                        .strong()
                                        .color(C::TXT_GOLD),
                                );
                                ui.add_space(4.0);
                                if let Some(qr) = &srv.qr {
                                    draw_qr_widget(ui, qr, 210.0);
                                }
                                ui.add_space(4.0);
                                ui.label(
                                    egui::RichText::new(&srv.url)
                                        .size(11.5)
                                        .strong()
                                        .color(C::LED_TEAL),
                                );
                                ui.add_space(4.0);
                                let url_clone = srv.url.clone();
                                ui.horizontal(|ui| {
                                    if steam_button_with_icon(
                                        ui,
                                        "Копировать ссылку",
                                        SteamIcon::Scroll,
                                        SteamStyle::Dark,
                                        Vec2::new(148.0, 24.0),
                                        true,
                                    )
                                    .clicked()
                                    {
                                        ui.ctx().copy_text(url_clone.clone());
                                        self.lan_transfer.status_line =
                                            "Ссылка скопирована в буфер обмена.".to_owned();
                                    }
                                    if steam_button_with_icon(
                                        ui,
                                        "Тест в браузере",
                                        SteamIcon::Eye,
                                        SteamStyle::Teal,
                                        Vec2::new(136.0, 24.0),
                                        true,
                                    )
                                    .clicked()
                                    {
                                        #[cfg(windows)]
                                        {
                                            use std::os::windows::process::CommandExt;
                                            let _ = std::process::Command::new("cmd")
                                                .args(["/C", "start", "", &url_clone])
                                                .creation_flags(0x0800_0000)
                                                .spawn();
                                        }
                                    }
                                });
                                if self.lan_transfer.firewall_checked
                                    && !self.lan_transfer.firewall_ok
                                {
                                    ui.add_space(4.0);
                                    ui.label(
                                        egui::RichText::new(
                                            "Внимание: Брандмауэр Windows может блокировать телефон. Нажмите «Разрешить в Брандмауэре» выше.",
                                        )
                                        .size(11.0)
                                        .color(C::LED_AMBER),
                                    );
                                }
                                ui.add_space(4.0);
                                if steam_button_with_icon(
                                    ui,
                                    "ОСТАНОВИТЬ ПРИЁМ",
                                    SteamIcon::Stop,
                                    SteamStyle::Red,
                                    Vec2::new(190.0, 25.0),
                                    true,
                                )
                                .clicked()
                                    && let Some(mut srv) = self.lan_transfer.http_server.take()
                                {
                                    srv.stop();
                                    self.lan_transfer.user_stopped_http = true;
                                    self.lan_transfer.status_line =
                                        "Приём с телефона остановлен.".to_owned();
                                }
                            } else {
                                ui.label(
                                    egui::RichText::new("Сервер выключен (запускается только по вашему нажатию).")
                                        .color(C::TXT_CREAM),
                                );
                                ui.add_space(6.0);
                                if steam_button_with_icon(
                                    ui,
                                    "ВКЛЮЧИТЬ ПРИЁМ И ПОКАЗАТЬ QR",
                                    SteamIcon::Play,
                                    SteamStyle::Green,
                                    Vec2::new(260.0, 30.0),
                                    true,
                                )
                                .clicked()
                                {
                                    self.lan_transfer.user_stopped_http = false;
                                    let tx = self.lan_transfer.ensure_channel();
                                    let dst = PathBuf::from(self.lan_transfer.recv_dir.trim());
                                    let pref_ip = self
                                        .lan_transfer
                                        .lan_ifaces
                                        .get(self.lan_transfer.selected_ip_idx)
                                        .map(|o| o.ip.as_str());
                                    match start_phone_http_server(dst, pref_ip, tx) {
                                        Ok(srv) => {
                                            self.lan_transfer.http_server = Some(srv);
                                        }
                                        Err(err) => {
                                            self.lan_transfer.status_line =
                                                format!("Ошибка запуска: {err}");
                                        }
                                    }
                                }
                            }
                        });

                        ui.add_space(24.0);
                        ui.vertical(|ui| {
                            ui.checkbox(
                                &mut self.lan_transfer.show_wifi_qr,
                                "Показать QR подключения к домашнему Wi-Fi",
                            );
                            if self.lan_transfer.show_wifi_qr {
                                ui.horizontal(|ui| {
                                    ui.label("Сеть (SSID):");
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.lan_transfer.wifi_ssid)
                                            .desired_width(150.0),
                                    );
                                });
                                ui.horizontal(|ui| {
                                    ui.label("Пароль:");
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.lan_transfer.wifi_pass)
                                            .password(true)
                                            .desired_width(150.0),
                                    );
                                });
                                if !self.lan_transfer.wifi_ssid.trim().is_empty()
                                    && steam_button_with_icon(
                                        ui,
                                        "Сформировать Wi-Fi QR",
                                        SteamIcon::Refresh,
                                        SteamStyle::Dark,
                                        Vec2::new(185.0, 24.0),
                                        true,
                                    )
                                    .clicked()
                                {
                                    let payload = format_wifi_qr_payload(
                                        self.lan_transfer.wifi_ssid.trim(),
                                        &self.lan_transfer.wifi_pass,
                                    );
                                    self.lan_transfer.wifi_qr = build_qr_matrix(&payload);
                                }
                                if let Some(wqr) = &self.lan_transfer.wifi_qr {
                                    ui.add_space(4.0);
                                    draw_qr_widget(ui, wqr, 160.0);
                                }
                            } else {
                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new("Как передать фото с телефона:")
                                        .strong()
                                        .color(C::TXT_GOLD),
                                );
                                ui.label(
                                    egui::RichText::new(
                                        "1. Откройте камеру iPhone или Android.\n\
                                         2. Наведите на QR-код слева и нажмите на ссылку.\n\
                                         3. Выберите фото/видео и нажмите «Отправить».\n\
                                         4. Файлы сразу появятся в папке сохранения.\n\n\
                                         Совет: можно также просто ввести адрес\n\
                                         в браузере телефона (даже без хвоста /s/...).",
                                    )
                                    .size(11.5)
                                    .color(C::TXT_PARCH),
                                );
                            }
                        });
                    });
                } else {
                    if let Some(pc) = &self.lan_transfer.pc_service {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "Ваш ПК в сети: {} ({}:{}) — приём 1-в-1 с проверкой BLAKE3 включён.",
                                    pc.machine_name, pc.local_ip, pc.tcp_port
                                ))
                                .color(C::LED_GREEN),
                            );
                        });
                    } else {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("Поиск и приём ПК <-> ПК выключен.")
                                    .color(C::TXT_CREAM),
                            );
                            if steam_button_with_icon(
                                ui,
                                "Включить поиск и приём ПК",
                                SteamIcon::Play,
                                SteamStyle::Green,
                                Vec2::new(230.0, 26.0),
                                true,
                            )
                            .clicked()
                            {
                                let tx = self.lan_transfer.ensure_channel();
                                let dst = PathBuf::from(self.lan_transfer.recv_dir.trim());
                                match start_pc_lan_service(dst, tx) {
                                    Ok(svc) => {
                                        self.lan_transfer.status_line = format!(
                                            "Поиск ПК в сети активен ({}:{})",
                                            svc.local_ip, svc.tcp_port
                                        );
                                        self.lan_transfer.pc_service = Some(svc);
                                    }
                                    Err(err) => {
                                        self.lan_transfer.status_line = format!("Ошибка: {err}");
                                    }
                                }
                            }
                        });
                    }
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("Найденные ПК с программой в локальной сети:")
                            .strong()
                            .color(C::TXT_GOLD),
                    );
                    if self.lan_transfer.peers.is_empty() {
                        ui.label(
                            egui::RichText::new("Пока никого не найдено (откройте окно «Wi-Fi Передача» на втором ПК или введите его IP ниже)...")
                                .color(C::TXT_CREAM),
                        );
                    } else {
                        for (idx, p) in self.lan_transfer.peers.iter().enumerate() {
                            let selected = self.lan_transfer.selected_peer_idx == Some(idx);
                            if ui
                                .selectable_label(
                                    selected,
                                    format!("{} ({}:{})", p.name, p.ip, p.tcp_port),
                                )
                                .clicked()
                            {
                                self.lan_transfer.selected_peer_idx = Some(idx);
                            }
                        }
                    }

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Или введите IP:порт второго ПК:")
                                .color(C::TXT_CREAM),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut self.lan_transfer.manual_peer_addr)
                                .hint_text(format!("напр. 192.168.31.50:{DEFAULT_PC_TCP_PORT}"))
                                .desired_width(220.0),
                        );
                    });

                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label("Что отправить:");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.lan_transfer.send_source_path)
                                .hint_text("Выберите папку или отдельные файлы...")
                                .desired_width(300.0),
                        );
                        if steam_button_with_icon(
                            ui,
                            "Папку",
                            SteamIcon::Folder,
                            SteamStyle::Dark,
                            Vec2::new(90.0, 24.0),
                            !self.lan_transfer.sending_busy,
                        )
                        .clicked()
                            && let Some(dir) = rfd::FileDialog::new().pick_folder()
                        {
                            self.lan_transfer.send_files_list.clear();
                            self.lan_transfer.send_source_path =
                                dir.to_string_lossy().into_owned();
                        }
                        if steam_button_with_icon(
                            ui,
                            "Файлы",
                            SteamIcon::Scroll,
                            SteamStyle::Dark,
                            Vec2::new(90.0, 24.0),
                            !self.lan_transfer.sending_busy,
                        )
                        .clicked()
                            && let Some(files) = rfd::FileDialog::new().pick_files()
                        {
                            self.lan_transfer.send_source_path =
                                format!("Выбрано файлов: {}", files.len());
                            self.lan_transfer.send_files_list = files;
                        }
                    });

                    ui.add_space(6.0);
                    let target_peer = self
                        .lan_transfer
                        .selected_peer_idx
                        .and_then(|idx| self.lan_transfer.peers.get(idx).cloned())
                        .or_else(|| parse_manual_peer(&self.lan_transfer.manual_peer_addr));
                    let has_payload = !self.lan_transfer.send_files_list.is_empty()
                        || PathBuf::from(self.lan_transfer.send_source_path.trim()).is_dir();
                    let can_send =
                        !self.lan_transfer.sending_busy && target_peer.is_some() && has_payload;
                    if steam_button_with_icon(
                        ui,
                        "ОТПРАВИТЬ 1-В-1 (BLAKE3)",
                        SteamIcon::Play,
                        SteamStyle::Orange,
                        Vec2::new(260.0, 28.0),
                        can_send,
                    )
                    .clicked()
                        && let Some(peer) = target_peer
                    {
                        let explicit_files = self.lan_transfer.send_files_list.clone();
                        let src_root = PathBuf::from(self.lan_transfer.send_source_path.trim());
                        let tx = self.lan_transfer.ensure_channel();
                        self.lan_transfer.sending_busy = true;
                        self.lan_transfer.status_line =
                            format!("Подготовка отправки на {}...", peer.name);
                        std::thread::spawn(move || {
                            let mut files = Vec::new();
                            if !explicit_files.is_empty() {
                                for p in explicit_files {
                                    let rel = p
                                        .file_name()
                                        .and_then(|n| n.to_str())
                                        .unwrap_or("file")
                                        .to_owned();
                                    files.push((p, rel));
                                }
                            } else {
                                for entry in WalkDir::new(&src_root).into_iter().flatten() {
                                    if entry.file_type().is_file() {
                                        let p = entry.path();
                                        let rel = p
                                            .strip_prefix(&src_root)
                                            .ok()
                                            .map(|r| r.to_string_lossy().replace('\\', "/"))
                                            .unwrap_or_else(|| {
                                                p.file_name()
                                                    .and_then(|n| n.to_str())
                                                    .unwrap_or("file")
                                                    .to_owned()
                                            });
                                        files.push((p, rel));
                                    }
                                }
                            }
                            send_files_to_peer(&peer, &files, &tx);
                        });
                    }
                }

                ui.separator();
                ui.label(
                    egui::RichText::new(format!(
                        "Принято за сессию: {} файлов ({}) | {}",
                        self.lan_transfer.received_count,
                        format_bytes(self.lan_transfer.received_bytes),
                        self.lan_transfer.status_line
                    ))
                    .color(C::LED_GREEN),
                );
                egui::ScrollArea::vertical()
                    .id_salt("lan_transfer_log")
                    .max_height(110.0)
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        for line in &self.lan_transfer.log_lines {
                            ui.label(egui::RichText::new(line).size(11.0).color(C::TXT_PARCH));
                        }
                    });
                });
            });

        if !open {
            self.show_lan_transfer = false;
            self.lan_transfer.stop_all();
        }
    }
}
