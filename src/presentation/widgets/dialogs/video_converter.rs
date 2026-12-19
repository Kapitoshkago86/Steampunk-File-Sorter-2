use super::DialogsState;
use crate::domain::entities::format_bytes;
use crate::infrastructure::video_converter::{
    ALL_PICKABLE_VIDEO_EXTS, ConvertEvent, FfmpegCapabilities, Mp4ConvertMode,
    VideoConvertCandidate, candidates_from_files, download_ffmpeg_and_probe,
    probe_ffmpeg_capabilities, run_video_conversion_batch, scan_convertible_videos,
};
use crate::presentation::theme::C;
use crate::presentation::widgets::steam_button::{SteamIcon, SteamStyle, steam_button_with_icon};
use eframe::egui::{self, Vec2};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

#[derive(Default)]
pub struct VideoConverterUiState {
    pub source_dir: String,
    pub output_dir: String,
    pub mode: Mp4ConvertMode,
    pub delete_source: bool,
    pub caps: FfmpegCapabilities,
    pub caps_probed: bool,
    pub probe_rx: Option<mpsc::Receiver<FfmpegCapabilities>>,
    pub downloading_ffmpeg: bool,

    pub auto_scanned: bool,
    pub candidates: Vec<VideoConvertCandidate>,
    pub total_candidate_bytes: u64,

    pub busy: bool,
    pub cancel_flag: Option<Arc<AtomicBool>>,
    pub rx: Option<mpsc::Receiver<ConvertEvent>>,
    pub current_idx: usize,
    pub current_total: usize,
    pub current_file: String,
    pub converted_count: usize,
    pub failed_count: usize,
    pub saved_src_bytes: u64,
    pub saved_dst_bytes: u64,
    pub status_line: String,
    pub log_lines: Vec<String>,
}

impl VideoConverterUiState {
    fn poll_probe(&mut self) {
        if let Some(rx) = &self.probe_rx
            && let Ok(caps) = rx.try_recv()
        {
            self.caps = caps;
            self.caps_probed = true;
            self.probe_rx = None;
        }
    }

    pub fn poll_events(&mut self) {
        self.poll_probe();
        let events: Vec<_> = self
            .rx
            .as_ref()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default();
        for ev in events {
            match ev {
                ConvertEvent::Scanned { count, total_bytes } => {
                    self.status_line = format!(
                        "Найдено видео не в MP4: {count} ({})",
                        format_bytes(total_bytes)
                    );
                }
                ConvertEvent::FileStarted {
                    idx,
                    total,
                    file_name,
                    src_size,
                } => {
                    self.current_idx = idx;
                    self.current_total = total;
                    self.current_file = file_name.clone();
                    self.status_line = format!(
                        "Конвертация ({idx}/{total}): {file_name} ({})",
                        format_bytes(src_size)
                    );
                }
                ConvertEvent::FileDone {
                    dst_path,
                    src_size,
                    dst_size,
                    note,
                    ..
                } => {
                    self.converted_count += 1;
                    self.saved_src_bytes = self.saved_src_bytes.saturating_add(src_size);
                    self.saved_dst_bytes = self.saved_dst_bytes.saturating_add(dst_size);
                    let name = dst_path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("video.mp4");
                    let suffix = note.map_or(String::new(), |n| format!(" [{n}]"));
                    self.push_log(format!(
                        "{name}: {} -> {}{suffix}",
                        format_bytes(src_size),
                        format_bytes(dst_size)
                    ));
                }
                ConvertEvent::FileFailed { file_name, reason } => {
                    self.failed_count += 1;
                    self.push_log(format!("Ошибка {file_name}: {reason}"));
                }
                ConvertEvent::Finished {
                    converted,
                    failed,
                    cancelled,
                    src_bytes_total,
                    dst_bytes_total,
                    elapsed_secs,
                } => {
                    self.busy = false;
                    self.cancel_flag = None;
                    let saved = src_bytes_total.saturating_sub(dst_bytes_total);
                    self.status_line = if cancelled {
                        format!("Остановлено. Готово: {converted}, ошибок: {failed}")
                    } else {
                        format!(
                            "Завершено за {elapsed_secs:.1} с: {converted} в MP4, сэкономлено {}, ошибок: {failed}",
                            format_bytes(saved)
                        )
                    };
                    self.push_log(self.status_line.clone());
                }
                ConvertEvent::FfmpegDownloadDone(res) => {
                    self.downloading_ffmpeg = false;
                    match res {
                        Ok(caps) => {
                            self.caps = caps;
                            self.caps_probed = true;
                            self.status_line = "FFmpeg готов к работе.".to_owned();
                        }
                        Err(err) => {
                            self.status_line = format!("Ошибка: {err}");
                        }
                    }
                }
            }
        }
    }

    fn scan_source_dir(&mut self) {
        let src_path = PathBuf::from(self.source_dir.trim());
        if !src_path.is_dir() {
            return;
        }
        let list = scan_convertible_videos(&src_path);
        let bytes: u64 = list.iter().map(|v| v.size).sum();
        self.total_candidate_bytes = bytes;
        self.status_line = if list.is_empty() {
            "В выбранной папке все видео уже в MP4 (или видео не найдены).".to_owned()
        } else {
            format!(
                "Найдено для конвертации в MP4: {} видео ({})",
                list.len(),
                format_bytes(bytes)
            )
        };
        self.candidates = list;
        self.auto_scanned = true;
    }

    fn push_log(&mut self, line: String) {
        self.log_lines.push(line);
        if self.log_lines.len() > 200 {
            let drain = self.log_lines.len() - 200;
            self.log_lines.drain(0..drain);
        }
    }
}

fn open_dir_in_explorer(dir: &PathBuf) {
    let _ = std::fs::create_dir_all(dir);
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer").arg(dir).spawn();
    }
}

impl DialogsState {
    pub fn show_video_converter_dialog(&mut self, ctx: &egui::Context, default_src: &str) {
        if !self.show_video_converter {
            return;
        }
        if self.video_converter.source_dir.trim().is_empty() && !default_src.trim().is_empty() {
            self.video_converter.source_dir = default_src.to_owned();
        }
        // Non-blocking FFmpeg + NVENC probe on background thread so opening the dialog is instant.
        if !self.video_converter.caps_probed && self.video_converter.probe_rx.is_none() {
            let (tx, rx) = mpsc::channel();
            self.video_converter.probe_rx = Some(rx);
            std::thread::spawn(move || {
                let _ = tx.send(probe_ffmpeg_capabilities());
            });
        }
        if !self.video_converter.auto_scanned
            && !self.video_converter.source_dir.trim().is_empty()
        {
            self.video_converter.scan_source_dir();
        }

        self.video_converter.poll_events();

        if self.video_converter.busy
            || self.video_converter.downloading_ffmpeg
            || self.video_converter.probe_rx.is_some()
        {
            ctx.request_repaint_after(Duration::from_millis(160));
        }

        let mut open = self.show_video_converter;
        let max_size = (ctx.screen_rect().size() - egui::Vec2::splat(24.0)).max(egui::Vec2::new(400.0, 300.0));
        let win_size = Vec2::new(780.0_f32.min(max_size.x), 600.0_f32.min(max_size.y));
        egui::Window::new("КОНВЕРТАЦИЯ ВИДЕО В MP4 (ВСЕ ФОРМАТЫ · БЕЗ ПОТЕРИ ДАТ)")
            .open(&mut open)
            .order(egui::Order::Foreground)
            .movable(false)
            .collapsible(false)
            .fixed_size(win_size)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("video_converter_body_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                // FFmpeg status bar
                if !self.video_converter.caps_probed {
                    ui.label(
                        egui::RichText::new("Проверка FFmpeg и видеокарты NVIDIA...")
                            .size(11.5)
                            .color(C::TXT_DIM),
                    );
                } else if self.video_converter.caps.ffmpeg_found {
                    let gpu_note = if self.video_converter.caps.has_hevc_nvenc {
                        "NVIDIA GPU (HEVC + H.264 NVENC) активна!"
                    } else if self.video_converter.caps.has_h264_nvenc {
                        "NVIDIA GPU (H.264 NVENC) активна!"
                    } else {
                        "Режим процессора H.264 + быстрая перепаковка (все форматы поддерживаются)."
                    };
                    ui.label(
                        egui::RichText::new(format!("FFmpeg готов · {gpu_note}"))
                            .color(C::LED_GREEN),
                    );
                } else {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("FFmpeg не найден на ПК — нажмите, чтобы скачать:")
                                .color(C::LED_AMBER),
                        );
                        if steam_button_with_icon(
                            ui,
                            if self.video_converter.downloading_ffmpeg {
                                "Скачивание FFmpeg..."
                            } else {
                                "Скачать FFmpeg (~85 МБ)"
                            },
                            SteamIcon::Bolt,
                            SteamStyle::Brass,
                            Vec2::new(220.0, 26.0),
                            !self.video_converter.downloading_ffmpeg,
                        )
                        .clicked()
                        {
                            self.video_converter.downloading_ffmpeg = true;
                            self.video_converter.status_line =
                                "Загрузка портативного FFmpeg...".to_owned();
                            let (tx, rx) = mpsc::channel();
                            self.video_converter.rx = Some(rx);
                            std::thread::spawn(move || {
                                let res = download_ffmpeg_and_probe();
                                let _ = tx.send(ConvertEvent::FfmpegDownloadDone(res));
                            });
                        }
                    });
                }

                ui.separator();

                // Source folder / files row
                ui.horizontal(|ui| {
                    ui.label("Откуда брать видео:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.video_converter.source_dir)
                            .desired_width(350.0)
                            .hint_text("Выберите папку или отдельные видеофайлы..."),
                    );
                    if steam_button_with_icon(
                        ui,
                        "Папка",
                        SteamIcon::Folder,
                        SteamStyle::Dark,
                        Vec2::new(92.0, 24.0),
                        !self.video_converter.busy,
                    )
                    .on_hover_text(
                        "Выбрать папку с видео — программа сама найдёт все форматы (MOV, AVI, MKV, WMV, 3GP, WEBM, MTS, FLV, VOB, MPG, MOD, TS и др.).",
                    )
                    .clicked()
                        && let Some(dir) = rfd::FileDialog::new().pick_folder()
                    {
                        self.video_converter.source_dir = dir.to_string_lossy().into_owned();
                        self.video_converter.scan_source_dir();
                    }
                    if steam_button_with_icon(
                        ui,
                        "Файлы",
                        SteamIcon::Magnifier,
                        SteamStyle::Brass,
                        Vec2::new(92.0, 24.0),
                        !self.video_converter.busy,
                    )
                    .on_hover_text(
                        "Выбрать один или несколько конкретных видеофайлов любого формата для перевода в MP4.",
                    )
                    .clicked()
                        && let Some(files) = rfd::FileDialog::new()
                            .add_filter("Все видеоформаты", ALL_PICKABLE_VIDEO_EXTS)
                            .pick_files()
                        && !files.is_empty()
                    {
                        if let Some(parent) = files[0].parent() {
                            self.video_converter.source_dir =
                                parent.to_string_lossy().into_owned();
                        }
                        let list = candidates_from_files(&files);
                        let bytes: u64 = list.iter().map(|v| v.size).sum();
                        self.video_converter.total_candidate_bytes = bytes;
                        self.video_converter.status_line = format!(
                            "Выбрано вручную: {} видео ({})",
                            list.len(),
                            format_bytes(bytes)
                        );
                        self.video_converter.candidates = list;
                        self.video_converter.auto_scanned = true;
                    }
                });

                ui.add_space(4.0);

                // Output folder row (matching Wi-Fi Transfer UX: field + Выбрать + Открыть папку)
                ui.horizontal(|ui| {
                    ui.label("Куда сохранять MP4:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.video_converter.output_dir)
                            .desired_width(350.0)
                            .hint_text("Пусто = рядом с исходником (или выберите папку)"),
                    );
                    if steam_button_with_icon(
                        ui,
                        "Выбрать",
                        SteamIcon::Folder,
                        SteamStyle::Dark,
                        Vec2::new(92.0, 24.0),
                        !self.video_converter.busy,
                    )
                    .on_hover_text("Выбрать отдельную папку, куда складывать готовые MP4-файлы.")
                    .clicked()
                        && let Some(dir) = rfd::FileDialog::new().pick_folder()
                    {
                        self.video_converter.output_dir = dir.to_string_lossy().into_owned();
                    }

                    let open_target = if !self.video_converter.output_dir.trim().is_empty() {
                        Some(PathBuf::from(self.video_converter.output_dir.trim()))
                    } else if !self.video_converter.source_dir.trim().is_empty() {
                        Some(PathBuf::from(self.video_converter.source_dir.trim()))
                    } else {
                        None
                    };
                    if steam_button_with_icon(
                        ui,
                        "Открыть папку",
                        SteamIcon::FolderOpen,
                        SteamStyle::Teal,
                        Vec2::new(132.0, 24.0),
                        open_target.is_some(),
                    )
                    .on_hover_text(
                        "Сразу открыть папку с готовыми MP4-файлами в Проводнике Windows.",
                    )
                    .clicked()
                        && let Some(dir) = open_target
                    {
                        open_dir_in_explorer(&dir);
                    }
                });

                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(
                        "Поддерживаются ВСЕ форматы: MOV, AVI, MKV, WMV, 3GP, 3G2, WEBM, FLV, MTS/M2TS, MOD/TOD, MPG/MPEG, VOB, TS, MXF, ASF, RM/RMVB, OGV, DIVX и др.",
                    )
                    .size(11.0)
                    .color(C::TXT_DIM),
                );
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new("Режим конвертации (даты съёмки и теги сохраняются):")
                        .strong()
                        .color(C::TXT_GOLD),
                );
                for m in [
                    Mp4ConvertMode::RemuxCopy,
                    Mp4ConvertMode::H264Nvenc,
                    Mp4ConvertMode::HevcNvenc,
                    Mp4ConvertMode::CpuX264,
                ] {
                    let enabled = match m {
                        Mp4ConvertMode::HevcNvenc => self.video_converter.caps.has_hevc_nvenc,
                        Mp4ConvertMode::H264Nvenc => self.video_converter.caps.has_h264_nvenc,
                        _ => true,
                    };
                    ui.add_enabled(
                        enabled && !self.video_converter.busy,
                        egui::RadioButton::new(self.video_converter.mode == m, m.label()),
                    )
                    .clicked()
                    .then(|| self.video_converter.mode = m);
                }
                ui.label(
                    egui::RichText::new(
                        "Разрешение (Full HD / 2K / 4K) сохраняется 1-в-1 без уменьшения. При перепаковке потери 0%, при перекодировании используется CQ/CRF 18 без лимита битрейта и звук 256 кбит/с.",
                    )
                    .size(11.0)
                    .color(C::TXT_DIM),
                );
                ui.add_space(3.0);
                ui.checkbox(
                    &mut self.video_converter.delete_source,
                    "Удалять исходный файл ПОСЛЕ проверки готового MP4 (по умолчанию выключено)",
                );

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let src_path = PathBuf::from(self.video_converter.source_dir.trim());
                    if steam_button_with_icon(
                        ui,
                        "Пересканировать папку",
                        SteamIcon::Magnifier,
                        SteamStyle::Teal,
                        Vec2::new(210.0, 28.0),
                        !self.video_converter.busy && src_path.is_dir(),
                    )
                    .clicked()
                    {
                        self.video_converter.scan_source_dir();
                    }

                    if !self.video_converter.busy {
                        let can_start = self.video_converter.caps.ffmpeg_found
                            && !self.video_converter.candidates.is_empty();
                        if steam_button_with_icon(
                            ui,
                            "КОНВЕРТИРОВАТЬ В MP4",
                            SteamIcon::Play,
                            SteamStyle::Brass,
                            Vec2::new(240.0, 28.0),
                            can_start,
                        )
                        .clicked()
                            && let Some(ffmpeg_bin) = self.video_converter.caps.ffmpeg_path.clone()
                        {
                            let cands = self.video_converter.candidates.clone();
                            let out_dir = if self.video_converter.output_dir.trim().is_empty() {
                                None
                            } else {
                                Some(PathBuf::from(self.video_converter.output_dir.trim()))
                            };
                            let mode = self.video_converter.mode;
                            let has_h264_nvenc = self.video_converter.caps.has_h264_nvenc;
                            let del = self.video_converter.delete_source;
                            let cancel = Arc::new(AtomicBool::new(false));
                            let (tx, rx) = mpsc::channel();
                            self.video_converter.cancel_flag = Some(Arc::clone(&cancel));
                            self.video_converter.rx = Some(rx);
                            self.video_converter.busy = true;
                            self.video_converter.converted_count = 0;
                            self.video_converter.failed_count = 0;
                            self.video_converter.saved_src_bytes = 0;
                            self.video_converter.saved_dst_bytes = 0;
                            self.video_converter.current_idx = 0;
                            self.video_converter.current_total = cands.len();
                            std::thread::spawn(move || {
                                run_video_conversion_batch(
                                    ffmpeg_bin,
                                    cands,
                                    out_dir,
                                    mode,
                                    has_h264_nvenc,
                                    del,
                                    cancel,
                                    tx,
                                );
                            });
                        }
                    } else if steam_button_with_icon(
                        ui,
                        "ОСТАНОВИТЬ",
                        SteamIcon::Stop,
                        SteamStyle::Red,
                        Vec2::new(160.0, 28.0),
                        true,
                    )
                    .clicked()
                        && let Some(c) = &self.video_converter.cancel_flag
                    {
                        c.store(true, Ordering::Relaxed);
                    }
                });

                ui.add_space(6.0);
                if self.video_converter.current_total > 0 {
                    let frac = (self.video_converter.current_idx as f32
                        / self.video_converter.current_total.max(1) as f32)
                        .clamp(0.0, 1.0);
                    ui.add(
                        egui::ProgressBar::new(frac).text(format!(
                            "{} / {} · {}",
                            self.video_converter.current_idx,
                            self.video_converter.current_total,
                            self.video_converter.current_file
                        )),
                    );
                }
                let saved = self
                    .video_converter
                    .saved_src_bytes
                    .saturating_sub(self.video_converter.saved_dst_bytes);
                ui.label(
                    egui::RichText::new(format!(
                        "Готово: {} · Ошибок: {} · Сэкономлено: {} | {}",
                        self.video_converter.converted_count,
                        self.video_converter.failed_count,
                        format_bytes(saved),
                        self.video_converter.status_line
                    ))
                    .color(C::LED_GREEN),
                );
                egui::ScrollArea::vertical()
                    .id_salt("video_converter_log")
                    .max_height(130.0)
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        for line in &self.video_converter.log_lines {
                            ui.label(egui::RichText::new(line).size(11.0).color(C::TXT_PARCH));
                        }
                    });
                });
            });

        if !open {
            self.show_video_converter = false;
        }
    }
}
