use crate::application::pipeline::{
    PipelineControl, PipelineEvent, PipelineOperation, PipelineOperationKind, RuntimePaths,
    spawn_pipeline,
};
use crate::domain::entities::{
    AppSettings, CategoryId, HardwareInfo, LocomotiveState, LogEntry, LogLevel, PipelineStage,
    SortResult, format_duration_ru,
};
use crate::infrastructure::fs_ops::is_system_protected_path;
use crate::infrastructure::hardware::{
    HardwareMonitor, apply_disk_profile_for_paths, apply_hardware_auto_tuning,
    apply_os_background_priority,
};
use crate::infrastructure::inspector::{InspectionReport, export_doubtful_files, spawn_quality_inspection};
use crate::infrastructure::audio::{SoundEffect, play_effect};
use crate::infrastructure::settings::{
    WindowState, load_settings, load_window_state, play_sound_notification_with_volume,
    save_settings_atomic, save_window_state,
};
use crate::infrastructure::watcher::AutopilotWatcher;
use crate::presentation::theme::{
    C, brass_panel, configure_steampunk_style, draw_chassis_background,
    draw_copper_divider, draw_section_header, draw_slotted_screw, draw_vertical_copper_pipe,
    draw_vertical_gradient, draw_victorian_corners, format_bytes,
};
use crate::presentation::widgets::cursor::SteampunkCursor;
use crate::presentation::widgets::dialogs::{
    DialogAction, DialogContext, DialogsState, ModalConfirmKind, SteamModal, SystemTab, export_logs,
};
use crate::presentation::widgets::gears::{GearSpec, draw_gear, draw_gear_bay};
use crate::presentation::widgets::gnome::{GnomeAssistant, guide::GnomeContext};
use crate::presentation::widgets::locomotive::LocomotiveBar;
use crate::presentation::widgets::manometer::draw_manometer;
use crate::presentation::widgets::nixie::draw_nixie_display;
use crate::presentation::widgets::panels::{
    LogFilters, draw_disks_list, draw_log_panel, draw_metrics_grid,
    draw_named_category_row,
};
use crate::presentation::widgets::progress::{
    draw_status_plaque, draw_steam_progress_bar, draw_ticker_tape,
};
use crate::presentation::widgets::side_pipes::{SidePipeSpec, VerticalSightPipes};
use crate::presentation::widgets::smoke::SmokeManifold;
use crate::presentation::widgets::steam_button::{
    SteamIcon, SteamStyle, draw_steampunk_icon, steam_button_with_icon,
};
use chrono::Local;
use eframe::egui::{self, CornerRadius, FontId, Pos2, Rect, Stroke, Vec2};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Main eframe application implementing File Sorter 2 (`Сортировщик Файлов 2`).
pub struct SteampunkSorterApp {
    source_path: String,
    extra_sources: Vec<String>,
    dest_path: String,
    custom_dest_enabled: bool,
    cached_scan_source: Option<String>,
    settings: AppSettings,
    paths: RuntimePaths,

    hw_monitor: HardwareMonitor,
    hw: HardwareInfo,
    hw_version: u64,
    last_hw_poll: Instant,

    stage: PipelineStage,
    current_file_path: String,
    scan_progress: f32,
    verify_progress: f32,
    dedup_progress: f32,
    sort_progress: f32,
    scan_sublabel: String,
    verify_sublabel: String,
    dedup_sublabel: String,
    sort_sublabel: String,

    result: SortResult,
    logs: Vec<LogEntry>,
    log_filters: LogFilters,
    selected_category: Option<CategoryId>,
    drive_picker_open: bool,

    control: PipelineControl,
    pre_pause_stage: Option<PipelineStage>,
    worker_rx: Option<mpsc::Receiver<PipelineEvent>>,
    autopilot: Option<AutopilotWatcher>,
    inspection_rx: Option<mpsc::Receiver<InspectionReport>>,
    op_started_at: Option<Instant>,
    eta_seconds: Option<u64>,
    active_op_kind: Option<PipelineOperationKind>,
    last_progress_log: Option<Instant>,
    eta_total_bytes: u64,
    eta_ema_bps: f64,

    smoke: SmokeManifold,
    side_pipes: VerticalSightPipes,
    locomotive: LocomotiveBar,
    gnome: GnomeAssistant,
    dialogs: DialogsState,
    cursor: SteampunkCursor,

    last_error_msg: String,
    target_rects: HashMap<&'static str, Rect>,
    center_panel_rect: Rect,
    bottom_panel_rect: Rect,

    last_frame_time: Instant,
    last_saved_window: (f32, f32),
    pending_window_save: Option<(f32, f32, Instant)>,
    hovered_resize_dir: Option<egui::viewport::ResizeDirection>,
    force_close_requested: bool,
}

impl SteampunkSorterApp {
    /// Initializes hardware telemetry, loads settings, and applies steampunk visuals.
    #[must_use]
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        base_dir: PathBuf,
        initial_source: Option<String>,
    ) -> Self {
        configure_steampunk_style(&cc.egui_ctx);

        let paths = RuntimePaths {
            cache_dir: base_dir.join("cache"),
            log_dir: base_dir.join("logs"),
            settings_path: base_dir.join("config").join("settings.json"),
            presets_dir: base_dir.join("config").join("presets"),
            window_state_path: base_dir.join("config").join("window_state.json"),
        };

        let win_state = load_window_state(&paths.window_state_path);
        let mut settings = load_settings(&paths.settings_path);
        let hw_monitor = HardwareMonitor::new();
        let hw = hw_monitor.latest_snapshot();
        apply_hardware_auto_tuning(&mut settings, &hw);
        apply_os_background_priority(settings.background_priority);

        let disks_summary = if hw.disks.is_empty() {
            "не определены".to_owned()
        } else {
            hw.disks
                .iter()
                .map(|d| format!("{} [{}]", d.mount_point.trim_end_matches('\\'), d.disk_kind))
                .collect::<Vec<_>>()
                .join(", ")
        };

        let initial_logs = vec![
            LogEntry {
                timestamp: Local::now(),
                level: LogLevel::Info,
                message: format!(
                    "Машина Steampunk File Sorter 2 запущена: {} ({} логич. потоков, {:.1} ГБ RAM)",
                    hw.cpu_brand, hw.logical_cores, hw.ram_total_gb
                ),
            },
            LogEntry {
                timestamp: Local::now(),
                level: LogLevel::Info,
                message: format!("Обнаружены накопители: {disks_summary}"),
            },
            LogEntry {
                timestamp: Local::now(),
                level: LogLevel::Success,
                message: "Выберите папку в блоке «1. ОТКУДА БРАТЬ ФАЙЛЫ» (или кликните по диску справа) для начала работы."
                    .to_owned(),
            },
        ];

        Self {
            source_path: initial_source.unwrap_or_default(),
            extra_sources: Vec::new(),
            dest_path: String::new(),
            custom_dest_enabled: false,
            cached_scan_source: None,
            settings,
            paths,
            hw_monitor,
            hw,
            hw_version: 1,
            last_hw_poll: Instant::now(),
            stage: PipelineStage::Idle,
            current_file_path: String::new(),
            scan_progress: 0.0,
            verify_progress: 0.0,
            dedup_progress: 0.0,
            sort_progress: 0.0,
            scan_sublabel: String::new(),
            verify_sublabel: String::new(),
            dedup_sublabel: String::new(),
            sort_sublabel: String::new(),
            result: SortResult::default(),
            logs: initial_logs,
            log_filters: LogFilters::default(),
            selected_category: None,
            drive_picker_open: false,
            control: PipelineControl::default(),
            pre_pause_stage: None,
            worker_rx: None,
            autopilot: None,
            inspection_rx: None,
            op_started_at: None,
            eta_seconds: None,
            active_op_kind: None,
            last_progress_log: None,
            eta_total_bytes: 0,
            eta_ema_bps: 0.0,
            smoke: SmokeManifold::default(),
            side_pipes: VerticalSightPipes::default(),
            locomotive: LocomotiveBar::default(),
            gnome: GnomeAssistant::default(),
            dialogs: DialogsState::default(),
            cursor: SteampunkCursor::default(),
            last_error_msg: String::new(),
            target_rects: HashMap::with_capacity(64),
            center_panel_rect: Rect::NOTHING,
            bottom_panel_rect: Rect::NOTHING,
            last_frame_time: Instant::now(),
            last_saved_window: (win_state.width, win_state.height),
            pending_window_save: None,
            hovered_resize_dir: None,
            force_close_requested: false,
        }
    }

    fn toggle_maximize(&self, ctx: &egui::Context) {
        let (is_max, monitor_size) = ctx.input(|i| {
            let vp = i.viewport();
            (vp.maximized.unwrap_or(false), vp.monitor_size)
        });
        if is_max {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
            let nearly_full = monitor_size.is_some_and(|mon| {
                self.last_saved_window.0 >= mon.x * 0.94 && self.last_saved_window.1 >= mon.y * 0.94
            });
            if nearly_full {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(1360.0, 820.0)));
            }
        } else {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
    }

    fn handle_window_resize_chrome(&mut self, ctx: &egui::Context) {
        let (is_max, minimized, hover_pos, primary_pressed) = ctx.input(|i| {
            let vp = i.viewport();
            (
                vp.maximized.unwrap_or(false),
                vp.minimized.unwrap_or(false),
                i.pointer.hover_pos(),
                i.pointer.primary_pressed(),
            )
        });
        if is_max || minimized {
            self.hovered_resize_dir = None;
            return;
        }
        let screen = ctx.screen_rect();
        let dir = hover_pos.and_then(|pos| detect_resize_direction(screen, pos));
        self.hovered_resize_dir = dir;
        if let Some(d) = dir {
            use egui::viewport::ResizeDirection as Rd;
            let cursor = match d {
                Rd::East | Rd::West => egui::CursorIcon::ResizeHorizontal,
                Rd::North | Rd::South => egui::CursorIcon::ResizeVertical,
                Rd::NorthWest | Rd::SouthEast => egui::CursorIcon::ResizeNwSe,
                Rd::NorthEast | Rd::SouthWest => egui::CursorIcon::ResizeNeSw,
            };
            ctx.set_cursor_icon(cursor);
            // Fire BeginResize strictly once on primary_pressed so Windows DWM owns the drag loop.
            if primary_pressed {
                ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(d));
            }
        }
    }

    fn draw_window_resize_overlay(&self, ctx: &egui::Context) {
        let (is_max, minimized) = ctx.input(|i| {
            let vp = i.viewport();
            (vp.maximized.unwrap_or(false), vp.minimized.unwrap_or(false))
        });
        if is_max || minimized {
            return;
        }
        let screen = ctx.screen_rect();
        let p = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("window_resize_chrome"),
        ));

        // Subtle brass/gold highlight along the hovered edge or corner.
        if let Some(dir) = self.hovered_resize_dir {
            use egui::viewport::ResizeDirection as Rd;
            let glow = egui::Color32::from_rgba_unmultiplied(
                C::BR_SHINE.r(),
                C::BR_SHINE.g(),
                C::BR_SHINE.b(),
                185,
            );
            let stroke = Stroke::new(2.0_f32, glow);
            let (l, r, t, b) = (
                screen.left() + 1.0,
                screen.right() - 1.0,
                screen.top() + 1.0,
                screen.bottom() - 1.0,
            );
            let corner_len = 26.0_f32;
            match dir {
                Rd::North => {
                    p.line_segment([Pos2::new(l, t), Pos2::new(r, t)], stroke);
                }
                Rd::South => {
                    p.line_segment([Pos2::new(l, b), Pos2::new(r, b)], stroke);
                }
                Rd::West => {
                    p.line_segment([Pos2::new(l, t), Pos2::new(l, b)], stroke);
                }
                Rd::East => {
                    p.line_segment([Pos2::new(r, t), Pos2::new(r, b)], stroke);
                }
                Rd::NorthWest => {
                    p.line_segment([Pos2::new(l, t), Pos2::new(l + corner_len, t)], stroke);
                    p.line_segment([Pos2::new(l, t), Pos2::new(l, t + corner_len)], stroke);
                }
                Rd::NorthEast => {
                    p.line_segment([Pos2::new(r - corner_len, t), Pos2::new(r, t)], stroke);
                    p.line_segment([Pos2::new(r, t), Pos2::new(r, t + corner_len)], stroke);
                }
                Rd::SouthWest => {
                    p.line_segment([Pos2::new(l, b), Pos2::new(l + corner_len, b)], stroke);
                    p.line_segment([Pos2::new(l, b - corner_len), Pos2::new(l, b)], stroke);
                }
                Rd::SouthEast => {
                    p.line_segment([Pos2::new(r - corner_len, b), Pos2::new(r, b)], stroke);
                    p.line_segment([Pos2::new(r, b - corner_len), Pos2::new(r, b)], stroke);
                }
            }
        }

        // Bottom-right steampunk brass diagonal resize grip (`///`).
        let rb = screen.right_bottom();
        let hi = egui::Color32::from_rgba_unmultiplied(
            C::BR_LIGHT.r(),
            C::BR_LIGHT.g(),
            C::BR_LIGHT.b(),
            200,
        );
        let sh = egui::Color32::from_rgba_unmultiplied(0, 0, 0, 175);
        for offset in [4.0_f32, 8.0_f32, 12.0_f32] {
            let a = Pos2::new(rb.x - offset, rb.y - 2.0);
            let b = Pos2::new(rb.x - 2.0, rb.y - offset);
            p.line_segment([a + Vec2::new(0.8, 0.8), b + Vec2::new(0.8, 0.8)], Stroke::new(1.0_f32, sh));
            p.line_segment([a, b], Stroke::new(1.2_f32, hi));
        }
    }

    fn is_busy(&self) -> bool {
        self.worker_rx.is_some()
    }

    fn all_sources(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        if !self.source_path.trim().is_empty() {
            out.push(PathBuf::from(self.source_path.trim()));
        }
        for s in &self.extra_sources {
            if !s.trim().is_empty() {
                out.push(PathBuf::from(s.trim()));
            }
        }
        out
    }

    fn sources_cache_key(&self) -> String {
        let mut parts = vec![self.source_path.trim().to_owned()];
        parts.extend(self.extra_sources.iter().map(|s| s.trim().to_owned()));
        parts.join("|")
    }

    fn has_forbidden_nesting(&self) -> bool {
        let d = self.dest_path.trim();
        if d.is_empty() {
            return false;
        }
        let dst = PathBuf::from(d);
        is_system_protected_path(&dst)
    }

    fn push_log(&mut self, level: LogLevel, message: impl Into<String>) {
        self.logs.push(LogEntry {
            timestamp: Local::now(),
            level,
            message: message.into(),
        });
        if self.logs.len() > 2000 {
            let drain_count = self.logs.len() - 2000;
            self.logs.drain(0..drain_count);
        }
    }

    fn start_operation(&mut self, op: PipelineOperation) {
        if self.is_busy() {
            return;
        }
        let sources = self.all_sources();
        let is_undo_or_delete = matches!(
            op,
            PipelineOperation::Undo | PipelineOperation::DeleteDuplicates(_)
        );

        if !is_undo_or_delete && !sources.iter().any(|p| p.is_dir()) {
            self.push_log(
                LogLevel::Warning,
                "Укажите существующую папку «Склад отправления».",
            );
            return;
        }
        play_effect(
            SoundEffect::BoilerRumble,
            self.settings.sound_notifications,
            self.settings.sound_volume,
        );

        if matches!(op, PipelineOperation::Sort) {
            if self.dest_path.trim().is_empty()
                && let Some(first) = sources.first()
            {
                let auto_dst = if let Some(parent) = first.parent() {
                    parent.join(format!(
                        "Отсортированные файлы {}",
                        Local::now().format("%d.%m.%Y %H-%M-%S")
                    ))
                } else {
                    first.join("Отсортированный_Архив")
                };
                self.dest_path = auto_dst.to_string_lossy().into_owned();
                self.push_log(
                    LogLevel::Info,
                    format!("Автоматически выбран архив назначения: {}", self.dest_path),
                );
            }
            if self.has_forbidden_nesting() {
                self.dialogs.modal = Some(SteamModal {
                    title: "Опасный путь назначения".to_owned(),
                    body: "Запрещено сохранять архив внутрь системных каталогов Windows / Program Files."
                        .to_owned(),
                    is_error: true,
                    confirm_action: None,
                });
                return;
            }
        }

        let dst = PathBuf::from(self.dest_path.trim());
        if !is_undo_or_delete
            && let Some((mount, kind, threads, buf_kb)) =
                apply_disk_profile_for_paths(&mut self.settings, &self.hw, &sources, &dst)
        {
            self.push_log(
                LogLevel::Info,
                format!(
                    "Профиль диска {mount} ({}): {threads} потоков, буфер {buf_kb} КБ.",
                    kind.label()
                ),
            );
        }
        let cache_key = self.sources_cache_key();
        let reusable_scan = if !matches!(op, PipelineOperation::Scan)
            && !is_undo_or_delete
            && self.cached_scan_source.as_deref() == Some(cache_key.as_str())
            && !self.result.scanned_files.is_empty()
        {
            Some(self.result.scanned_files.clone())
        } else {
            None
        };

        if matches!(op, PipelineOperation::Scan | PipelineOperation::Analyze) {
            self.scan_progress = 0.0;
            self.verify_progress = 0.0;
            self.dedup_progress = 0.0;
            self.sort_progress = 0.0;
            self.scan_sublabel.clear();
            self.verify_sublabel.clear();
            self.dedup_sublabel.clear();
            self.sort_sublabel.clear();
        } else if matches!(op, PipelineOperation::VerifyBroken) {
            if reusable_scan.is_none() {
                self.scan_progress = 0.0;
                self.scan_sublabel.clear();
            } else {
                self.scan_progress = 1.0;
            }
            self.verify_progress = 0.0;
            self.verify_sublabel.clear();
            self.dedup_progress = 0.0;
            self.sort_progress = 0.0;
            self.dedup_sublabel.clear();
            self.sort_sublabel.clear();
        } else if !is_undo_or_delete {
            if reusable_scan.is_none() {
                self.scan_progress = 0.0;
                self.verify_progress = 0.0;
                self.scan_sublabel.clear();
                self.verify_sublabel.clear();
            } else {
                self.scan_progress = 1.0;
                self.verify_progress = 0.0;
                self.verify_sublabel.clear();
            }
            self.dedup_progress = 0.0;
            self.sort_progress = 0.0;
            self.dedup_sublabel.clear();
            self.sort_sublabel.clear();
        }
        if matches!(
            op,
            PipelineOperation::Scan
                | PipelineOperation::VerifyBroken
                | PipelineOperation::Analyze
                | PipelineOperation::Sort
                | PipelineOperation::FindDuplicates
        ) {
            if matches!(op, PipelineOperation::Scan | PipelineOperation::Analyze)
                || reusable_scan.is_none()
            {
                self.result.total_files = 0;
                self.result.total_size_bytes = 0;
                self.result.category_stats.clear();
                self.result.photos_count = 0;
                self.result.photos_bytes = 0;
                self.result.videos_count = 0;
                self.result.videos_bytes = 0;
            }
            self.result.duplicates_found = 0;
            self.result.duplicates_removed = 0;
            self.result.duplicates_size_bytes = 0;
            self.result.space_saved_bytes = 0;
            self.result.files_moved = 0;
            self.result.files_skipped = 0;
            self.result.errors_count = 0;
            self.result.duration_seconds = 0.0;
            self.result.average_speed_mb_per_sec = 0.0;
        } else if matches!(op, PipelineOperation::DeleteDuplicates(_)) {
            self.result.errors_count = 0;
            self.result.duration_seconds = 0.0;
            self.result.average_speed_mb_per_sec = 0.0;
        }
        self.locomotive.reset();
        self.eta_seconds = None;
        self.eta_ema_bps = 0.0;
        self.eta_total_bytes = reusable_scan
            .as_ref()
            .map_or(0, |items| items.iter().map(|f| f.size).sum());
        self.stage = match &op {
            PipelineOperation::Scan | PipelineOperation::Analyze => PipelineStage::Scanning,
            PipelineOperation::VerifyBroken => PipelineStage::Verifying,
            PipelineOperation::FindDuplicates | PipelineOperation::DeleteDuplicates(_) => {
                PipelineStage::Deduplicating
            }
            PipelineOperation::Sort => PipelineStage::Sorting,
            PipelineOperation::Undo => PipelineStage::Undoing,
        };

        self.active_op_kind = Some(match &op {
            PipelineOperation::Scan => PipelineOperationKind::Scan,
            PipelineOperation::VerifyBroken => PipelineOperationKind::VerifyBroken,
            PipelineOperation::Analyze => PipelineOperationKind::Analyze,
            PipelineOperation::FindDuplicates => PipelineOperationKind::FindDuplicates,
            PipelineOperation::DeleteDuplicates(_) => PipelineOperationKind::DeleteDuplicates,
            PipelineOperation::Sort => PipelineOperationKind::Sort,
            PipelineOperation::Undo => PipelineOperationKind::Undo,
        });
        self.op_started_at = Some(Instant::now());
        self.worker_rx = Some(spawn_pipeline(
            op,
            sources,
            dst,
            self.settings.clone(),
            self.paths.clone(),
            self.control.clone(),
            reusable_scan,
        ));
    }

    fn poll_autopilot_and_inspector(&mut self) {
        let pending_logs: Vec<(LogLevel, String)> = if let Some(watcher) = &self.autopilot {
            watcher.rx.try_iter().collect()
        } else {
            Vec::new()
        };
        for (lvl, msg) in pending_logs {
            self.push_log(lvl, msg);
        }
        if let Some(rx) = self.inspection_rx.take() {
            match rx.try_recv() {
                Ok(report) => {
                    self.push_log(
                        LogLevel::Success,
                        format!(
                            "Инспекция качества завершена: похожих групп {}, битых файлов {}.",
                            report.similar_groups.len(),
                            report.broken_files.len()
                        ),
                    );
                    self.dialogs.inspection_busy = false;
                    self.dialogs.inspection_report = Some(report);
                }
                Err(mpsc::TryRecvError::Empty) => {
                    self.inspection_rx = Some(rx);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.dialogs.inspection_busy = false;
                }
            }
        }
    }

    fn toggle_autopilot(&mut self) {
        if let Some(existing) = self.autopilot.take() {
            let dir = existing.watch_dir.clone();
            existing.stop();
            self.push_log(
                LogLevel::Info,
                format!("Автопилот остановлен для папки: {}", dir.display()),
            );
            return;
        }

        let src = PathBuf::from(self.source_path.trim());
        if !src.is_dir() {
            self.push_log(
                LogLevel::Warning,
                "Для запуска Автопилота укажите существующий «Склад отправления».",
            );
            return;
        }
        if self.dest_path.trim().is_empty()
            && let Some(parent) = src.parent()
        {
            let auto_dst = parent.join(format!("Sorted_{}", Local::now().format("%Y%m%d_%H%M")));
            self.dest_path = auto_dst.to_string_lossy().into_owned();
        }
        if self.has_forbidden_nesting() {
            self.push_log(
                LogLevel::Error,
                "Автопилот отклонён: папка назначения не может находиться внутри источника.",
            );
            return;
        }
        let dst = PathBuf::from(self.dest_path.trim());
        match AutopilotWatcher::start(src.clone(), dst.clone(), self.settings.clone(), self.paths.clone()) {
            Ok(w) => {
                self.autopilot = Some(w);
                let mode_tag = if self.settings.copy_instead_of_move {
                    "Безопасное копирование"
                } else {
                    "Перенос"
                };
                self.push_log(
                    LogLevel::Success,
                    format!(
                        "Автопилот запущен ({mode_tag}): слежение за {} → {}",
                        src.display(),
                        dst.display()
                    ),
                );
            }
            Err(err) => {
                self.push_log(LogLevel::Error, err);
            }
        }
    }

    fn poll_worker(&mut self) {
        let Some(rx) = self.worker_rx.take() else {
            return;
        };
        let mut finished = false;

        while let Ok(event) = rx.try_recv() {
            match event {
                PipelineEvent::StageChanged(st) => {
                    self.stage = st;
                    self.op_started_at = Some(Instant::now());
                    self.last_progress_log = None;
                    self.eta_seconds = None;
                    self.eta_ema_bps = 0.0;
                    if matches!(st, PipelineStage::Verifying) {
                        self.scan_progress = 1.0;
                    }
                    if matches!(st, PipelineStage::Deduplicating) {
                        self.scan_progress = 1.0;
                        if self.active_op_kind == Some(PipelineOperationKind::Sort) {
                            self.verify_progress = 1.0;
                        }
                    }
                    if st == PipelineStage::Sorting {
                        self.scan_progress = 1.0;
                        self.verify_progress = 1.0;
                        self.dedup_progress = 1.0;
                    }
                }
                PipelineEvent::Progress(snap) => {
                    self.current_file_path = snap.current_path;
                    let frac = (snap.processed as f32 / snap.total.max(1) as f32).clamp(0.0, 0.9999);
                    let info = format!("{} / {} · {:.1} МБ/с", snap.processed, snap.total, snap.speed_mb_s);
                    if !self.current_file_path.is_empty()
                        && self
                            .last_progress_log
                            .is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(2))
                    {
                        let stage_tag = match snap.stage {
                            PipelineStage::Scanning => "Опись",
                            PipelineStage::Verifying => "Проверка",
                            PipelineStage::Deduplicating => "Отсев",
                            PipelineStage::Sorting => "Укладка",
                            PipelineStage::Undoing => "Откат",
                            _ => "Ход",
                        };
                        self.push_log(
                            LogLevel::Info,
                            format!(
                                "[{stage_tag} {:.1}% ({}/{}) · {:.1} МБ/с] {}",
                                frac * 100.0,
                                snap.processed,
                                snap.total,
                                snap.speed_mb_s,
                                self.current_file_path
                            ),
                        );
                        self.last_progress_log = Some(Instant::now());
                    }

                    // Live telemetry updates for Nixie counters, 8 summary cards, and category bars
                    self.result.average_speed_mb_per_sec = snap.speed_mb_s;
                    if let Some(started) = self.op_started_at {
                        self.result.duration_seconds = started.elapsed().as_secs_f64();
                    }
                    if snap.stage == PipelineStage::Scanning && snap.bytes_processed > 0 {
                        self.eta_total_bytes = self.eta_total_bytes.max(snap.bytes_processed);
                    }
                    if snap.stage == PipelineStage::Scanning && snap.bytes_processed > 0 {
                        self.result.total_size_bytes = snap.bytes_processed;
                    }
                    if snap.dupes_found > 0 {
                        self.result.duplicates_found = snap.dupes_found;
                    }
                    if snap.moved > 0 {
                        self.result.files_moved = snap.moved;
                    }
                    if let Some(stats) = snap.live_stats {
                        self.result.total_files = stats.values().map(|(c, _)| *c).sum();
                        self.result.category_stats = stats;
                    }
                    if let Some((pc, pb)) = snap.live_photos {
                        self.result.photos_count = pc;
                        self.result.photos_bytes = pb;
                    }
                    if let Some((vc, vb)) = snap.live_videos {
                        self.result.videos_count = vc;
                        self.result.videos_bytes = vb;
                    }

                    match snap.stage {
                        PipelineStage::Scanning => {
                            self.scan_progress = frac;
                            self.scan_sublabel = info;
                        }
                        PipelineStage::Verifying => {
                            self.verify_progress = frac;
                            self.verify_sublabel = format!(
                                "{} / {} · битых: {}",
                                snap.processed, snap.total, snap.broken_found
                            );
                        }
                        PipelineStage::Deduplicating => {
                            self.dedup_progress = frac;
                            self.dedup_sublabel = info;
                        }
                        PipelineStage::Sorting | PipelineStage::Undoing => {
                            self.sort_progress = frac;
                            self.sort_sublabel = info;
                        }
                        _ => {}
                    }
                    if let Some(started) = self.op_started_at
                        && snap.processed > 2
                        && snap.total > snap.processed
                    {
                        if snap.stage == PipelineStage::Sorting
                            && self.eta_total_bytes > snap.bytes_processed
                            && snap.speed_mb_s > 0.05
                        {
                            let inst_bps = snap.speed_mb_s * 1024.0 * 1024.0;
                            self.eta_ema_bps = if self.eta_ema_bps <= 1.0 {
                                inst_bps
                            } else {
                                self.eta_ema_bps * 0.78 + inst_bps * 0.22
                            };
                            let rem_bytes = (self.eta_total_bytes - snap.bytes_processed) as f64;
                            self.eta_seconds =
                                Some((rem_bytes / self.eta_ema_bps.max(1024.0)).ceil() as u64);
                        } else {
                            let elapsed = started.elapsed().as_secs_f64();
                            let rate = snap.processed as f64 / elapsed.max(0.05);
                            self.eta_seconds = Some(
                                ((snap.total - snap.processed) as f64 / rate.max(0.01)) as u64,
                            );
                        }
                    }
                }
                PipelineEvent::Log { level, message } => {
                    self.push_log(level, message);
                }
                PipelineEvent::Finished { operation, result } => {
                    finished = true;
                    self.op_started_at = None;
                    self.eta_seconds = None;
                    self.eta_ema_bps = 0.0;
                    self.eta_total_bytes = 0;
                    self.result.average_speed_mb_per_sec = 0.0;
                    match result {
                        Ok(res) => {
                            if res.cancelled {
                                self.stage = PipelineStage::Cancelled;
                                if matches!(operation, PipelineOperationKind::Sort) {
                                    self.cached_scan_source = None;
                                }
                                self.result.duplicates_found =
                                    self.result.duplicates_found.max(res.duplicates_found);
                                self.result.duplicates_size_bytes =
                                    self.result.duplicates_size_bytes.max(res.duplicates_size_bytes);
                                self.result.duplicates_removed =
                                    self.result.duplicates_removed.max(res.duplicates_removed);
                                self.result.space_saved_bytes =
                                    self.result.space_saved_bytes.max(res.space_saved_bytes);
                                self.result.files_moved = self.result.files_moved.max(res.files_moved);
                                self.result.files_skipped =
                                    self.result.files_skipped.max(res.files_skipped);
                                self.result.errors_count = res.errors_count;
                                self.result.duration_seconds = res.duration_seconds;
                                self.result.average_speed_mb_per_sec = res.average_speed_mb_per_sec;
                                self.push_log(LogLevel::Warning, "Операция остановлена стоп-краном.");
                                if self.settings.sound_notifications {
                                    play_sound_notification_with_volume(true, self.settings.sound_volume);
                                }
                            } else {
                                self.last_error_msg.clear();
                                self.stage = PipelineStage::Completed;
                                match operation {
                                    PipelineOperationKind::Scan => {
                                        self.scan_progress = 1.0;
                                        self.cached_scan_source = Some(self.sources_cache_key());
                                    }
                                    PipelineOperationKind::VerifyBroken => {
                                        self.scan_progress = 1.0;
                                        self.verify_progress = 1.0;
                                        self.cached_scan_source = Some(self.sources_cache_key());
                                        let broken_total = res.error_files.len();
                                        let body = if broken_total == 0 {
                                            format!(
                                                "Проверено файлов: {} ({}).\n\nВсе файлы целы — пустых (0 байт) и повреждённых фото/видео не обнаружено.",
                                                res.total_files,
                                                format_bytes(res.total_size_bytes)
                                            )
                                        } else {
                                            let preview_list = res
                                                .error_files
                                                .iter()
                                                .take(8)
                                                .cloned()
                                                .collect::<Vec<_>>()
                                                .join("\n• ");
                                            format!(
                                                "Проверено файлов: {} ({}).\nОбнаружено битых/пустых файлов: {broken_total}.\n\nПри запуске сортировки все они будут автоматически изолированы в папку «Битые файлы».\n\nПервые найденные:\n• {preview_list}",
                                                res.total_files,
                                                format_bytes(res.total_size_bytes)
                                            )
                                        };
                                        self.dialogs.modal = Some(SteamModal {
                                            title: if broken_total == 0 {
                                                "Проверка битых файлов: всё чисто".to_owned()
                                            } else {
                                                format!("Найдено битых файлов: {broken_total}")
                                            },
                                            body,
                                            is_error: broken_total > 0,
                                            confirm_action: None,
                                        });
                                    }
                                    PipelineOperationKind::Analyze => {
                                        self.scan_progress = 1.0;
                                        self.dedup_progress = 1.0;
                                        self.cached_scan_source = Some(self.sources_cache_key());
                                        let other_files = res
                                            .total_files
                                            .saturating_sub(res.photos_count + res.videos_count);
                                        let eta_line = res
                                            .estimated_sort_seconds
                                            .map(format_duration_ru)
                                            .unwrap_or_else(|| "не определено".to_owned());
                                        self.dialogs.modal = Some(SteamModal {
                                            title: "Отдельный анализ завершён (без изменений)"
                                                .to_owned(),
                                            body: format!(
                                                "Файлы не переносились, не переименовывались и не удалялись.\n\n\
                                                 • Всего файлов: {} ({})\n\
                                                 • Фотографий: {}\n\
                                                 • Видео: {}\n\
                                                 • Остальных файлов (документы, программы и др.): {}\n\
                                                 • Найдено 100% дубликатов: {} (лишнее место: {})\n\n\
                                                 ⏱ Примерное время полной сортировки: ~{}",
                                                res.total_files,
                                                format_bytes(res.total_size_bytes),
                                                res.photos_count,
                                                res.videos_count,
                                                other_files,
                                                res.duplicates_found,
                                                format_bytes(res.duplicates_size_bytes),
                                                eta_line
                                            ),
                                            is_error: false,
                                            confirm_action: None,
                                        });
                                    }
                                    PipelineOperationKind::FindDuplicates => {
                                        self.scan_progress = 1.0;
                                        self.dedup_progress = 1.0;
                                        self.cached_scan_source = Some(self.sources_cache_key());
                                        if res.pending_duplicates.is_empty() {
                                            self.dialogs.modal = Some(SteamModal {
                                                title: "Двойников не обнаружено".to_owned(),
                                                body: "100% побайтовых копий среди описанных файлов не найдено."
                                                    .to_owned(),
                                                is_error: false,
                                                confirm_action: None,
                                            });
                                        } else {
                                            self.dialogs.modal = Some(SteamModal {
                                                title: "Подтверждение удаления 100% копий".to_owned(),
                                                body: format!(
                                                    "Найдено стопроцентных побайтовых копий: {} (объём {}).\nОригиналы (с самой ранней датой) будут сохранены.\nУдалить найденные копии в Корзину?",
                                                    res.pending_duplicates.len(),
                                                    format_bytes(res.duplicates_size_bytes)
                                                ),
                                                is_error: false,
                                                confirm_action: Some(
                                                    ModalConfirmKind::ConfirmDeleteDuplicates,
                                                ),
                                            });
                                        }
                                    }
                                    PipelineOperationKind::DeleteDuplicates => {
                                        self.dedup_progress = 1.0;
                                        self.cached_scan_source = None;
                                        self.result.duplicates_removed = res.duplicates_removed;
                                        self.result.space_saved_bytes = res.space_saved_bytes;
                                        self.result.errors_count = res.errors_count;
                                        self.result.duration_seconds = res.duration_seconds;
                                        self.result.average_speed_mb_per_sec =
                                            res.average_speed_mb_per_sec;
                                        self.result.pending_duplicates.clear();
                                        self.dialogs.modal = Some(SteamModal {
                                            title: "Копии удалены".to_owned(),
                                            body: format!(
                                                "Удалено 100% копий: {} (освобождено {}).\nОшибок: {}",
                                                res.duplicates_removed,
                                                format_bytes(res.space_saved_bytes),
                                                res.errors_count
                                            ),
                                            is_error: res.errors_count > 0,
                                            confirm_action: None,
                                        });
                                        if self.settings.sound_notifications {
                                            play_sound_notification_with_volume(
                                                res.errors_count > 0,
                                                self.settings.sound_volume,
                                            );
                                        }
                                        continue;
                                    }
                                    PipelineOperationKind::Sort => {
                                        self.scan_progress = 1.0;
                                        self.verify_progress = 1.0;
                                        self.dedup_progress = 1.0;
                                        self.sort_progress = 1.0;
                                        self.cached_scan_source = None;
                                        let dupes_note = if res.duplicates_removed > 0 {
                                            format!(
                                                "\nУдалено дубликатов (из папки «Дубликаты»): {} (освобождено {})",
                                                res.duplicates_removed,
                                                format_bytes(res.space_saved_bytes)
                                            )
                                        } else if res.pending_duplicates.is_empty() {
                                            String::new()
                                        } else {
                                            format!(
                                                "\n\nНайдено 100% дубликатов: {} ({}). Оригиналы сохранены.\nНажмите «Да, удалить копии» для перемещения копий в Корзину или «ОТМЕНА», чтобы оставить их на месте.",
                                                res.pending_duplicates.len(),
                                                format_bytes(res.duplicates_size_bytes)
                                            )
                                        };
                                        self.dialogs.modal = Some(SteamModal {
                                            title: "Работа завершена. Все файлы разобраны."
                                                .to_owned(),
                                            body: format!(
                                                "Уложено: {}\nПроверено BLAKE3: {}\nВ «Проверить дату»: {}\nПропущено: {}\nСбоев: {}\nВремя: {:.2} с\n\nТекстовый отчёт сохранён в папке назначения: _Отчёт_сортировки.txt{dupes_note}",
                                                res.files_moved,
                                                res.verified_files,
                                                res.undated_files,
                                                res.files_skipped,
                                                res.errors_count,
                                                res.duration_seconds
                                            ),
                                            is_error: res.errors_count > 0,
                                            confirm_action: if res.pending_duplicates.is_empty() {
                                                None
                                            } else {
                                                Some(ModalConfirmKind::ConfirmDeleteDuplicates)
                                            },
                                        });
                                    }
                                    PipelineOperationKind::Undo => {
                                        self.sort_progress = 1.0;
                                        self.cached_scan_source = None;
                                        self.dialogs.modal = Some(SteamModal {
                                            title: "Реверс · Откат завершён".to_owned(),
                                            body: format!(
                                                "Возвращено файлов: {}\nПропущено: {}\nСбоев: {}",
                                                res.files_moved, res.files_skipped, res.errors_count
                                            ),
                                            is_error: res.errors_count > 0,
                                            confirm_action: None,
                                        });
                                    }
                                }
                                if self.settings.sound_notifications {
                                    if res.errors_count > 0 {
                                        play_sound_notification_with_volume(true, self.settings.sound_volume);
                                    } else if matches!(
                                        operation,
                                        PipelineOperationKind::Scan
                                    | PipelineOperationKind::Analyze
                                    | PipelineOperationKind::FindDuplicates
                                    ) {
                                        play_effect(
                                            SoundEffect::ArchiveStamp,
                                            true,
                                            self.settings.sound_volume,
                                        );
                                    } else {
                                        play_sound_notification_with_volume(false, self.settings.sound_volume);
                                    }
                                }
                                self.result = *res;
                                // Point 6: free heavy scanned_files buffer after Sort/Undo so idle RAM stays minimal
                                if matches!(
                                    operation,
                                    PipelineOperationKind::Sort | PipelineOperationKind::Undo
                                ) {
                                    self.result.scanned_files.clear();
                                    self.result.scanned_files.shrink_to_fit();
                                }
                            }
                        }
                        Err(err) => {
                            self.stage = PipelineStage::Failed;
                            self.last_error_msg = err.clone();
                            self.push_log(LogLevel::Error, format!("Аварийный сбой: {err}"));
                            if self.settings.sound_notifications {
                                play_sound_notification_with_volume(true, self.settings.sound_volume);
                            }
                            self.dialogs.modal = Some(SteamModal {
                                title: "Аварийная остановка".to_owned(),
                                body: err,
                                is_error: true,
                                confirm_action: None,
                            });
                        }
                    }
                }
            }
        }

        if !finished {
            self.worker_rx = Some(rx);
        }
    }

    fn handle_hotkeys(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() {
            return;
        }
        ctx.input(|i| {
            if i.key_pressed(egui::Key::F1) {
                self.dialogs.show_about = true;
            }
            if i.key_pressed(egui::Key::F5) {
                self.hw_monitor.request_full_refresh();
                self.push_log(LogLevel::Info, "Запущено фоновое обновление телеметрии оборудования (F5).");
            }
            if i.key_pressed(egui::Key::Escape) {
                if self.is_busy() {
                    play_effect(
                        SoundEffect::SteamHiss,
                        self.settings.sound_notifications,
                        self.settings.sound_volume,
                    );
                    self.control.cancel();
                } else if self.dialogs.show_preview
                    || self.dialogs.show_system_summary
                    || self.dialogs.show_expert_mode
                    || self.dialogs.show_event_log
                    || self.dialogs.show_quality_inspection
                    || self.dialogs.show_lan_transfer
                    || self.dialogs.show_video_converter
                    || self.dialogs.show_backup_warning
                    || self.dialogs.show_about
                {
                    play_effect(
                        SoundEffect::SwitchClick,
                        self.settings.sound_notifications,
                        self.settings.sound_volume,
                    );
                    self.dialogs.show_preview = false;
                    self.dialogs.show_system_summary = false;
                    self.dialogs.show_expert_mode = false;
                    self.dialogs.show_event_log = false;
                    self.dialogs.show_quality_inspection = false;
                    if self.dialogs.show_lan_transfer {
                        self.dialogs.show_lan_transfer = false;
                        self.dialogs.lan_transfer.stop_all();
                    }
                    self.dialogs.show_video_converter = false;
                    self.dialogs.show_backup_warning = false;
                    self.dialogs.show_about = false;
                }
            }
            if i.modifiers.ctrl
                && i.key_pressed(egui::Key::O)
                && let Some(p) = rfd::FileDialog::new().pick_folder()
            {
                self.source_path = p.to_string_lossy().into_owned();
                self.cached_scan_source = None;
            }
            if i.modifiers.ctrl && i.key_pressed(egui::Key::E) {
                self.dialogs
                    .open_expert_mode(&self.settings, &self.paths.presets_dir);
            }
            if i.modifiers.ctrl && i.key_pressed(egui::Key::L) {
                self.dialogs.show_event_log = true;
            }
            if i.modifiers.ctrl && i.key_pressed(egui::Key::S) && !self.is_busy() {
                self.trigger_sort_with_warning();
            }
            if i.modifiers.ctrl && i.key_pressed(egui::Key::Z) && !self.is_busy() {
                self.request_undo_confirmation();
            }
        });

        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if let Some(first) = dropped.first() {
            let folder = if first.is_dir() {
                first.clone()
            } else {
                first
                    .parent()
                    .map(PathBuf::from)
                    .unwrap_or_else(|| first.clone())
            };
            self.source_path = folder.to_string_lossy().into_owned();
            for extra in dropped.iter().skip(1) {
                let ef = if extra.is_dir() {
                    extra.clone()
                } else {
                    extra.parent().map(PathBuf::from).unwrap_or_else(|| extra.clone())
                };
                let es = ef.to_string_lossy().into_owned();
                if es != self.source_path && !self.extra_sources.contains(&es) {
                    self.extra_sources.push(es);
                }
            }
            self.cached_scan_source = None;
            self.push_log(
                LogLevel::Info,
                format!("Загружен склад перетаскиванием: {}", self.source_path),
            );
        }
    }

    fn trigger_sort_with_warning(&mut self) {
        if self.settings.confirm_large_operations
            && self.result.total_files >= self.settings.large_operation_threshold
        {
            self.dialogs.modal = Some(SteamModal {
                title: "Подтверждение крупного рейса".to_owned(),
                body: format!(
                    "В очереди {} файлов (порог {}). Продолжить сортировку?",
                    self.result.total_files, self.settings.large_operation_threshold
                ),
                is_error: false,
                confirm_action: Some(ModalConfirmKind::StartLargeSort),
            });
            return;
        }
        if self.settings.show_backup_warning
            && !self.settings.skip_backup_warning
            && !self.settings.copy_instead_of_move
            && !self.settings.preview_mode
            && !self.settings.read_only_mode
        {
            self.dialogs.show_backup_warning = true;
        } else {
            self.start_operation(PipelineOperation::Sort);
        }
    }

    fn request_undo_confirmation(&mut self) {
        self.dialogs.modal = Some(SteamModal {
            title: "Подтверждение реверса".to_owned(),
            body: "Вернуть все файлы из последней завершённой сессии сортировки на их исходные места?"
                .to_owned(),
            is_error: false,
            confirm_action: Some(ModalConfirmKind::ConfirmUndo),
        });
    }

    fn overall_progress(&self) -> f32 {
        if self.stage == PipelineStage::Completed {
            return 1.0;
        }
        match self.active_op_kind {
            Some(PipelineOperationKind::Scan) => self.scan_progress.clamp(0.0, 1.0),
            Some(PipelineOperationKind::VerifyBroken) => {
                if self.scan_progress >= 0.999 {
                    self.verify_progress.clamp(0.0, 1.0)
                } else {
                    (self.scan_progress * 0.40 + self.verify_progress * 0.60).clamp(0.0, 1.0)
                }
            }
            Some(PipelineOperationKind::Analyze) => {
                (self.scan_progress * 0.50 + self.dedup_progress * 0.50).clamp(0.0, 1.0)
            }
            Some(PipelineOperationKind::FindDuplicates) => {
                if self.scan_progress >= 0.999 {
                    self.dedup_progress.clamp(0.0, 1.0)
                } else {
                    (self.scan_progress * 0.35 + self.dedup_progress * 0.65).clamp(0.0, 1.0)
                }
            }
            Some(PipelineOperationKind::DeleteDuplicates | PipelineOperationKind::Undo) => {
                self.sort_progress.clamp(0.0, 1.0)
            }
            Some(PipelineOperationKind::Sort) => {
                let scan_done = self.scan_progress >= 0.999 && self.cached_scan_source.is_some();
                if scan_done {
                    (self.verify_progress * 0.20
                        + self.dedup_progress * 0.25
                        + self.sort_progress * 0.55)
                        .clamp(0.0, 1.0)
                } else {
                    (self.scan_progress * 0.20
                        + self.verify_progress * 0.15
                        + self.dedup_progress * 0.20
                        + self.sort_progress * 0.45)
                        .clamp(0.0, 1.0)
                }
            }
            None => 0.0,
        }
    }

    fn locomotive_state(&self) -> LocomotiveState {
        if self.control.is_cancelled() {
            LocomotiveState::Stopping
        } else if self.control.is_paused() {
            LocomotiveState::Paused
        } else if self.is_busy() {
            LocomotiveState::Running
        } else if self.stage == PipelineStage::Completed {
            LocomotiveState::Complete
        } else {
            LocomotiveState::Cold
        }
    }

    fn pipe_stage_accent(&self) -> egui::Color32 {
        if self.is_busy() {
            // Active work: accelerated warm yellow water + active steam
            egui::Color32::from_rgb(245, 195, 45)
        } else {
            // Idle / parked / completed: calm original cyan-blue water without steam
            egui::Color32::from_rgb(44, 198, 192)
        }
    }

    fn draw_header(&mut self, ui: &mut egui::Ui, time_secs: f64) {
        let width = ui.available_width().max(640.0);
        let (rect, header_resp) =
            ui.allocate_exact_size(Vec2::new(width, 90.0), egui::Sense::click_and_drag());
        if self.hovered_resize_dir.is_none()
            && header_resp.drag_started_by(egui::PointerButton::Primary)
        {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if self.hovered_resize_dir.is_none() && header_resp.double_clicked() {
            self.toggle_maximize(ui.ctx());
        }
        let painter = ui.painter();

        draw_vertical_gradient(
            painter,
            rect,
            eframe::egui::Color32::from_rgb(0x22, 0x12, 0x06),
            eframe::egui::Color32::from_rgb(0x11, 0x08, 0x03),
        );
        painter.rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(1.5_f32, C::BR_MID),
            egui::StrokeKind::Inside,
        );

        let speed_mul = if !self.settings.enable_animations || !self.is_busy() {
            0.0
        } else {
            2.4
        };

        // Left & Right sunken iron-brass Gear Bays (`_GearBayWidget`)
        let left_bay = egui::Rect::from_min_size(rect.min + Vec2::new(6.0, 6.0), Vec2::new(98.0, 78.0));
        let right_bay = egui::Rect::from_min_size(Pos2::new(rect.right() - 104.0, rect.top() + 6.0), Vec2::new(98.0, 78.0));
        draw_gear_bay(painter, left_bay);
        draw_gear_bay(painter, right_bay);

        let g1 = draw_gear(
            ui,
            Pos2::new(left_bay.left() + 33.0, left_bay.center().y),
            GearSpec {
                radius: 25.0,
                teeth: 12,
                speed_rad: 0.7 * speed_mul,
                is_copper: false,
                tooltip: "Мастерская механика (Ctrl+E)",
            },
            time_secs,
            "hdr_gear_l1",
        );
        let g2 = draw_gear(
            ui,
            Pos2::new(left_bay.left() + 72.0, left_bay.center().y - 16.0),
            GearSpec {
                radius: 16.0,
                teeth: 9,
                speed_rad: -1.1 * speed_mul,
                is_copper: true,
                tooltip: "Бортовой самописец (Ctrl+L)",
            },
            time_secs,
            "hdr_gear_l2",
        );
        let g3 = draw_gear(
            ui,
            Pos2::new(left_bay.left() + 73.0, left_bay.center().y + 17.0),
            GearSpec {
                radius: 12.0,
                teeth: 8,
                speed_rad: 1.4 * speed_mul,
                is_copper: false,
                tooltip: "О машине и горячие клавиши (F1)",
            },
            time_secs,
            "hdr_gear_l3",
        );

        if g1.clicked() {
            self.dialogs
                .open_expert_mode(&self.settings, &self.paths.presets_dir);
        }
        if g2.clicked() {
            self.dialogs.show_event_log = true;
        }
        if g3.clicked() {
            self.dialogs.show_about = true;
        }
        self.target_rects.insert("gear_big_l", g1.rect);
        self.target_rects.insert("gear_mid_l", g2.rect);
        self.target_rects.insert("gear_small_l", g3.rect);

        let inner = rect.shrink2(Vec2::new(110.0, 10.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
        child.horizontal_centered(|ui| {
            let active = self.is_busy();
            let r_files = ui
                .scope(|ui| {
                    draw_nixie_display(
                        ui,
                        "ФАЙЛОВ",
                        self.result.total_files as u64,
                        6,
                        time_secs,
                        active,
                    );
                })
                .response
                .rect;
            let total_mb = if self.result.total_size_bytes == 0 {
                0
            } else {
                ((self.result.total_size_bytes + 524_288) / (1024 * 1024)).max(1)
            };
            let r_size = ui
                .scope(|ui| {
                    draw_nixie_display(
                        ui,
                        "ОБЪЁМ · МБ",
                        total_mb,
                        5,
                        time_secs,
                        active,
                    );
                })
                .response
                .rect;
            self.target_rects.insert("nixie_files", r_files);
            self.target_rects.insert("nixie_size", r_size);

            let plate_w = (ui.available_width() - 238.0).max(240.0);
            let (plate_rect, plate_resp) =
                ui.allocate_exact_size(Vec2::new(plate_w, 66.0), egui::Sense::click_and_drag());
            if self.hovered_resize_dir.is_none()
                && plate_resp.drag_started_by(egui::PointerButton::Primary)
            {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            if self.hovered_resize_dir.is_none() && plate_resp.double_clicked() {
                self.toggle_maximize(ui.ctx());
            }
            let p = ui.painter();
            draw_vertical_gradient(
                p,
                plate_rect,
                eframe::egui::Color32::from_rgb(0x28, 0x15, 0x06),
                eframe::egui::Color32::from_rgb(0x14, 0x0a, 0x03),
            );
            p.rect_stroke(
                plate_rect,
                CornerRadius::same(5),
                Stroke::new(2.0_f32, C::BR_BASE),
                egui::StrokeKind::Inside,
            );
            p.rect_stroke(
                plate_rect.shrink(3.5),
                CornerRadius::same(3),
                Stroke::new(0.8_f32, C::BR_MID),
                egui::StrokeKind::Inside,
            );
            draw_victorian_corners(p, plate_rect, C::BR_SHINE);
            for pos in [
                plate_rect.left_top() + Vec2::new(7.0, 7.0),
                plate_rect.right_top() + Vec2::new(-7.0, 7.0),
                plate_rect.left_bottom() + Vec2::new(7.0, -7.0),
                plate_rect.right_bottom() + Vec2::new(-7.0, -7.0),
            ] {
                draw_slotted_screw(p, pos, 2.0);
            }
            p.text(
                Pos2::new(plate_rect.center().x, plate_rect.center().y - 10.0) + Vec2::new(1.0, 1.5),
                egui::Align2::CENTER_CENTER,
                "М Е Х А Н И Ч Е С К И Й   С О Р Т И Р О В Щ И К   Ф А Й Л О В",
                FontId::proportional(19.0),
                C::BG_ABYSS,
            );
            p.text(
                Pos2::new(plate_rect.center().x, plate_rect.center().y - 10.0),
                egui::Align2::CENTER_CENTER,
                "М Е Х А Н И Ч Е С К И Й   С О Р Т И Р О В Щ И К   Ф А Й Л О В",
                FontId::proportional(19.0),
                C::TXT_GOLD,
            );
            p.text(
                Pos2::new(plate_rect.center().x, plate_rect.center().y + 14.0),
                egui::Align2::CENTER_CENTER,
                "П А Р О В А Я   А Н А Л И Т И Ч Е С К А Я   М А Ш И Н А   ·   F I L E   S O R T E R   2   v 2 . 4 . 0   ·   Я к о в л е в   А н т о н",
                FontId::proportional(8.4),
                C::TXT_CREAM,
            );

            let r_dupes = ui
                .scope(|ui| {
                    draw_nixie_display(
                        ui,
                        "ДУБЛИКАТЫ",
                        self.result.duplicates_found as u64,
                        5,
                        time_secs,
                        active,
                    );
                })
                .response
                .rect;
            let r_speed = ui
                .scope(|ui| {
                    let live_speed = if self.is_busy() && !self.control.is_paused() {
                        self.result.average_speed_mb_per_sec.max(0.0).round() as u64
                    } else {
                        0
                    };
                    draw_nixie_display(
                        ui,
                        "СКОРОСТЬ · МБ/С",
                        live_speed,
                        5,
                        time_secs,
                        active,
                    );
                })
                .response
                .rect;
            self.target_rects.insert("nixie_dupes", r_dupes);
            self.target_rects.insert("nixie_speed", r_speed);
        });

        // Top-right bay: 3 large steampunk window controls + large Gnome toggle button
        let is_max = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
        let ctrl_specs = [
            ("win_min_btn", "Свернуть окно", 0u8),
            (
                "win_max_btn",
                if is_max {
                    "Восстановить размер окна"
                } else {
                    "Развернуть на весь экран"
                },
                1u8,
            ),
            ("win_close_btn", "Закрыть программу", 2u8),
        ];
        for (idx, (id, tip, kind)) in ctrl_specs.into_iter().enumerate() {
            let btn_rect = Rect::from_min_size(
                Pos2::new(right_bay.left() + 5.0 + idx as f32 * 30.0, right_bay.top() + 5.0),
                Vec2::new(28.0, 24.0),
            );
            let resp = ui
                .interact(btn_rect, egui::Id::new(id), egui::Sense::click())
                .on_hover_text(tip);
            let hov = resp.hovered();
            let wp = ui.painter();
            let fill = match (kind, hov) {
                (2, true) => eframe::egui::Color32::from_rgb(0x8b, 0x22, 0x18),
                (_, true) => eframe::egui::Color32::from_rgb(0x4a, 0x2b, 0x0e),
                _ => eframe::egui::Color32::from_rgb(0x23, 0x14, 0x07),
            };
            let stroke_col = if hov { C::BR_SHINE } else { C::BR_MID };
            wp.rect_filled(btn_rect, CornerRadius::same(4), fill);
            wp.rect_stroke(
                btn_rect,
                CornerRadius::same(4),
                Stroke::new(1.2_f32, stroke_col),
                egui::StrokeKind::Inside,
            );
            let c = btn_rect.center();
            let fg = if hov { C::TXT_GOLD } else { C::TXT_CREAM };
            match kind {
                0 => {
                    wp.line_segment(
                        [Pos2::new(c.x - 5.5, c.y + 4.0), Pos2::new(c.x + 5.5, c.y + 4.0)],
                        Stroke::new(1.8_f32, fg),
                    );
                }
                1 => {
                    wp.rect_stroke(
                        Rect::from_center_size(c, Vec2::splat(10.0)),
                        CornerRadius::ZERO,
                        Stroke::new(1.6_f32, fg),
                        egui::StrokeKind::Inside,
                    );
                }
                _ => {
                    let d = 5.0_f32;
                    wp.line_segment(
                        [Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)],
                        Stroke::new(1.8_f32, fg),
                    );
                    wp.line_segment(
                        [Pos2::new(c.x - d, c.y + d), Pos2::new(c.x + d, c.y - d)],
                        Stroke::new(1.8_f32, fg),
                    );
                }
            }
            if resp.clicked() {
                match kind {
                    0 => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
                    1 => self.toggle_maximize(ui.ctx()),
                    _ => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                }
            }
        }

        // Large Gnome toggle button below window controls in right_bay
        let gnome_btn_rect = Rect::from_min_size(
            Pos2::new(right_bay.left() + 5.0, right_bay.top() + 33.0),
            Vec2::new(88.0, 39.0),
        );
        let gnome_resp = ui
            .interact(
                gnome_btn_rect,
                egui::Id::new("hdr_gnome_toggle_btn"),
                egui::Sense::click(),
            )
            .on_hover_text(if self.gnome.hidden {
                "Включить Гнома-техника на рабочем столе"
            } else {
                "Отключить Гнома-техника (убрать с экрана)"
            });
        self.target_rects.insert("hdr_gnome_toggle", gnome_btn_rect);
        let g_hov = gnome_resp.hovered();
        let g_active = !self.gnome.hidden;
        let gp = ui.painter();
        gp.rect_filled(
            gnome_btn_rect,
            CornerRadius::same(5),
            if g_hov {
                eframe::egui::Color32::from_rgb(0x46, 0x28, 0x0c)
            } else if g_active {
                eframe::egui::Color32::from_rgb(0x2c, 0x19, 0x08)
            } else {
                eframe::egui::Color32::from_rgb(0x1a, 0x0f, 0x06)
            },
        );
        gp.rect_stroke(
            gnome_btn_rect,
            CornerRadius::same(5),
            Stroke::new(
                1.3_f32,
                if g_hov {
                    C::BR_SHINE
                } else if g_active {
                    C::BR_BASE
                } else {
                    C::BR_DARK
                },
            ),
            egui::StrokeKind::Inside,
        );
        let avatar_rect = Rect::from_min_size(
            Pos2::new(gnome_btn_rect.left() + 4.0, gnome_btn_rect.top() + 3.5),
            Vec2::splat(32.0),
        );
        gp.circle_filled(
            avatar_rect.center(),
            15.5,
            eframe::egui::Color32::from_rgb(0x18, 0x0e, 0x05),
        );
        gp.circle_stroke(
            avatar_rect.center(),
            15.5,
            Stroke::new(1.2_f32, if g_active { C::BR_SHINE } else { C::BR_DARK }),
        );
        if let Some(tex_id) = self.gnome.icon_texture_id(ui.ctx()) {
            let tint = if g_active || g_hov {
                eframe::egui::Color32::WHITE
            } else {
                eframe::egui::Color32::from_rgba_unmultiplied(150, 150, 150, 160)
            };
            gp.image(
                tex_id,
                avatar_rect.shrink(3.0),
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                tint,
            );
        }
        gp.text(
            Pos2::new(gnome_btn_rect.left() + 41.0, gnome_btn_rect.center().y - 6.0),
            egui::Align2::LEFT_CENTER,
            "ГНОМ",
            egui::FontId::proportional(10.5),
            if g_active || g_hov { C::TXT_GOLD } else { C::TXT_DIM },
        );
        gp.text(
            Pos2::new(gnome_btn_rect.left() + 41.0, gnome_btn_rect.center().y + 7.5),
            egui::Align2::LEFT_CENTER,
            if g_active { "ВКЛ" } else { "ВЫКЛ" },
            egui::FontId::proportional(9.0),
            if g_active { C::LED_GREEN } else { C::TXT_DIM },
        );
        if gnome_resp.clicked() {
            if self.gnome.hidden {
                self.gnome.restore_default();
            } else {
                self.gnome.hidden = true;
                self.gnome.bubble_visible = false;
                self.gnome.spotlight.clear();
            }
        }
    }

    fn draw_folder_chip(
        ui: &mut egui::Ui,
        id_salt: &str,
        full_w: f32,
        path_str: &str,
        is_error: bool,
        enabled: bool,
    ) -> (Rect, bool) {
        let h = 25.0_f32;
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(full_w, h), egui::Sense::hover());
        let p = ui.painter();
        let border_col = if is_error { C::LED_HOT } else { C::BR_MID };
        p.rect_filled(rect, CornerRadius::same(4), C::BG_ABYSS);
        p.rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(1.0_f32, border_col),
            egui::StrokeKind::Inside,
        );

        // Vector folder icon on the left (no emoji boxes).
        draw_steampunk_icon(
            p,
            SteamIcon::Folder,
            Pos2::new(rect.left() + 12.0, rect.center().y),
            13.0,
            if is_error { C::LED_HOT } else { C::BR_LIGHT },
        );

        // Compact remove `×` button on the right edge inside the chip.
        let x_rect = Rect::from_center_size(
            Pos2::new(rect.right() - 12.0, rect.center().y),
            Vec2::new(18.0, 18.0),
        );
        let x_resp = ui.interact(
            x_rect,
            ui.id().with(("folder_chip_x", id_salt)),
            if enabled {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            },
        );
        let x_hov = enabled && x_resp.hovered();
        if x_hov {
            p.rect_filled(x_rect, CornerRadius::same(3), egui::Color32::from_rgb(0x46, 0x1e, 0x12));
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let x_col = if !enabled {
            C::TXT_DIM
        } else if x_hov {
            C::LED_HOT
        } else {
            C::TXT_PARCH
        };
        let xc = x_rect.center();
        let xd = 3.8_f32;
        p.line_segment([Pos2::new(xc.x - xd, xc.y - xd), Pos2::new(xc.x + xd, xc.y + xd)], Stroke::new(1.3_f32, x_col));
        p.line_segment([Pos2::new(xc.x - xd, xc.y + xd), Pos2::new(xc.x + xd, xc.y - xd)], Stroke::new(1.3_f32, x_col));

        // Left-truncated path text clipped cleanly between folder icon and `×`.
        let text_left = rect.left() + 24.0;
        let text_right = x_rect.left() - 4.0;
        let text_w = (text_right - text_left).max(24.0);
        let display = truncate_path_middle(path_str, (text_w / 6.2) as usize);
        let text_clip = Rect::from_min_max(
            Pos2::new(text_left, rect.top()),
            Pos2::new(text_right, rect.bottom()),
        );
        p.with_clip_rect(text_clip).text(
            Pos2::new(text_left, rect.center().y),
            egui::Align2::LEFT_CENTER,
            display,
            FontId::monospace(10.0),
            if is_error { C::LED_HOT } else { C::TXT_PARCH },
        );

        let _ = resp.on_hover_text(path_str);
        let _ = x_resp.clone().on_hover_text("Убрать папку из списка (файлы на диске не удаляются)");
        (rect, enabled && x_resp.clicked())
    }

    fn draw_left_panel(&mut self, ui: &mut egui::Ui, _time_secs: f64) {
        let busy = self.is_busy();
        let full_w = (ui.available_width() - 4.0).max(150.0);
        let has_primary = !self.source_path.trim().is_empty();
        let sources_count = usize::from(has_primary) + self.extra_sources.len();
        let has_src = sources_count > 0;
        let has_dest = !self.dest_path.trim().is_empty();

        // Sync toggle automatically if destination path is populated externally.
        if has_dest {
            self.custom_dest_enabled = true;
        }

        let src_header = if sources_count == 0 {
            "1. ОТКУДА БРАТЬ ФАЙЛЫ".to_owned()
        } else {
            format!("1. ОТКУДА БРАТЬ ФАЙЛЫ ({sources_count})")
        };
        draw_section_header(ui, &src_header);
        ui.add_space(4.0);

        if sources_count == 0 {
            // Progressive disclosure: clean single button until the first folder is chosen.
            let b_src = steam_button_with_icon(
                ui,
                "ВЫБРАТЬ ПАПКУ",
                SteamIcon::Folder,
                SteamStyle::Brass,
                Vec2::new(full_w, 30.0),
                !busy,
            )
            .on_hover_text(
                "Выбрать папку с неразобранными файлами (Ctrl+O).\n• Можно также выбрать целый диск в списке справа или перетащить папку мышкой прямо в окно.\n• Ничего не изменяет и не удаляет до запуска сортировки.",
            );
            self.target_rects.insert("btn_src", b_src.rect);
            self.target_rects.insert("src_edit", b_src.rect);
            self.target_rects.insert("btn_src_add", b_src.rect);
            if b_src.clicked()
                && let Some(p) = rfd::FileDialog::new().pick_folder()
            {
                self.source_path = p.to_string_lossy().into_owned();
                self.cached_scan_source = None;
            }
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new("Перетащите папку сюда или выберите диск справа")
                    .size(9.5)
                    .color(C::TXT_DIM),
            );
        } else {
            // Show removable folder chips for primary and extra sources.
            let mut remove_primary = false;
            if has_primary {
                let path_copy = self.source_path.clone();
                let (chip_r, clicked_x) =
                    Self::draw_folder_chip(ui, "src_primary", full_w, &path_copy, false, !busy);
                self.target_rects.insert("src_edit", chip_r);
                remove_primary = clicked_x;
                ui.add_space(3.0);
            }
            let mut remove_extra_idx = None;
            for (idx, path_str) in self.extra_sources.iter().enumerate() {
                let chip_id = format!("src_extra_{idx}");
                let (_, clicked_x) =
                    Self::draw_folder_chip(ui, &chip_id, full_w, path_str, false, !busy);
                if clicked_x {
                    remove_extra_idx = Some(idx);
                }
                ui.add_space(3.0);
            }
            if let Some(i) = remove_extra_idx {
                self.extra_sources.remove(i);
                self.cached_scan_source = None;
            }
            if remove_primary {
                if !self.extra_sources.is_empty() {
                    self.source_path = self.extra_sources.remove(0);
                    self.cached_scan_source = None;
                } else {
                    self.source_path.clear();
                    self.extra_sources.clear();
                    self.cached_scan_source = None;
                    self.drive_picker_open = false;
                    self.result = SortResult::default();
                    self.scan_progress = 0.0;
                    self.verify_progress = 0.0;
                    self.dedup_progress = 0.0;
                    self.sort_progress = 0.0;
                    self.scan_sublabel.clear();
                    self.verify_sublabel.clear();
                    self.dedup_sublabel.clear();
                    self.sort_sublabel.clear();
                    self.stage = PipelineStage::Idle;
                    self.active_op_kind = None;
                    self.locomotive.reset();
                }
            }

            ui.add_space(1.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let half_w = ((full_w - 4.0) / 2.0).max(80.0);
                let b_src = steam_button_with_icon(
                    ui,
                    "ВЫБРАТЬ ДРУГУЮ",
                    SteamIcon::Folder,
                    SteamStyle::Brass,
                    Vec2::new(half_w, 27.0),
                    !busy,
                )
                .on_hover_text(
                    "Заменить основную папку на другую (Ctrl+O).\n• Сами файлы на диске останутся нетронутыми.",
                );
                self.target_rects.insert("btn_src", b_src.rect);
                if b_src.clicked()
                    && let Some(p) = rfd::FileDialog::new().pick_folder()
                {
                    self.source_path = p.to_string_lossy().into_owned();
                    self.cached_scan_source = None;
                }
                let b_add = steam_button_with_icon(
                    ui,
                    "ДОБАВИТЬ ЕЩЁ",
                    SteamIcon::Plus,
                    SteamStyle::Teal,
                    Vec2::new(half_w, 27.0),
                    !busy,
                )
                .on_hover_text(
                    "Добавить ещё одну папку в общий разбор.\n• Объединяет фото и видео с разных дисков или флешек в один архив и отсеивает дубликаты между ними.",
                );
                self.target_rects.insert("btn_src_add", b_add.rect);
                if b_add.clicked()
                    && let Some(p) = rfd::FileDialog::new().pick_folder()
                {
                    let s = p.to_string_lossy().into_owned();
                    if self.source_path.trim().is_empty() {
                        self.source_path = s;
                        self.cached_scan_source = None;
                    } else if s != self.source_path && !self.extra_sources.contains(&s) {
                        self.extra_sources.push(s);
                        self.cached_scan_source = None;
                    }
                }
            });
        }

        let invalid_nesting = self.has_forbidden_nesting();
        draw_copper_divider(ui);
        draw_section_header(ui, "2. КУДА СКЛАДЫВАТЬ");
        ui.add_space(3.0);

        // Clear radio toggle: Auto next to source vs custom folder.
        let r_auto = ui.add_enabled(
            !busy,
            egui::RadioButton::new(!self.custom_dest_enabled, "Авто (рядом с исходником)"),
        );
        if r_auto.clicked() {
            self.custom_dest_enabled = false;
            self.dest_path.clear();
        }
        let r_custom = ui.add_enabled(
            !busy,
            egui::RadioButton::new(self.custom_dest_enabled, "В свою папку:"),
        );
        if r_custom.clicked() {
            self.custom_dest_enabled = true;
        }
        self.target_rects.insert("dest_edit", r_custom.rect);

        if self.custom_dest_enabled {
            ui.add_space(3.0);
            if has_dest {
                let dst_copy = self.dest_path.clone();
                let (chip_r, clicked_x) = Self::draw_folder_chip(
                    ui,
                    "dst_chip",
                    full_w,
                    &dst_copy,
                    invalid_nesting,
                    !busy,
                );
                self.target_rects.insert("dest_edit", chip_r);
                if clicked_x {
                    self.dest_path.clear();
                    self.custom_dest_enabled = false;
                }
                ui.add_space(3.0);
            }
            if invalid_nesting {
                ui.label(
                    egui::RichText::new("Запрещён системный каталог Windows!")
                        .size(9.5)
                        .color(C::LED_HOT),
                );
                ui.add_space(2.0);
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let half_w = ((full_w - 4.0) / 2.0).max(80.0);
                let b_dest = steam_button_with_icon(
                    ui,
                    "ВЫБРАТЬ",
                    SteamIcon::FolderOut,
                    SteamStyle::Brass,
                    Vec2::new(half_w, 27.0),
                    !busy,
                )
                .on_hover_text(
                    "Выбрать папку, куда будут разложены отсортированные файлы по годам, месяцам и категориям.",
                );
                self.target_rects.insert("btn_dest", b_dest.rect);
                if b_dest.clicked()
                    && let Some(p) = rfd::FileDialog::new().pick_folder()
                {
                    self.dest_path = p.to_string_lossy().into_owned();
                    self.custom_dest_enabled = true;
                }
                let b_dopen = steam_button_with_icon(
                    ui,
                    "ОТКРЫТЬ",
                    SteamIcon::FolderOpen,
                    SteamStyle::Teal,
                    Vec2::new(half_w, 27.0),
                    has_dest,
                )
                .on_hover_text(
                    "Открыть выбранную папку назначения в Проводнике Windows.",
                );
                self.target_rects.insert("btn_dest_open", b_dopen.rect);
                if b_dopen.clicked() {
                    let target = self.dest_path.trim().to_owned();
                    if !std::path::Path::new(&target).exists() {
                        self.push_log(
                            LogLevel::Warning,
                            format!("Папка назначения ещё не создана: {target}"),
                        );
                    } else if let Err(err) =
                        std::process::Command::new("explorer").arg(&target).spawn()
                    {
                        self.push_log(
                            LogLevel::Warning,
                            format!("Не удалось открыть проводник: {err}"),
                        );
                    }
                }
            });
        } else {
            self.target_rects.insert("btn_dest", r_auto.rect);
            self.target_rects.insert("btn_dest_open", r_custom.rect);
        }

        draw_copper_divider(ui);
        draw_section_header(ui, "3. ИНСТРУМЕНТЫ И НАСТРОЙКИ");
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let half_w = ((full_w - 4.0) / 2.0).max(90.0);
            let b_sys = steam_button_with_icon(
                ui,
                "ПАСПОРТ ПК",
                SteamIcon::Gear,
                SteamStyle::Brass,
                Vec2::new(half_w, 27.0),
                true,
            )
            .on_hover_text(
                "Открыть «Паспорт ПК» (F5): подробная сводка по процессору, памяти, видеокарте, дискам, температурам и запущенным процессам.\n• Подскажет оптимальные настройки скорости именно для вашего компьютера.",
            );
            self.target_rects.insert("system_info_btn", b_sys.rect);
            if b_sys.clicked() {
                self.hw_monitor.request_full_refresh();
                self.dialogs.show_system_summary = true;
            }
            let b_exp = steam_button_with_icon(
                ui,
                "НАСТРОЙКИ",
                SteamIcon::Wrench,
                SteamStyle::Orange,
                Vec2::new(half_w, 27.0),
                true,
            )
            .on_hover_text(
                "Открыть расширенные настройки программы (Ctrl+E).\n• Здесь можно настроить правила переименования фото и видео, фильтры файлов, количество потоков, звук, анимации, пар у курсора и пресеты.",
            );
            self.target_rects.insert("expert_mode_btn", b_exp.rect);
            if b_exp.clicked() {
                self.dialogs
                    .open_expert_mode(&self.settings, &self.paths.presets_dir);
            }
        });
        ui.add_space(3.0);
        let b_wifi = steam_button_with_icon(
            ui,
            "WI-FI ПЕРЕДАЧА",
            SteamIcon::Bolt,
            SteamStyle::Green,
            Vec2::new(full_w, 30.0),
            true,
        )
        .on_hover_text(
            "Передача фото и видео по домашнему Wi-Fi без сжатия (1-в-1 с сохранением оригинальных дат):\n• С телефона на ПК по QR-коду прямо через браузер (ничего скачивать не нужно).\n• Выбор папки сохранения и кнопка «Открыть папку» прямо в окне.\n• Между двумя компьютерами в одной сети с полной проверкой каждого файла.",
        );
        self.target_rects.insert("btn_wifi", b_wifi.rect);
        if b_wifi.clicked() {
            self.dialogs.show_lan_transfer = true;
        }
        ui.add_space(3.0);
        let b_mp4 = steam_button_with_icon(
            ui,
            "КОНВЕРТАЦИЯ ВИДЕО В MP4",
            SteamIcon::Gear,
            SteamStyle::Orange,
            Vec2::new(full_w, 30.0),
            true,
        )
        .on_hover_text(
            "Конвертер ВСЕХ видеоформатов в универсальный MP4 (MOV, AVI, MKV, WMV, 3GP, WEBM, MTS, FLV, VOB, MPG, MOD, TS и др.):\n• Выбор целой папки или отдельных файлов + кнопка «Открыть папку» с готовыми MP4.\n• Ускорение на видеокарте NVIDIA или быстрая перепаковка, с автоматическим переходом на CPU H.264 для редких кодеков.\n• Бережно сохраняет оригинальные даты съёмки и создания.",
        );
        self.target_rects.insert("btn_mp4", b_mp4.rect);
        if b_mp4.clicked() {
            self.dialogs.show_video_converter = true;
        }
        ui.add_space(3.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let half_w = ((full_w - 4.0) / 2.0).max(90.0);
            let (insp_lbl, insp_style) = if self.dialogs.inspection_busy {
                ("ИНСПЕКЦИЯ...", SteamStyle::Teal)
            } else {
                ("ИНСПЕКЦИЯ", SteamStyle::Dark)
            };
            let b_insp = steam_button_with_icon(
                ui,
                insp_lbl,
                SteamIcon::Magnifier,
                insp_style,
                Vec2::new(half_w, 27.0),
                !busy,
            )
            .on_hover_text(
                "Проверка качества архива (безопасный режим без автоудаления):\n• Находит визуально похожие фотографии (серийная съёмка, пережатые копии) и повреждённые изображения/архивы.\n• Вы сами решаете, какие копии отправить в Корзину.",
            );
            self.target_rects.insert("btn_inspect", b_insp.rect);
            if b_insp.clicked() {
                self.dialogs.show_quality_inspection = true;
            }
            let auto_lbl = if self.autopilot.is_some() {
                "АВТО: ВКЛ"
            } else {
                "АВТОПИЛОТ"
            };
            let auto_style = if self.autopilot.is_some() {
                SteamStyle::Green
            } else {
                SteamStyle::Dark
            };
            let auto_tip = if let Some(w) = &self.autopilot {
                format!(
                    "Автопилот АКТИВЕН для: {}\nНовые файлы автоматически обрабатываются через 2 сек.\nНажмите, чтобы остановить.",
                    w.watch_dir.display()
                )
            } else if has_src {
                "Включить фоновый Автопилот для выбранной папки.\n• Программа будет следить за папкой и автоматически раскладывать новые фото и видео через 2 секунды после их появления."
                    .to_owned()
            } else {
                "Автоматический дежурный сортировщик папки.\n• Следит за выбранной папкой и сам раскладывает каждый новый появившийся файл (через 2 сек после копирования).\n• Чтобы включить — сначала выберите папку в «1. ОТКУДА БРАТЬ ФАЙЛЫ»."
                    .to_owned()
            };
            let b_auto = steam_button_with_icon(
                ui,
                auto_lbl,
                SteamIcon::Bolt,
                auto_style,
                Vec2::new(half_w, 27.0),
                !busy && (has_src || self.autopilot.is_some()),
            )
            .on_hover_text(auto_tip);
            self.target_rects.insert("btn_autopilot", b_auto.rect);
            if b_auto.clicked() {
                self.toggle_autopilot();
            }
        });

        draw_copper_divider(ui);
        draw_section_header(ui, "4. ПУЛЬТ СОРТИРОВКИ");
        ui.add_space(3.0);
        let b_scan = steam_button_with_icon(
            ui,
            "1. АНАЛИЗ ФАЙЛОВ",
            SteamIcon::Magnifier,
            SteamStyle::Green,
            Vec2::new(full_w, 27.0),
            !busy && has_src,
        )
        .on_hover_text(
            "Шаг 1 (только анализ — ничего не меняет и не удаляет):\n• Сканирует выбранные папки, подсчитывает фото, видео, документы и другие типы, читает оригинальные внутренние даты.\n• Обновляет правую панель «ТИПЫ ФАЙЛОВ» и сводку.",
        );
        self.target_rects.insert("btn_scan", b_scan.rect);
        self.target_rects.insert("btn_analyze", b_scan.rect);
        if b_scan.clicked() {
            self.start_operation(PipelineOperation::Scan);
        }
        ui.add_space(3.0);
        let b_verify = steam_button_with_icon(
            ui,
            "2. ПРОВЕРКА БИТЫХ ФАЙЛОВ",
            SteamIcon::Eye,
            SteamStyle::Teal,
            Vec2::new(full_w, 27.0),
            !busy && has_src,
        )
        .on_hover_text(
            "Шаг 2 (только проверка целостности — файлы не трогает):\n• Проверяет все файлы на нулевой размер (0 байт), повреждённые заголовки фото и битые видеоконтейнеры (включая отсутствие индекса moov).\n• Показывает список найденных битых файлов.",
        );
        self.target_rects.insert("btn_verify", b_verify.rect);
        if b_verify.clicked() {
            self.start_operation(PipelineOperation::VerifyBroken);
        }
        ui.add_space(3.0);
        let b_dedup = steam_button_with_icon(
            ui,
            "3. ПОИСК ДУБЛИКАТОВ",
            SteamIcon::Dedup,
            SteamStyle::Purple,
            Vec2::new(full_w, 27.0),
            !busy && has_src,
        )
        .on_hover_text(
            "Шаг 3 (поиск 100% копий с отдельным подтверждением удаления):\n• Находит все побайтово одинаковые копии файлов (даже с разными именами).\n• После поиска предлагает удалить лишние копии в Корзину, сохранив оригиналы.",
        );
        self.target_rects.insert("btn_dedup", b_dedup.rect);
        if b_dedup.clicked() {
            self.start_operation(PipelineOperation::FindDuplicates);
        }
        ui.add_space(3.0);
        draw_copper_divider(ui);
        ui.add_space(2.0);
        let b_careful = steam_button_with_icon(
            ui,
            "БЕРЕЖНАЯ СОРТИРОВКА",
            SteamIcon::Check,
            SteamStyle::Blue,
            Vec2::new(full_w, 27.0),
            !busy && has_src && !invalid_nesting,
        )
        .on_hover_text(
            "Полная сортировка (автоматически проходит все 4 шага: Анализ -> Проверка битых -> Дубликаты -> Сортировка):\n• Аккуратно копирует с 100% проверкой целостности каждого файла перед удалением исходника.\n• Рекомендуется для переноса между разными дисками.",
        );
        if b_careful.clicked() {
            self.settings.fast_direct_move = false;
            let _ = save_settings_atomic(&self.paths.settings_path, &self.settings);
            self.trigger_sort_with_warning();
        }
        ui.add_space(3.0);
        let b_fast = steam_button_with_icon(
            ui,
            "БЫСТРАЯ СОРТИРОВКА (СМЕЛАЯ)",
            SteamIcon::Bolt,
            SteamStyle::Orange,
            Vec2::new(full_w, 27.0),
            !busy && has_src && !invalid_nesting && !self.settings.copy_instead_of_move,
        )
        .on_hover_text(
            "Полная сортировка на одном диске (автоматически проходит все 4 шага: Анализ -> Проверка битых -> Дубликаты -> Сортировка):\n• Мгновенно перемещает файлы внутри одного диска без перезаписи гигабайтов.\n• Недоступна при включённом «Безопасном копировании».",
        );
        if b_fast.clicked() {
            self.settings.fast_direct_move = true;
            let _ = save_settings_atomic(&self.paths.settings_path, &self.settings);
            self.trigger_sort_with_warning();
        }
        self.target_rects.insert("btn_sort_careful", b_careful.rect);
        self.target_rects.insert("btn_sort_fast", b_fast.rect);
        self.target_rects
            .insert("btn_sort", b_careful.rect.union(b_fast.rect));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let half_w = ((full_w - 4.0) / 2.0).max(90.0);
            let b_undo = steam_button_with_icon(
                ui,
                "РЕВЕРС · ОТКАТ",
                SteamIcon::Undo,
                SteamStyle::Dark,
                Vec2::new(half_w, 27.0),
                !busy,
            )
            .on_hover_text(
                "Отменить последнюю сортировку (Ctrl+Z):\n• Возвращает все перенесённые файлы обратно в исходные папки и удаляет пустые созданные каталоги.",
            );
            self.target_rects.insert("btn_undo", b_undo.rect);
            if b_undo.clicked() {
                self.request_undo_confirmation();
            }
            let b_prev = steam_button_with_icon(
                ui,
                "ПРОСМОТР",
                SteamIcon::Eye,
                SteamStyle::Teal,
                Vec2::new(half_w, 27.0),
                !busy,
            )
            .on_hover_text(
                "Открыть окно предпросмотра файлов:\n• Показывает найденные фото, видео и документы с их датами и будущим маршрутом укладки ещё до запуска сортировки.",
            );
            self.target_rects.insert("btn_preview", b_prev.rect);
            if b_prev.clicked() {
                play_effect(
                    SoundEffect::PneumaticWhoosh,
                    self.settings.sound_notifications,
                    self.settings.sound_volume,
                );
                self.dialogs.show_preview = true;
            }
        });
        ui.add_space(5.0);
        let (safe_lbl, safe_icon, safe_style, safe_tip) = if self.settings.copy_instead_of_move {
            (
                "БЕЗОПАСНОЕ КОПИРОВАНИЕ: ВКЛ",
                SteamIcon::Check,
                SteamStyle::Green,
                "Режим «Безопасное копирование» ВКЛЮЧЁН:\n• Все исходные файлы останутся на своих местах в целости, а в папку назначения будут созданы проверенные копии.\n• Нажмите, чтобы переключить на обычный перенос.",
            )
        } else {
            (
                "БЕЗОПАСНОЕ КОПИРОВАНИЕ: ВЫКЛ",
                SteamIcon::FolderOut,
                SteamStyle::Dark,
                "Режим «Безопасное копирование» ВЫКЛЮЧЕН:\n• После сортировки и проверки файлы переносятся в новый архив (старая папка очищается, место не дублируется).\n• Нажмите, чтобы включить копирование с сохранением всех исходников.",
            )
        };
        let b_safe = steam_button_with_icon(
            ui,
            safe_lbl,
            safe_icon,
            safe_style,
            Vec2::new(full_w, 30.0),
            !busy,
        )
        .on_hover_text(safe_tip);
        if b_safe.clicked() {
            self.settings.copy_instead_of_move = !self.settings.copy_instead_of_move;
            let _ = save_settings_atomic(&self.paths.settings_path, &self.settings);
            if let Some(existing) = self.autopilot.take() {
                let watch_dir = existing.watch_dir.clone();
                existing.stop();
                let dst = PathBuf::from(self.dest_path.trim());
                if let Ok(w) = AutopilotWatcher::start(
                    watch_dir,
                    dst,
                    self.settings.clone(),
                    self.paths.clone(),
                ) {
                    self.autopilot = Some(w);
                    let mode_tag = if self.settings.copy_instead_of_move {
                        "Безопасное копирование"
                    } else {
                        "Перенос"
                    };
                    self.push_log(
                        LogLevel::Info,
                        format!("Автопилот переключён в режим: {mode_tag}."),
                    );
                }
            }
        }
        self.target_rects.insert("chk_safe_copy", b_safe.rect);
    }

    fn draw_left_panel_footer(&mut self, ui: &mut egui::Ui) {
        let busy = self.is_busy();
        let full_w = (ui.available_width() - 4.0).max(150.0);
        ui.add_space(4.0);
        draw_copper_divider(ui);
        ui.add_space(3.0);
        let (pause_lbl, pause_icon) = if !busy {
            ("ПАУЗА", SteamIcon::Pause)
        } else if self.control.is_paused() {
            ("ПРОДОЛЖИТЬ", SteamIcon::Play)
        } else {
            ("МАЛЫЙ ХОД", SteamIcon::Pause)
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let half_w = ((full_w - 4.0) / 2.0).max(90.0);
            let b_pause = steam_button_with_icon(
                ui,
                pause_lbl,
                pause_icon,
                SteamStyle::Teal,
                Vec2::new(half_w, 30.0),
                busy,
            )
            .on_hover_text(
                "Поставить текущую операцию на паузу или продолжить с того же места (активна во время работы).",
            );
            self.target_rects.insert("btn_pause", b_pause.rect);
            if b_pause.clicked() {
                let paused = self.control.toggle_pause();
                self.stage = if paused {
                    self.pre_pause_stage = Some(self.stage);
                    self.locomotive.trigger_pause();
                    PipelineStage::Paused
                } else {
                    self.locomotive.trigger_resume();
                    self.pre_pause_stage.take().unwrap_or(PipelineStage::Sorting)
                };
            }
            let b_cancel = steam_button_with_icon(
                ui,
                "СТОП-КРАН",
                SteamIcon::Stop,
                SteamStyle::Red,
                Vec2::new(half_w, 30.0),
                busy,
            )
            .on_hover_text(
                "Безопасно остановить текущую операцию (клавиша Escape).\n• Уже обработанные файлы останутся целыми, текущий файл корректно завершится или отменится без повреждения.",
            );
            self.target_rects.insert("btn_cancel", b_cancel.rect);
            if b_cancel.clicked() {
                self.locomotive.trigger_stop();
                self.control.cancel();
            }
        });
    }

    fn draw_center_panel(&mut self, ui: &mut egui::Ui, time_secs: f64) {
        let busy = self.is_busy();

        draw_section_header(ui, "ТЕЛЕГРАФНАЯ ПЕРФОЛЕНТА");
        ui.add_space(2.0);
        let ticker_msg = if !self.current_file_path.is_empty() {
            format!("[{}]  {}", self.stage.plaque_text(), self.current_file_path)
        } else if !self.source_path.trim().is_empty() {
            format!(
                "Выбран источник: {}   •   Нажмите «1. ОПИСЬ И АНАЛИЗ» или запустите сортировку",
                self.source_path.trim()
            )
        } else {
            "Выберите папку в «1. ОТКУДА БРАТЬ ФАЙЛЫ» (или кликните по диску справа)   •   Система готова к работе"
                .to_owned()
        };
        let ticker_tip = if self.current_file_path.is_empty() {
            "Телеграфная перфолента — живая строка текущего файла.\n• Во время работы здесь плавно движется путь к файлу, который программа обрабатывает прямо сейчас.\n• Помогает сразу убедиться, что программа не зависла на большом видео или архиве.".to_owned()
        } else {
            format!(
                "Сейчас в обработке:\n{}\n\nЛента в реальном времени показывает текущий файл на конвейере.",
                self.current_file_path
            )
        };
        let ticker_r = ui
            .scope(|ui| {
                draw_ticker_tape(
                    ui,
                    &ticker_msg,
                    time_secs,
                    busy,
                    self.settings.enable_animations,
                )
                .on_hover_text(ticker_tip);
            })
            .response
            .rect;
        self.target_rects.insert("ticker", ticker_r);

        draw_copper_divider(ui);
        // Inline `ПАРОВОЙ КОНВЕЙЕР` header + right-aligned `StatusPlaque` (`main_window.png`)
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(
                Vec2::new((ui.available_width() - 166.0).max(120.0), 22.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| draw_section_header(ui, "ПАРОВОЙ КОНВЕЙЕР"),
            );
            let status_r = ui
                .scope(|ui| {
                    draw_status_plaque(ui, self.stage);
                })
                .response
                .rect;
            self.target_rects.insert("status_lbl", status_r);
        });
        ui.add_space(3.0);
        brass_panel(ui, None, |ui| {
            let panel_top_y = ui.min_rect().top() - 7.0;
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width((ui.available_width() - 304.0).max(180.0));
                    let r_bscan = ui
                        .scope(|ui| {
                            draw_steam_progress_bar(
                                ui,
                                "1. АНАЛИЗ ФАЙЛОВ:",
                                &self.scan_sublabel,
                                self.scan_progress,
                                C::LED_LIME,
                                time_secs,
                                self.stage == PipelineStage::Scanning,
                            );
                        })
                        .response
                        .on_hover_text(
                            "Шкала 1-го этапа «1. АНАЛИЗ ФАЙЛОВ» (только чтение — файлы не трогаются).\n• Подсчитывает количество и объём фото, видео, документов и других категорий.\n• Считывает оригинальные внутренние даты создания из метаданных файлов.",
                        )
                        .rect;
                    self.target_rects.insert("bar_scan", r_bscan);
                    ui.add_space(2.0);
                    let r_bverify = ui
                        .scope(|ui| {
                            draw_steam_progress_bar(
                                ui,
                                "2. ПРОВЕРКА БИТЫХ ФАЙЛОВ:",
                                &self.verify_sublabel,
                                self.verify_progress,
                                C::LED_TEAL,
                                time_secs,
                                self.stage == PipelineStage::Verifying,
                            );
                        })
                        .response
                        .on_hover_text(
                            "Шкала 2-го этапа «2. ПРОВЕРКА БИТЫХ ФАЙЛОВ».\n• Проверяет каждый файл на нулевой размер (0 байт), повреждённые заголовки фото и структуру видеоконтейнеров (индекс moov).\n• При сортировке все битые файлы автоматически изолируются в папку «Битые файлы».",
                        )
                        .rect;
                    self.target_rects.insert("bar_verify", r_bverify);
                    ui.add_space(2.0);
                    let r_bdedup = ui
                        .scope(|ui| {
                            draw_steam_progress_bar(
                                ui,
                                "3. ПОИСК ДУБЛИКАТОВ:",
                                &self.dedup_sublabel,
                                self.dedup_progress,
                                C::LED_PURPLE,
                                time_secs,
                                self.stage == PipelineStage::Deduplicating,
                            );
                        })
                        .response
                        .on_hover_text(
                            "Шкала 3-го этапа «3. ПОИСК ДУБЛИКАТОВ».\n• Находит все 100% побайтово одинаковые копии файлов.\n• Сохраняет самый ранний/лучший оригинал, а дубликаты предлагает удалить или убирает по настройкам.",
                        )
                        .rect;
                    self.target_rects.insert("bar_dedup", r_bdedup);
                    ui.add_space(2.0);
                    let r_bsort = ui
                        .scope(|ui| {
                            draw_steam_progress_bar(
                                ui,
                                "4. СОРТИРОВКА ФАЙЛОВ:",
                                &self.sort_sublabel,
                                self.sort_progress,
                                C::BR_BASE,
                                time_secs,
                                matches!(self.stage, PipelineStage::Sorting | PipelineStage::Undoing),
                            );
                        })
                        .response
                        .on_hover_text(
                            "Шкала 4-го этапа «4. СОРТИРОВКА ФАЙЛОВ».\n• Раскладывает фото и видео по годам/месяцам/дням, файлы без даты — в «Проверить дату», битые — в «Битые файлы», а остальные — по категориям.",
                        )
                        .rect;
                    self.target_rects.insert("bar_sort", r_bsort);
                });

                ui.add_space(6.0);
                let cpu_sub = if self.hw.cpu_freq_mhz > 0 {
                    format!(
                        "{}п · {:.1}ГГц",
                        self.hw.logical_cores,
                        self.hw.cpu_freq_mhz as f64 / 1000.0
                    )
                } else {
                    format!("{} потоков", self.hw.logical_cores)
                };
                let gauge_sz = if ui.ctx().screen_rect().width() < 1260.0 {
                    74.0
                } else {
                    92.0
                };
                let r_cpu = draw_manometer(
                    ui,
                    "CPU",
                    self.hw.cpu_usage_percent,
                    &cpu_sub,
                    C::LED_AMBER,
                    gauge_sz,
                    "man_cpu",
                );
                let cpu_rect = r_cpu.rect;
                self.target_rects.insert("cpu_gauge", cpu_rect);
                if r_cpu
                    .on_hover_text(format!(
                        "Процессор: {} ({:.0}%)\nНажмите для вкладки CPU в «Паспорте машины»",
                        self.hw.cpu_brand, self.hw.cpu_usage_percent
                    ))
                    .clicked()
                {
                    self.hw_monitor.request_full_refresh();
                    self.dialogs.system_tab = SystemTab::Cpu;
                    self.dialogs.show_system_summary = true;
                }

                let ram_sub = format!("{:.1}/{:.0} ГБ", self.hw.ram_used_gb, self.hw.ram_total_gb);
                let r_ram = draw_manometer(
                    ui,
                    "RAM",
                    self.hw.ram_used_percent,
                    &ram_sub,
                    C::LED_GREEN,
                    gauge_sz,
                    "man_ram",
                );
                let ram_rect = r_ram.rect;
                self.target_rects.insert("pressure_gauge", ram_rect);
                if r_ram
                    .on_hover_text(format!(
                        "Оперативная память: {:.1} из {:.1} ГБ ({:.0}%)\nНажмите для вкладки RAM в «Паспорте машины»",
                        self.hw.ram_used_gb, self.hw.ram_total_gb, self.hw.ram_used_percent
                    ))
                    .clicked()
                {
                    self.hw_monitor.request_full_refresh();
                    self.dialogs.system_tab = SystemTab::Ram;
                    self.dialogs.show_system_summary = true;
                }

                let gpu_sub = if self.hw.gpu_vram_total_gb > 0.0 {
                    format!(
                        "{:.1}/{:.0} ГБ",
                        self.hw.gpu_vram_used_gb, self.hw.gpu_vram_total_gb
                    )
                } else {
                    "нет данных".to_owned()
                };
                let r_gpu = draw_manometer(
                    ui,
                    "GPU",
                    self.hw.gpu_vram_used_percent,
                    &gpu_sub,
                    C::CU_BRIGHT,
                    gauge_sz,
                    "man_gpu",
                );
                let gpu_rect = r_gpu.rect;
                self.target_rects.insert("gpu_gauge", gpu_rect);
                if r_gpu
                    .on_hover_text(format!(
                        "Видеокарта: {}\nВидеопамять: {:.1} из {:.1} ГБ ({:.0}%)",
                        self.hw.gpu_name,
                        self.hw.gpu_vram_used_gb,
                        self.hw.gpu_vram_total_gb,
                        self.hw.gpu_vram_used_percent
                    ))
                    .clicked()
                {
                    self.hw_monitor.request_full_refresh();
                    self.dialogs.system_tab = SystemTab::Gpu;
                    self.dialogs.show_system_summary = true;
                }

                // Plumb copper supply pipes from top of all three manometers into the panel roof
                let p = ui.painter();
                for rect_g in [cpu_rect, ram_rect, gpu_rect] {
                    let gx = rect_g.center().x;
                    let pipe_top = panel_top_y.min(rect_g.top() - 2.0);
                    let pipe_bot = rect_g.top() + 3.0;
                    if pipe_bot > pipe_top + 2.0 {
                        let feed = Rect::from_min_max(Pos2::new(gx - 3.5, pipe_top), Pos2::new(gx + 3.5, pipe_bot));
                        crate::presentation::theme::draw_horizontal_gradient(p, feed, C::CU_DARK, C::CU_MID);
                        p.line_segment(
                            [Pos2::new(gx - 1.0, pipe_top), Pos2::new(gx - 1.0, pipe_bot)],
                            Stroke::new(1.2_f32, C::CU_BRIGHT),
                        );
                        let nut = Rect::from_center_size(Pos2::new(gx, pipe_bot - 1.0), Vec2::new(11.0, 5.0));
                        p.rect_filled(nut, 1.0, C::BR_BASE);
                        p.rect_stroke(nut, 1.0, Stroke::new(0.8_f32, C::BG_ABYSS), egui::StrokeKind::Inside);
                    }
                }
            });
        });

        draw_copper_divider(ui);
        draw_section_header(ui, "СВОДКА ОПЕРАЦИИ");
        ui.add_space(3.0);
        let mut card_rects = [Rect::NOTHING; 8];
        brass_panel(ui, None, |ui| {
            let mode_badge = if self.settings.preview_mode || self.settings.read_only_mode {
                "Режим: Только осмотр (без записи)"
            } else if self.settings.copy_instead_of_move {
                "Режим: Безопасное копирование (исходники целы)"
            } else if self.settings.fast_direct_move {
                "Режим: Быстрая (смелая) сортировка — мгновенный перенос"
            } else {
                "Режим: Бережная пересборка (100% проверка)"
            };
            let has_src = !self.source_path.trim().is_empty() || !self.extra_sources.is_empty();
            let has_dst = !self.dest_path.trim().is_empty();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                ui.label(
                    egui::RichText::new(if has_src {
                        "1. Источник: выбран [OK]"
                    } else {
                        "1. Выберите папку-источник"
                    })
                    .size(10.5)
                    .color(if has_src { C::LED_LIME } else { C::TXT_GOLD }),
                );
                ui.label(
                    egui::RichText::new(if has_dst {
                        "2. Назначение: задано [OK]"
                    } else {
                        "2. Назначение: авто (рядом с источником)"
                    })
                    .size(10.5)
                    .color(if has_dst { C::LED_LIME } else { C::TXT_CREAM }),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(mode_badge)
                            .size(10.0)
                            .color(C::TXT_PARCH),
                    );
                });
            });
            ui.add_space(4.0);

            let eta_text = match self.eta_seconds {
                Some(s) => format!("{:02}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60),
                None => "--:--:--".to_owned(),
            };
            let (err_clicked, rects) = draw_metrics_grid(ui, &self.result, &eta_text);
            card_rects = rects;
            if err_clicked {
                self.log_filters.show_error = true;
                self.log_filters.show_warning = false;
                self.log_filters.show_info = false;
                self.log_filters.show_success = false;
            }
        });
        let card_keys = [
            "card_files",
            "card_size",
            "card_dupes_found",
            "card_dupes_removed",
            "card_sorted",
            "card_speed",
            "card_elapsed",
            "card_errors",
        ];
        for (key, r) in card_keys.into_iter().zip(card_rects) {
            self.target_rects.insert(key, r);
        }

        draw_copper_divider(ui);
        ui.horizontal(|ui| {
            draw_section_header(ui, "БОРТОВОЙ ЖУРНАЛ");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let b_log = steam_button_with_icon(
                    ui,
                    "Экспорт / Самописец",
                    SteamIcon::Scroll,
                    SteamStyle::Teal,
                    Vec2::new(150.0, 22.0),
                    true,
                )
                .on_hover_text("Открыть подробный Бортовой самописец и экспорт логов (Ctrl+L)");
                self.target_rects.insert("log_btn", b_log.rect);
                if b_log.clicked() {
                    self.dialogs.show_event_log = true;
                }
            });
        });
        ui.add_space(3.0);
        let log_rects = draw_log_panel(ui, &self.logs, &mut self.log_filters);
        self.target_rects.insert("search_edit", log_rects.search_edit);
        self.target_rects.insert("error_check", log_rects.error_check);
        self.target_rects.insert("warn_check", log_rects.warn_check);
        self.target_rects.insert("info_check", log_rects.info_check);
        self.target_rects.insert("done_check", log_rects.done_check);
        self.target_rects.insert("log_panel", log_rects.log_panel);
        if let Some(entry) = log_rects.double_clicked_entry {
            self.dialogs.modal = Some(SteamModal {
                title: format!("Диагностика записи ({})", entry.level.russian_label()),
                body: format!(
                    "Время: {}\nУровень: {}\n\nСообщение:\n{}\n\nСовет: используйте «Бортовой самописец» (Ctrl+L) для экспорта или фильтрации.",
                    entry.timestamp.format("%Y-%m-%d %H:%M:%S"),
                    entry.level.russian_label(),
                    entry.message
                ),
                is_error: entry.level == LogLevel::Error,
                confirm_action: None,
            });
        }
    }

    fn draw_right_panel_header(&self, ui: &mut egui::Ui, time_secs: f64) {
        let width = ui.available_width().max(180.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 36.0), egui::Sense::hover());
        let p = ui.painter();
        draw_vertical_gradient(
            p,
            rect,
            eframe::egui::Color32::from_rgb(0x28, 0x16, 0x06),
            eframe::egui::Color32::from_rgb(0x14, 0x0a, 0x03),
        );
        p.rect_stroke(rect, CornerRadius::same(4), Stroke::new(1.2_f32, C::BR_MID), egui::StrokeKind::Inside);

        let speed = if !self.settings.enable_animations {
            0.0
        } else if self.is_busy() {
            2.0
        } else {
            0.5
        };
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(2.0)));
        child.horizontal(|ui| {
            let _ = draw_gear(
                ui,
                Pos2::new(rect.left() + 18.0, rect.center().y),
                GearSpec { radius: 13.0, teeth: 10, speed_rad: speed, is_copper: false, tooltip: "Регистр отсеков" },
                time_secs,
                "reg_gear_1",
            );
            let _ = draw_gear(
                ui,
                Pos2::new(rect.left() + 38.0, rect.center().y - 6.0),
                GearSpec { radius: 8.5, teeth: 8, speed_rad: -speed * 1.4, is_copper: true, tooltip: "Привод" },
                time_secs,
                "reg_gear_2",
            );
            let _ = draw_gear(
                ui,
                Pos2::new(rect.left() + 39.0, rect.center().y + 9.0),
                GearSpec { radius: 6.5, teeth: 7, speed_rad: speed * 1.8, is_copper: false, tooltip: "Шестерня" },
                time_secs,
                "reg_gear_3",
            );
            ui.painter().line_segment(
                [Pos2::new(rect.left() + 52.0, rect.top() + 5.0), Pos2::new(rect.left() + 52.0, rect.bottom() - 5.0)],
                Stroke::new(1.5_f32, C::BR_MID),
            );
            ui.add_space(56.0);
            ui.vertical(|ui| {
                ui.label(egui::RichText::new("СВОДКА И ДИСКИ").strong().size(12.5).color(C::TXT_GOLD));
                ui.label(egui::RichText::new("ТИПЫ ФАЙЛОВ И СВОБОДНОЕ МЕСТО").size(9.2).color(C::TXT_DIM));
            });
        });
    }

    fn draw_right_panel(&mut self, ui: &mut egui::Ui, _time_secs: f64) {
        draw_section_header(ui, "ТИПЫ ФАЙЛОВ (НАЖМИТЕ ДЛЯ ПРОСМОТРА)");
        ui.add_space(3.0);
        let cats_r = ui
            .scope(|ui| {
                brass_panel(ui, None, |ui| {
                    let selected_pv = self.selected_category == Some(CategoryId::PhotoVideo);
                    if draw_named_category_row(
                        ui,
                        "Фотографии",
                        "Фото",
                        (0xff, 0xb8, 0x30),
                        self.result.photos_count,
                        self.result.photos_bytes,
                        self.result.total_files,
                        selected_pv,
                    )
                    .clicked()
                    {
                        self.selected_category = if selected_pv { None } else { Some(CategoryId::PhotoVideo) };
                        self.dialogs.preview_filter_cat = Some(CategoryId::PhotoVideo);
                        self.dialogs.show_preview = true;
                    }
                    ui.add_space(3.0);
                    if draw_named_category_row(
                        ui,
                        "Видео",
                        "Видео",
                        (0xff, 0x70, 0x30),
                        self.result.videos_count,
                        self.result.videos_bytes,
                        self.result.total_files,
                        selected_pv,
                    )
                    .clicked()
                    {
                        self.selected_category = if selected_pv { None } else { Some(CategoryId::PhotoVideo) };
                        self.dialogs.preview_filter_cat = Some(CategoryId::PhotoVideo);
                        self.dialogs.show_preview = true;
                    }
                    ui.add_space(3.0);
                    for cat in CategoryId::ALL
                        .into_iter()
                        .filter(|c| *c != CategoryId::PhotoVideo)
                    {
                        let (count, bytes) = self.result.category_stats.get(&cat).copied().unwrap_or((0, 0));
                        let selected = self.selected_category == Some(cat);
                        let plain_label = match cat {
                            CategoryId::Documents => "Документы",
                            CategoryId::Audio => "Аудио / Музыка",
                            CategoryId::Archives => "Архивы",
                            CategoryId::Programs => "Программы",
                            CategoryId::Code => "Код и скрипты",
                            CategoryId::Other => "Прочее",
                            CategoryId::PhotoVideo => "Фото и видео",
                        };
                        if draw_named_category_row(
                            ui,
                            plain_label,
                            cat.as_str(),
                            cat.rgb(),
                            count,
                            bytes,
                            self.result.total_files,
                            selected,
                        )
                        .clicked()
                        {
                            self.selected_category = if selected { None } else { Some(cat) };
                            self.dialogs.preview_filter_cat = Some(cat);
                            self.dialogs.show_preview = true;
                        }
                        ui.add_space(3.0);
                    }
                });
            })
            .response
            .rect;
        self.target_rects.insert("categories_box", cats_r);

        draw_copper_divider(ui);
        draw_section_header(ui, "МЕСТО НА ДИСКАХ (КЛИК — ВЫБРАТЬ)");
        ui.add_space(3.0);
        let disks_r = ui
            .scope(|ui| {
                if let Some(mount) = draw_disks_list(ui, &self.hw) {
                    self.source_path = mount;
                    self.cached_scan_source = None;
                }
            })
            .response
            .rect;
        self.target_rects.insert("disk_info_widget", disks_r);
    }
}

impl eframe::App for SteampunkSorterApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame_time).as_secs_f32();
        self.last_frame_time = now;

        self.handle_window_resize_chrome(ctx);
        self.poll_worker();
        self.poll_autopilot_and_inspector();
        self.handle_hotkeys(ctx);

        // Guard against closing the window mid-flight while files are moving/deduplicating
        if ctx.input(|i| i.viewport().close_requested()) && self.is_busy() && !self.force_close_requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.dialogs.modal = Some(SteamModal {
                title: "Выход во время активного рейса".to_owned(),
                body: "Сейчас выполняется обработка файлов! Если прервать её принудительно, текущая операция будет остановлена.\n\nОстановить машину и выйти?".to_owned(),
                is_error: true,
                confirm_action: Some(ModalConfirmKind::ConfirmExitWhileBusy),
            });
        }

        // Persist window dimensions (only when genuinely windowed) with a 600ms debounce
        let (is_maximized, monitor_size) = ctx.input(|i| {
            let vp = i.viewport();
            (vp.maximized.unwrap_or(false), vp.monitor_size)
        });
        let screen = ctx.screen_rect();
        let is_pseudo_max = monitor_size
            .is_some_and(|mon| screen.width() >= mon.x * 0.96 && screen.height() >= mon.y * 0.96);
        if !is_maximized
            && !is_pseudo_max
            && screen.width() >= 1040.0
            && screen.height() >= 680.0
            && ((screen.width() - self.last_saved_window.0).abs() > 24.0
                || (screen.height() - self.last_saved_window.1).abs() > 24.0)
        {
            self.last_saved_window = (screen.width(), screen.height());
            self.pending_window_save = Some((screen.width(), screen.height(), Instant::now()));
        }
        if let Some((w, h, scheduled_at)) = self.pending_window_save
            && (scheduled_at.elapsed() >= Duration::from_millis(600)
                || ctx.input(|i| i.viewport().close_requested()))
        {
            self.pending_window_save = None;
            let _ = save_window_state(
                &self.paths.window_state_path,
                &WindowState {
                    width: w,
                    height: h,
                },
            );
        }

        if let Some(updated_hw) = self.hw_monitor.poll_if_updated(&mut self.hw_version) {
            self.hw = updated_hw;
            let busy = self.settings.background_priority && self.hw.cpu_usage_percent > 75.0;
            self.control
                .system_busy
                .store(busy, std::sync::atomic::Ordering::Relaxed);
        }
        self.dialogs.hw_refreshing = self.hw_monitor.is_full_refreshing();
        if self.dialogs.show_system_summary && self.dialogs.hw_refreshing {
            ctx.request_repaint_after(Duration::from_millis(120));
        }

        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        let hw_poll_interval = if !self.is_busy() && minimized {
            Duration::from_secs(10)
        } else if self.is_busy() {
            Duration::from_millis(2000)
        } else {
            Duration::from_millis(4000)
        };
        if self.last_hw_poll.elapsed() >= hw_poll_interval {
            self.hw_monitor.request_fast_refresh();
            self.last_hw_poll = Instant::now();
        }

        let time_secs = ctx.input(|i| i.time);
        // Point 6: <= 5% total resources when parked/idle (`НА СТОЯНКЕ`);
        // smooth ~30 FPS only while active or locomotive/steam cooldown is finishing.
        if minimized {
            ctx.request_repaint_after(Duration::from_millis(1000));
        } else if (self.is_busy()
            || self.locomotive.has_active_effects()
            || self.smoke.has_active_burst()
            || self.cursor.has_active_particles())
            && self.settings.enable_animations
        {
            ctx.request_repaint_after(Duration::from_millis(33));
        } else if self.settings.enable_animations {
            // Gentle ~6 FPS idle drift for steam/water/lamps keeping CPU/GPU < 5%
            ctx.request_repaint_after(Duration::from_millis(160));
        } else if self.is_busy() {
            ctx.request_repaint_after(Duration::from_millis(100));
        } else {
            ctx.request_repaint_after(Duration::from_millis(1000));
        }

        let pipe_accent = self.pipe_stage_accent();

        // Top Header + Copper Smoke Manifold
        let top_resp = egui::TopBottomPanel::top("steampunk_header")
            .frame(egui::Frame::new().fill(C::BG_DEEP).inner_margin(egui::Margin::symmetric(6, 4)))
            .show(ctx, |ui| {
                self.draw_header(ui, time_secs);
                if self.smoke.show(
                    ui,
                    self.is_busy(),
                    self.settings.enable_animations,
                    pipe_accent,
                    dt,
                ) {
                    self.push_log(
                        LogLevel::Info,
                        format!(
                            "Клапан пара в норме · память процесса Steampunk File Sorter 2: {:.1} МБ · {}",
                            self.hw.process_memory_mb,
                            format_bytes(self.result.total_size_bytes)
                        ),
                    );
                }
            });
        let top_panel_bottom = top_resp.response.rect.bottom();

        // Bottom Locomotive Track & 7-Segment Clocks (`bottom_bar.py` 1:1)
        let bottom_resp = egui::TopBottomPanel::bottom("steampunk_bottom")
            .frame(egui::Frame::new().fill(C::BG_DEEP).inner_margin(egui::Margin {
                left: 6,
                right: 6,
                top: 8,
                bottom: 4,
            }))
            .show(ctx, |ui| {
                let panel_rect = ui.max_rect().expand2(Vec2::new(6.0, 6.0));
                crate::presentation::widgets::locomotive::draw_bottom_bar_chrome(ui.painter(), panel_rect);
                let progress = self.overall_progress();
                let loco_state = self.locomotive_state();
                self.locomotive.show(
                    ui,
                    progress,
                    loco_state,
                    self.eta_seconds,
                    self.settings.enable_animations,
                    dt,
                );
                let lrects = self.locomotive.last_rects;
                self.target_rects.insert("locomotive", lrects.track);
                self.target_rects.insert("percent_display", lrects.percent_display);
                self.target_rects.insert("eta_display", lrects.eta_display);
                self.target_rects.insert("datetime_display", lrects.datetime_display);
            });
        self.bottom_panel_rect = bottom_resp.response.rect;

        // Advance vertical side sight-glass pipes
        self.side_pipes
            .step(self.is_busy(), self.settings.enable_animations, dt);

        let compact = screen.width() < 1260.0;

        // Left Control Deck (outer 34px gutter reserved for the left vertical water/steam pipe)
        egui::SidePanel::left("steampunk_left")
            .resizable(true)
            .default_width(if compact { 256.0 } else { 308.0 })
            .width_range(244.0..=386.0)
            .frame(egui::Frame::new().fill(C::BG_DEEP).inner_margin(egui::Margin {
                left: 36,
                right: 14,
                top: 4,
                bottom: 4,
            }))
            .show(ctx, |ui| {
                let panel_rect = ui.max_rect();
                draw_chassis_background(ui.painter(), panel_rect);
                let scroll_h = (ui.available_height() - 48.0).max(120.0);
                egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(4, 0))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("left_panel_scroll")
                            .max_height(scroll_h)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                self.draw_left_panel(ui, time_secs);
                            });
                        self.draw_left_panel_footer(ui);
                    });
                draw_vertical_copper_pipe(
                    ui.painter(),
                    panel_rect.right() - 2.0,
                    panel_rect.top(),
                    panel_rect.bottom(),
                );
            });

        // Right Analytical Register (outer 34px gutter reserved for the right vertical water/steam pipe)
        egui::SidePanel::right("steampunk_right")
            .resizable(true)
            .default_width(if compact { 260.0 } else { 318.0 })
            .width_range(244.0..=380.0)
            .frame(egui::Frame::new().fill(C::BG_DEEP).inner_margin(egui::Margin {
                left: 10,
                right: 34,
                top: 4,
                bottom: 4,
            }))
            .show(ctx, |ui| {
                let panel_rect = ui.max_rect();
                draw_chassis_background(ui.painter(), panel_rect);
                self.draw_right_panel_header(ui, time_secs);
                ui.add_space(4.0);
                egui::ScrollArea::vertical().show(ui, |ui| {
                    self.draw_right_panel(ui, time_secs);
                });
                draw_vertical_copper_pipe(
                    ui.painter(),
                    panel_rect.left() + 2.0,
                    panel_rect.top(),
                    panel_rect.bottom(),
                );
            });

        // Center Conveyor & Telemetry Deck with Victorian chassis grid backdrop
        let center_resp = egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(C::BG_DEEP).inner_margin(egui::Margin::symmetric(6, 4)))
            .show(ctx, |ui| {
                draw_chassis_background(ui.painter(), ui.max_rect());
                if ui.available_height() < 560.0 {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        self.draw_center_panel(ui, time_secs);
                    });
                } else {
                    self.draw_center_panel(ui, time_secs);
                }
            });
        self.center_panel_rect = center_resp.response.rect;

        // Draw continuous Π-arch left & right vertical copper sight-glass pipes aligned directly
        // with the top SmokeManifold elbows (screen.left + 22, screen.right - 22) down to bottom bar.
        // Placed in Order::Background *after* panels so it sits in the 34px side gutter on the same
        // layer level as the top pipe and strictly underneath tooltips, gnome bubbles, and dialogs.
        let pipe_painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Background,
            egui::Id::new("side_arch_pipes"),
        ));
        let y_top = top_panel_bottom - 2.0;
        let y_bot = self.bottom_panel_rect.top() + 2.0;
        if y_bot > y_top + 40.0 {
            self.side_pipes.draw_pipe(
                &pipe_painter,
                SidePipeSpec {
                    side_idx: 0,
                    x: screen.left() + 22.0,
                    y_top,
                    y_bot,
                    progress_01: self.overall_progress(),
                    steaming: self.is_busy(),
                    animations_enabled: self.settings.enable_animations,
                    water_accent: pipe_accent,
                },
            );
            self.side_pipes.draw_pipe(
                &pipe_painter,
                SidePipeSpec {
                    side_idx: 1,
                    x: screen.right() - 22.0,
                    y_top,
                    y_bot,
                    progress_01: self.overall_progress(),
                    steaming: self.is_busy(),
                    animations_enabled: self.settings.enable_animations,
                    water_accent: pipe_accent,
                },
            );
        }

        // Floating Gnome Assistant + Spotlight overlay (`gnome_*.py` 1:1)
        let current_mode = match self.stage {
            PipelineStage::Scanning | PipelineStage::Verifying => Some("scan"),
            PipelineStage::Deduplicating => Some("dedup"),
            PipelineStage::Sorting => Some("sort"),
            PipelineStage::Undoing => Some("undo"),
            _ => None,
        };
        let has_scan = self.cached_scan_source.is_some() || self.result.total_files > 0;
        let gnome_ctx = GnomeContext {
            src_path: self.source_path.trim(),
            dest_path: self.dest_path.trim(),
            dest_valid: !self.has_forbidden_nesting(),
            has_scan,
            scan_count: self.result.total_files,
            operation_active: self.is_busy(),
            paused: self.control.is_paused(),
            current_mode,
            sort_completed: self.stage == PipelineStage::Completed && self.sort_progress >= 0.99,
            last_error: &self.last_error_msg,
        };
        let any_modal_open = self.dialogs.show_preview
            || self.dialogs.show_system_summary
            || self.dialogs.show_expert_mode
            || self.dialogs.show_event_log
            || self.dialogs.show_quality_inspection
            || self.dialogs.show_lan_transfer
            || self.dialogs.show_video_converter
            || self.dialogs.show_backup_warning
            || self.dialogs.show_about
            || self.dialogs.modal.is_some();
        let empty_rects = HashMap::new();
        let gnome_rects = if any_modal_open {
            &empty_rects
        } else {
            &self.target_rects
        };
        let animations_enabled = self.settings.enable_animations;
        let gnome_settings_changed = self.gnome.show(
            ctx,
            &gnome_ctx,
            &self.hw,
            &mut self.settings,
            self.center_panel_rect,
            self.bottom_panel_rect,
            gnome_rects,
            animations_enabled,
            dt,
        );
        if gnome_settings_changed {
            let _ = save_settings_atomic(&self.paths.settings_path, &self.settings);
        }

        // Modal Dialogs
        let dest_dir = PathBuf::from(self.dest_path.trim());
        let action = {
            let mut dctx = DialogContext {
                hw: &self.hw,
                settings: &mut self.settings,
                logs: &self.logs,
                scanned_files: &self.result.scanned_files,
                source_dir: self.source_path.trim(),
                dest_dir: &dest_dir,
                presets_dir: &self.paths.presets_dir,
            };
            self.dialogs.show_all(ctx, &mut dctx)
        };
        match action {
            DialogAction::None => {}
            DialogAction::RefreshHardware => {
                self.hw_monitor.request_full_refresh();
                self.push_log(LogLevel::Info, "Паспорт машины: запущено фоновое обновление данных.");
            }
            DialogAction::ApplyRecommendedSettings => {
                self.settings.auto_hardware_tuning = true;
                apply_hardware_auto_tuning(&mut self.settings, &self.hw);
                let _ = save_settings_atomic(&self.paths.settings_path, &self.settings);
                self.push_log(
                    LogLevel::Success,
                    format!(
                        "Применены рекомендации: {} потоков, буфер {} КБ.",
                        self.settings.thread_count, self.settings.io_buffer_size_kb
                    ),
                );
            }
            DialogAction::SaveSettings(updated) => {
                self.settings = *updated;
                apply_os_background_priority(self.settings.background_priority);
                if let Err(err) = save_settings_atomic(&self.paths.settings_path, &self.settings) {
                    self.push_log(LogLevel::Error, format!("Ошибка сохранения настроек: {err}"));
                } else {
                    self.push_log(LogLevel::Success, "Калибровка узлов сохранена.");
                }
            }
            DialogAction::ConfirmStartSort => {
                let _ = save_settings_atomic(&self.paths.settings_path, &self.settings);
                self.start_operation(PipelineOperation::Sort);
            }
            DialogAction::ConfirmDeleteDuplicates => {
                let pending = std::mem::take(&mut self.result.pending_duplicates);
                if !pending.is_empty() {
                    self.start_operation(PipelineOperation::DeleteDuplicates(pending));
                }
            }
            DialogAction::ConfirmUndo => {
                self.start_operation(PipelineOperation::Undo);
            }
            DialogAction::ExportDoubtfulFiles => {
                if let Some(report) = &self.dialogs.inspection_report {
                    let dst = if self.dest_path.trim().is_empty() {
                        PathBuf::from(self.source_path.trim())
                    } else {
                        PathBuf::from(self.dest_path.trim())
                    };
                    if dst.as_os_str().is_empty() {
                        self.push_log(
                            LogLevel::Warning,
                            "Укажите «Архив назначения» для сохранения папки «Сомнительные файлы».",
                        );
                    } else {
                        match export_doubtful_files(report, &dst, self.settings.io_buffer_size_kb) {
                            Ok(copied) => self.push_log(
                                LogLevel::Success,
                                format!(
                                    "Скопировано {} спорных файлов в «{}\\Сомнительные файлы».",
                                    copied,
                                    dst.display()
                                ),
                            ),
                            Err(err) => self.push_log(
                                LogLevel::Error,
                                format!("Ошибка экспорта спорных файлов: {err}"),
                            ),
                        }
                    }
                }
            }
            DialogAction::RecycleSimilarPhotos => {
                if let Some(report) = &mut self.dialogs.inspection_report {
                    let mut recycled = 0_usize;
                    let mut freed = 0_u64;
                    for group in &report.similar_groups {
                        for (member, _) in &group.members {
                            if member.path.exists() && trash::delete(&member.path).is_ok() {
                                recycled += 1;
                                freed = freed.saturating_add(member.size);
                            }
                        }
                    }
                    report.similar_groups.clear();
                    self.push_log(
                        LogLevel::Success,
                        format!(
                            "В Корзину отправлено {recycled} пережатых копий фото (освобождено {}), оригиналы сохранены.",
                            format_bytes(freed)
                        ),
                    );
                }
            }
            DialogAction::ScanFolderForPreview(folder) => {
                self.source_path = folder.to_string_lossy().into_owned();
                self.extra_sources.clear();
                self.cached_scan_source = None;
                self.dialogs.show_preview = true;
                self.start_operation(PipelineOperation::Scan);
            }
            DialogAction::RunQualityInspection => {
                if !self.result.scanned_files.is_empty() && self.inspection_rx.is_none() {
                    self.inspection_rx = Some(spawn_quality_inspection(
                        self.result.scanned_files.clone(),
                        self.settings.thread_count,
                    ));
                    self.push_log(
                        LogLevel::Info,
                        "Запущена инспекция качества (dHash + проверка ZIP/изображений)...",
                    );
                }
            }
            DialogAction::ClearLogs => {
                self.logs.clear();
            }
            DialogAction::ExportLogsCsv => {
                if let Some(p) = export_logs(&self.logs, false) {
                    self.push_log(
                        LogLevel::Success,
                        format!("Журнал экспортирован в CSV: {}", p.display()),
                    );
                }
            }
            DialogAction::ExportLogsHtml => {
                if let Some(p) = export_logs(&self.logs, true) {
                    self.push_log(
                        LogLevel::Success,
                        format!("Журнал экспортирован в HTML: {}", p.display()),
                    );
                }
            }
            DialogAction::SaveReportTxt => {
                if let Some(p) = rfd::FileDialog::new()
                    .set_file_name("Отчёт_сортировки.txt")
                    .save_file()
                {
                    let text = crate::infrastructure::report::format_archive_report_txt(&self.result);
                    match std::fs::write(&p, text) {
                        Ok(()) => self.push_log(
                            LogLevel::Success,
                            format!("Текстовый отчёт сохранён: {}", p.display()),
                        ),
                        Err(err) => self.push_log(
                            LogLevel::Error,
                            format!("Ошибка сохранения отчёта: {err}"),
                        ),
                    }
                }
            }
            DialogAction::ConfirmForceExit => {
                self.control.cancel();
                self.force_close_requested = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }

        // Draw borderless resize edge glow and brass bottom-right grip (when not maximized)
        self.draw_window_resize_overlay(ctx);

        // Draw steampunk brass cursor + optional steam trail on the top-most overlay layer
        let cursor_steam = self.settings.enable_animations && self.settings.cursor_steam_enabled;
        self.cursor.show(ctx, cursor_steam, dt);
    }
}

/// Detects which borderless window edge or corner the pointer is hovering.
/// Corners (14×14 px) always take priority over edges (6 px).
#[must_use]
fn detect_resize_direction(screen: Rect, pos: Pos2) -> Option<egui::viewport::ResizeDirection> {
    if !screen.contains(pos) {
        return None;
    }
    use egui::viewport::ResizeDirection as Rd;
    let corner = 14.0_f32;
    let edge = 6.0_f32;

    let dl = pos.x - screen.left();
    let dr = screen.right() - pos.x;
    let dt = pos.y - screen.top();
    let db = screen.bottom() - pos.y;

    if dl <= corner && dt <= corner {
        return Some(Rd::NorthWest);
    }
    if dr <= corner && dt <= corner {
        return Some(Rd::NorthEast);
    }
    if dl <= corner && db <= corner {
        return Some(Rd::SouthWest);
    }
    if dr <= corner && db <= corner {
        return Some(Rd::SouthEast);
    }

    if dt <= edge {
        Some(Rd::North)
    } else if db <= edge {
        Some(Rd::South)
    } else if dl <= edge {
        Some(Rd::West)
    } else if dr <= edge {
        Some(Rd::East)
    } else {
        None
    }
}

/// Truncates a long filesystem path cleanly while keeping the drive prefix and final folder visible.
fn truncate_path_middle(path: &str, max_chars: usize) -> String {
    let max_chars = max_chars.max(12);
    let chars: Vec<char> = path.chars().collect();
    if chars.len() <= max_chars {
        return path.to_owned();
    }
    let keep_head = 6.min(max_chars / 3);
    let keep_tail = max_chars.saturating_sub(keep_head + 3);
    let head: String = chars[..keep_head].iter().collect();
    let tail: String = chars[chars.len().saturating_sub(keep_tail)..].iter().collect();
    format!("{head}...{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::viewport::ResizeDirection as Rd;

    #[test]
    fn detects_all_eight_resize_directions_and_interior() {
        let r = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1200.0, 800.0));
        // Corners take priority over edges
        assert_eq!(detect_resize_direction(r, Pos2::new(2.0, 2.0)), Some(Rd::NorthWest));
        assert_eq!(detect_resize_direction(r, Pos2::new(12.0, 12.0)), Some(Rd::NorthWest));
        assert_eq!(detect_resize_direction(r, Pos2::new(1190.0, 10.0)), Some(Rd::NorthEast));
        assert_eq!(detect_resize_direction(r, Pos2::new(10.0, 790.0)), Some(Rd::SouthWest));
        assert_eq!(detect_resize_direction(r, Pos2::new(1195.0, 795.0)), Some(Rd::SouthEast));
        // Edges
        assert_eq!(detect_resize_direction(r, Pos2::new(600.0, 3.0)), Some(Rd::North));
        assert_eq!(detect_resize_direction(r, Pos2::new(600.0, 797.0)), Some(Rd::South));
        assert_eq!(detect_resize_direction(r, Pos2::new(3.0, 400.0)), Some(Rd::West));
        assert_eq!(detect_resize_direction(r, Pos2::new(1197.0, 400.0)), Some(Rd::East));
        // Interior & outside
        assert_eq!(detect_resize_direction(r, Pos2::new(600.0, 400.0)), None);
        assert_eq!(detect_resize_direction(r, Pos2::new(600.0, 8.0)), None);
        assert_eq!(detect_resize_direction(r, Pos2::new(-1.0, 400.0)), None);
    }
}
