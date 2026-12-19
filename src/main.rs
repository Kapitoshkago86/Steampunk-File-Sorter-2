#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use anyhow::{Context, Result};
use eframe::egui;
use mimalloc::MiMalloc;
use std::path::PathBuf;
use steampunk_file_sorter_2::infrastructure::settings::load_window_state;
use steampunk_file_sorter_2::presentation::app::SteampunkSorterApp;

#[global_allocator]
static GLOBAL: MiMalloc = MiMalloc;

const ICON_ICO_BYTES: &[u8] = include_bytes!("../assets/icon.ico");

fn load_window_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(ICON_ICO_BYTES).ok()?;
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    Some(egui::IconData {
        rgba: rgba.into_raw(),
        width,
        height,
    })
}

fn resolve_runtime_root() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .init();

    let runtime_root = resolve_runtime_root();
    let initial_source = std::env::args().nth(1).filter(|s| !s.trim().is_empty());
    let win_state = load_window_state(&runtime_root.join("config").join("window_state.json"));

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Steampunk File Sorter 2 · «Механический Сортировщик Файлов 2»")
        .with_decorations(false)
        .with_resizable(true)
        .with_maximized(true)
        .with_inner_size([win_state.width, win_state.height])
        .with_min_inner_size([1040.0, 680.0]);

    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Steampunk File Sorter 2",
        options,
        Box::new(move |cc| {
            egui_extras::install_image_loaders(&cc.egui_ctx);
            Ok(Box::new(SteampunkSorterApp::new(cc, runtime_root, initial_source)))
        }),
    )
    .map_err(|err| anyhow::anyhow!("failed to launch GUI: {err}"))
    .context("eframe initialization failed")?;

    Ok(())
}
