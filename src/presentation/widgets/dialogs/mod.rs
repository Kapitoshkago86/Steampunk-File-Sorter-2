mod event_log;
mod expert_mode;
mod lan_transfer;
mod modals;
mod preview;
mod quality_inspection;
mod system_summary;
mod video_converter;

pub use event_log::export_logs;
pub use system_summary::SystemTab;
use crate::domain::entities::{AppSettings, CategoryId, FileItem, HardwareInfo, LogEntry, LogLevel};
use crate::infrastructure::inspector::InspectionReport;
use crate::infrastructure::settings::list_presets;
use crate::infrastructure::windows_shell::is_context_menu_installed;
use crate::presentation::theme::C;
use chrono::{Duration, Local};
use eframe::egui::{self, Color32, TextureHandle};
use std::path::{Path, PathBuf};

/// Date range presets for `EventLogDialog`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LogDateRange {
    #[default]
    All,
    Today,
    Yesterday,
    Last7Days,
    Last30Days,
}

impl LogDateRange {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "Все записи",
            Self::Today => "Сегодня",
            Self::Yesterday => "Вчера",
            Self::Last7Days => "Последние 7 дней",
            Self::Last30Days => "Последние 30 дней",
        }
    }

    #[must_use]
    pub fn matches(self, ts: chrono::DateTime<Local>) -> bool {
        let now = Local::now();
        match self {
            Self::All => true,
            Self::Today => ts.date_naive() == now.date_naive(),
            Self::Yesterday => ts.date_naive() == (now - Duration::days(1)).date_naive(),
            Self::Last7Days => ts >= now - Duration::days(7),
            Self::Last30Days => ts >= now - Duration::days(30),
        }
    }
}

/// Modal alert/confirmation box (`SteamMessageBox`).
#[derive(Debug, Clone)]
pub struct SteamModal {
    pub title: String,
    pub body: String,
    pub is_error: bool,
    pub confirm_action: Option<ModalConfirmKind>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModalConfirmKind {
    StartLargeSort,
    ConfirmDeleteDuplicates,
    ConfirmUndo,
    ConfirmClearLogs,
    ConfirmExitWhileBusy,
}

/// Cached rich preview data for the currently selected file in `PreviewDialog`.
#[derive(Default)]
struct CachedPreview {
    path: Option<PathBuf>,
    texture: Option<TextureHandle>,
    image_dims: Option<(u32, u32)>,
    exif_tags: Vec<(String, String)>,
    zip_entries: Option<(usize, Vec<(String, u64)>)>,
    audio_info: Option<crate::infrastructure::metadata::AudioSummary>,
    mime: Option<String>,
    text_snippet: Option<String>,
}

/// Tracks which steampunk modal/window is currently open.
#[derive(Default)]
pub struct DialogsState {
    pub show_system_summary: bool,
    pub system_tab: SystemTab,

    pub show_expert_mode: bool,
    pub expert_tab: usize,
    pub draft_settings: AppSettings,
    pub preset_name_input: String,
    pub available_presets: Vec<String>,
    pub selected_preset: Option<String>,

    pub show_event_log: bool,
    pub log_search: String,
    pub log_level_filter: Option<LogLevel>,
    pub log_date_range: LogDateRange,

    pub show_preview: bool,
    pub preview_filter_cat: Option<CategoryId>,
    pub preview_search: String,
    pub selected_preview_idx: Option<usize>,
    pub standalone_preview_item: Option<FileItem>,
    cached_preview: CachedPreview,

    pub show_backup_warning: bool,
    pub show_about: bool,
    pub show_quality_inspection: bool,
    pub show_lan_transfer: bool,
    pub lan_transfer: lan_transfer::LanTransferUiState,
    pub show_video_converter: bool,
    pub video_converter: video_converter::VideoConverterUiState,
    pub inspection_busy: bool,
    pub inspection_report: Option<InspectionReport>,
    pub context_menu_installed: bool,
    context_menu_rx: Option<std::sync::mpsc::Receiver<bool>>,
    pub hw_refreshing: bool,
    pub modal: Option<SteamModal>,
    pub svg_emblem_tex: Option<TextureHandle>,
    pub svg_ocular_tex: Option<TextureHandle>,
}

/// Actions emitted by dialogs back to the main app.
pub enum DialogAction {
    None,
    RefreshHardware,
    ApplyRecommendedSettings,
    SaveSettings(Box<AppSettings>),
    ConfirmStartSort,
    ConfirmDeleteDuplicates,
    ConfirmUndo,
    RunQualityInspection,
    ExportDoubtfulFiles,
    RecycleSimilarPhotos,
    ScanFolderForPreview(PathBuf),
    ClearLogs,
    ExportLogsCsv,
    ExportLogsHtml,
    SaveReportTxt,
    ConfirmForceExit,
}

/// Context passed into `DialogsState::show_all` to avoid excessive function arguments.
pub struct DialogContext<'a> {
    pub hw: &'a HardwareInfo,
    pub settings: &'a mut AppSettings,
    pub logs: &'a [LogEntry],
    pub scanned_files: &'a [FileItem],
    pub source_dir: &'a str,
    pub dest_dir: &'a Path,
    pub presets_dir: &'a Path,
}

impl DialogsState {
    pub fn open_expert_mode(&mut self, settings: &AppSettings, presets_dir: &Path) {
        self.draft_settings = settings.clone();
        self.available_presets = list_presets(presets_dir);
        self.show_expert_mode = true;
        // Check Windows registry asynchronously so opening Expert Mode never stalls the UI thread.
        let (tx, rx) = std::sync::mpsc::channel();
        self.context_menu_rx = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(is_context_menu_installed());
        });
    }

    pub fn show_all(&mut self, ctx: &egui::Context, dctx: &mut DialogContext<'_>) -> DialogAction {
        if let Some(rx) = &self.context_menu_rx
            && let Ok(installed) = rx.try_recv()
        {
            self.context_menu_installed = installed;
            self.context_menu_rx = None;
        }
        let mut action = DialogAction::None;

        let any_modal_open = self.show_system_summary
            || self.show_expert_mode
            || self.show_event_log
            || self.show_preview
            || self.show_quality_inspection
            || self.show_lan_transfer
            || self.show_video_converter
            || self.show_backup_warning
            || self.show_about
            || self.modal.is_some();
        if any_modal_open {
            draw_modal_scrim(ctx);
        }

        if self.show_system_summary
            && let Some(a) = self.draw_system_summary(ctx, dctx.hw, dctx.settings)
        {
            action = a;
        }
        if self.show_expert_mode
            && let Some(a) = self.draw_expert_mode(ctx, dctx.hw, dctx.presets_dir)
        {
            action = a;
        }
        if self.show_event_log
            && let Some(a) = self.draw_event_log(ctx, dctx.logs)
        {
            action = a;
        }
        if self.show_preview
            && let Some(a) =
                self.draw_preview_dialog(ctx, dctx.scanned_files, dctx.dest_dir, dctx.settings)
        {
            action = a;
        }
        if self.show_quality_inspection
            && let Some(a) = self.draw_quality_inspection(ctx, dctx.scanned_files)
        {
            action = a;
        }
        if self.show_backup_warning
            && let Some(a) = self.draw_backup_warning(ctx, dctx.settings, dctx.scanned_files)
        {
            action = a;
        }
        if self.show_about {
            self.draw_about_dialog(ctx);
        }
        if self.show_lan_transfer {
            let default_dir = dctx.dest_dir.to_string_lossy();
            self.show_lan_transfer_dialog(ctx, &default_dir);
        }
        if self.show_video_converter {
            self.show_video_converter_dialog(ctx, dctx.source_dir);
        }
        if let Some(a) = self.draw_steam_modal(ctx) {
            action = a;
        }

        action
    }

}

pub(super) fn draw_modal_scrim(ctx: &egui::Context) {
    let screen = ctx.screen_rect();
    egui::Area::new(egui::Id::new("steampunk_modal_scrim"))
        .fixed_pos(screen.min)
        .order(egui::Order::Foreground)
        .interactable(false)
        .show(ctx, |ui| {
            ui.painter().rect_filled(
                screen,
                0.0,
                Color32::from_black_alpha(135),
            );
        });
}

pub(super) fn steampunk_dialog_frame() -> egui::Frame {
    egui::Frame {
        fill: C::BG_ABYSS,
        stroke: egui::Stroke::new(2.0_f32, C::BR_BASE),
        corner_radius: egui::CornerRadius::same(8),
        inner_margin: egui::Margin::same(16),
        outer_margin: egui::Margin::ZERO,
        shadow: egui::Shadow {
            offset: [0, 8],
            blur: 24,
            spread: 4,
            color: Color32::from_black_alpha(210),
        },
    }
}

pub(super) fn kv(ui: &mut egui::Ui, k: &str, v: &str) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(k).strong().color(C::TXT_CREAM));
        ui.label(
            egui::RichText::new(v)
                .monospace()
                .color(Color32::from_rgb(0xf5, 0xe0, 0x60)),
        );
    });
}
