use super::{CachedPreview, DialogAction, DialogsState, kv};
use crate::application::pipeline::compute_target_path;
use crate::domain::categorizer::Categorizer;
use crate::domain::entities::{AppSettings, CategoryId, FileItem};
use crate::infrastructure::detector::{detect_mime, list_zip_entries};
use crate::infrastructure::metadata::{read_audio_summary, read_exif_summary, read_media_date};
use crate::presentation::theme::{C, dark_text_edit, format_bytes};
use chrono::{DateTime, Local};
use eframe::egui::{self, Vec2};
use std::path::Path;

fn build_standalone_item(path: &Path, settings: &AppSettings) -> FileItem {
    let meta = std::fs::metadata(path).ok();
    let size = meta.as_ref().map_or(0, std::fs::Metadata::len);
    let modified_time: DateTime<Local> = meta
        .as_ref()
        .and_then(|m| m.modified().ok())
        .map_or_else(Local::now, DateTime::<Local>::from);
    let created_time: DateTime<Local> = meta
        .as_ref()
        .and_then(|m| m.created().ok())
        .map_or(modified_time, DateTime::<Local>::from);

    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("unknown")
        .to_owned();
    let extension = Categorizer::extract_extension(&name);
    let categorizer = Categorizer::with_globs(
        &settings.custom_extension_rules,
        &settings.custom_glob_rules,
    );
    let (category, subcategory) =
        categorizer.categorize_with_hint(path, true, false, detect_mime);
    let date_taken = read_media_date(path, settings.preserve_exif, modified_time, created_time);

    FileItem {
        path: path.to_path_buf(),
        name,
        size,
        extension,
        modified_time,
        created_time,
        relative_parent: None,
        is_hidden: false,
        is_system: false,
        category,
        subcategory,
        date_taken,
        error: None,
    }
}

fn inner_panel_frame() -> egui::Frame {
    egui::Frame {
        fill: C::BG_DEEP,
        stroke: egui::Stroke::new(1.0_f32, C::BR_MID),
        corner_radius: egui::CornerRadius::same(6),
        inner_margin: egui::Margin::same(10),
        outer_margin: egui::Margin::ZERO,
        shadow: egui::Shadow::NONE,
    }
}

impl DialogsState {
    fn ensure_preview_loaded(&mut self, ctx: &egui::Context, item: &FileItem) {
        if self.cached_preview.path.as_ref() == Some(&item.path) {
            return;
        }
        let mut next = CachedPreview {
            path: Some(item.path.clone()),
            mime: detect_mime(&item.path),
            ..CachedPreview::default()
        };

        // SVG vector preview via resvg
        if item.extension == "svg"
            && let Ok(bytes) = std::fs::read(&item.path)
            && let Some((w, h, rgba)) =
                crate::presentation::svg_assets::rasterize_svg_rgba(&bytes, 360, 240)
        {
            next.image_dims = Some((w, h));
            let color_img = egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], &rgba);
            next.texture =
                Some(ctx.load_texture("preview_thumb", color_img, egui::TextureOptions::LINEAR));
        }

        // Image thumbnail + EXIF
        if matches!(
            item.extension.as_str(),
            "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "ico"
        ) {
            if let Ok(img) = image::open(&item.path) {
                next.image_dims = Some((img.width(), img.height()));
                let thumb = img.thumbnail(360, 240);
                let rgba = thumb.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let color_img = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                next.texture =
                    Some(ctx.load_texture("preview_thumb", color_img, egui::TextureOptions::LINEAR));
            }
            next.exif_tags = read_exif_summary(&item.path);
        }

        // ZIP archive listing
        if matches!(
            item.extension.as_str(),
            "zip" | "docx" | "xlsx" | "pptx" | "epub" | "apk" | "jar"
        ) {
            next.zip_entries = list_zip_entries(&item.path, 200);
        }

        // Audio tags & properties
        if item.category == CategoryId::Audio {
            next.audio_info = read_audio_summary(&item.path);
        }

        // Text/code snippet
        if item.size <= 128 * 1024
            && next.texture.is_none()
            && next.zip_entries.is_none()
            && let Ok(text) = std::fs::read_to_string(&item.path)
        {
            next.text_snippet = Some(text.chars().take(4000).collect());
        }

        self.cached_preview = next;
    }

    fn draw_item_details(
        &self,
        ui: &mut egui::Ui,
        item: &FileItem,
        dest_dir: &Path,
        settings: &AppSettings,
    ) {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(&item.name)
                    .strong()
                    .size(14.0)
                    .color(C::TXT_GOLD),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Показать в Проводнике").clicked() {
                    #[cfg(windows)]
                    {
                        let _ = std::process::Command::new("explorer.exe")
                            .args(["/select,", &item.path.to_string_lossy()])
                            .spawn();
                    }
                }
            });
        });
        ui.label(
            egui::RichText::new(item.path.to_string_lossy().as_ref())
                .monospace()
                .size(10.5)
                .color(C::TXT_DIM),
        );
        ui.add_space(6.0);
        ui.separator();

        kv(ui, "Категория:", item.category.as_str());
        kv(ui, "Подкатегория:", &item.subcategory);
        kv(ui, "Размер:", &format_bytes(item.size));
        if let Some(mime) = &self.cached_preview.mime {
            kv(ui, "Сигнатура MIME:", mime);
        }
        if let Some(dt) = item.date_taken {
            kv(
                ui,
                "Дата съёмки:",
                &dt.format("%Y-%m-%d %H:%M:%S").to_string(),
            );
        }
        if !dest_dir.as_os_str().is_empty() {
            let planned = compute_target_path(item, dest_dir, settings);
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new("Планируемый путь укладки:")
                    .strong()
                    .color(C::LED_TEAL),
            );
            ui.label(
                egui::RichText::new(planned.to_string_lossy().as_ref())
                    .monospace()
                    .size(10.5)
                    .color(C::LED_LIME),
            );
        }

        ui.add_space(6.0);
        ui.separator();

        if let Some(tex) = &self.cached_preview.texture {
            if let Some((w, h)) = self.cached_preview.image_dims {
                kv(ui, "Разрешение:", &format!("{w}×{h} px"));
            }
            ui.add_space(4.0);
            let sz = tex.size_vec2();
            let scale = (340.0 / sz.x.max(1.0)).min(220.0 / sz.y.max(1.0)).min(1.0);
            egui::Frame {
                fill: C::BG_ABYSS,
                stroke: egui::Stroke::new(1.0_f32, C::BR_BASE),
                corner_radius: egui::CornerRadius::same(4),
                inner_margin: egui::Margin::same(4),
                ..Default::default()
            }
            .show(ui, |ui| {
                ui.image((tex.id(), Vec2::new(sz.x * scale, sz.y * scale)));
            });
            ui.add_space(6.0);
        }

        if !self.cached_preview.exif_tags.is_empty() {
            ui.label(
                egui::RichText::new("EXIF-метаданные:")
                    .strong()
                    .color(C::TXT_GOLD),
            );
            for (k, v) in &self.cached_preview.exif_tags {
                kv(ui, &format!("{k}:"), v);
            }
        }

        if let Some(audio) = &self.cached_preview.audio_info {
            ui.label(
                egui::RichText::new("Аудио-параметры:")
                    .strong()
                    .color(C::TXT_GOLD),
            );
            kv(
                ui,
                "Длительность:",
                &format!("{}:{:02}", audio.duration_secs / 60, audio.duration_secs % 60),
            );
            if let Some(br) = audio.bitrate_kbps {
                kv(ui, "Битрейт:", &format!("{br} кбит/с"));
            }
            if let Some(sr) = audio.sample_rate_hz {
                kv(ui, "Частота:", &format!("{sr} Гц"));
            }
            if let Some(t) = &audio.title {
                kv(ui, "Название:", t);
            }
            if let Some(a) = &audio.artist {
                kv(ui, "Исполнитель:", a);
            }
            if let Some(al) = &audio.album {
                kv(ui, "Альбом:", al);
            }
        }

        if let Some((total, entries)) = &self.cached_preview.zip_entries {
            ui.label(
                egui::RichText::new(format!("Содержимое архива ({total} элементов):"))
                    .strong()
                    .color(C::TXT_GOLD),
            );
            for (name, sz) in entries.iter().take(60) {
                ui.label(
                    egui::RichText::new(format!("• {name} ({})", format_bytes(*sz)))
                        .monospace()
                        .size(10.5)
                        .color(C::TXT_PARCH),
                );
            }
        }

        if let Some(snippet) = &self.cached_preview.text_snippet {
            ui.label(
                egui::RichText::new("Текстовое содержимое:")
                    .strong()
                    .color(C::TXT_GOLD),
            );
            ui.label(
                egui::RichText::new(snippet)
                    .monospace()
                    .size(11.0)
                    .color(C::TXT_PARCH),
            );
        }
    }

    pub(super) fn draw_preview_dialog(
        &mut self,
        ctx: &egui::Context,
        files: &[FileItem],
        dest_dir: &Path,
        settings: &AppSettings,
    ) -> Option<DialogAction> {
        let mut open = self.show_preview;
        let mut close_clicked = false;
        let mut action = None;
        let max_size = (ctx.screen_rect().size() - egui::Vec2::splat(24.0)).max(egui::Vec2::new(400.0, 300.0));
        let win_size = egui::Vec2::new(920.0_f32.min(max_size.x), 580.0_f32.min(max_size.y));
        egui::Window::new("ПРОСМОТР ФАЙЛОВ И ПЛАНА УКЛАДКИ")
            .open(&mut open)
            .order(egui::Order::Foreground)
            .frame(super::steampunk_dialog_frame())
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(win_size)
            .collapsible(false)
            .show(ctx, |ui| {
                // Top toolbar: folder/file picker + search + category chips
                ui.horizontal(|ui| {
                    if ui
                        .button(
                            egui::RichText::new("ВЫБРАТЬ ПАПКУ...")
                                .strong()
                                .color(C::LED_GREEN),
                        )
                        .clicked()
                        && let Some(folder) = rfd::FileDialog::new()
                            .set_title("Выберите папку для осмотра")
                            .pick_folder()
                    {
                        action = Some(DialogAction::ScanFolderForPreview(folder));
                    }
                    if ui
                        .button(
                            egui::RichText::new("ВЫБРАТЬ ФАЙЛ С ДИСКА...")
                                .strong()
                                .color(C::TXT_GOLD),
                        )
                        .clicked()
                        && let Some(picked) = rfd::FileDialog::new()
                            .set_title("Выберите файл для предпросмотра")
                            .pick_file()
                    {
                        self.standalone_preview_item = Some(build_standalone_item(&picked, settings));
                        self.selected_preview_idx = None;
                    }

                    if !files.is_empty() {
                        ui.separator();
                        ui.label(egui::RichText::new("Поиск:").color(C::TXT_CREAM));
                        dark_text_edit(ui, &mut self.preview_search, "Имя файла...", C::TXT_PARCH, 220.0);
                    }
                });

                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut self.preview_filter_cat, None, "Все категории");
                    for cat in CategoryId::ALL {
                        ui.selectable_value(&mut self.preview_filter_cat, Some(cat), cat.as_str());
                    }
                });
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(6.0);

                // Resolve active item (either standalone file or selected from scan)
                if let Some(standalone) = self.standalone_preview_item.clone() {
                    self.ensure_preview_loaded(ctx, &standalone);
                } else if let Some(idx) = self.selected_preview_idx
                    && let Some(item) = files.get(idx)
                {
                    self.ensure_preview_loaded(ctx, item);
                }

                if files.is_empty() && self.standalone_preview_item.is_none() {
                    inner_panel_frame().show(ui, |ui| {
                        ui.set_min_height(360.0);
                        ui.set_width(ui.available_width());
                        ui.vertical_centered(|ui| {
                            ui.add_space(50.0);
                            if self.svg_ocular_tex.is_none() {
                                self.svg_ocular_tex = crate::presentation::svg_assets::load_svg_texture(
                                    ctx,
                                    "ocular_lens_svg",
                                    crate::presentation::svg_assets::OCULAR_LENS_SVG,
                                    56,
                                );
                            }
                            if let Some(tex) = &self.svg_ocular_tex {
                                ui.image((tex.id(), Vec2::splat(56.0)));
                                ui.add_space(8.0);
                            }
                            ui.label(
                                egui::RichText::new("ПРОСМОТР ГОТОВ")
                                    .strong()
                                    .size(16.0)
                                    .color(C::TXT_GOLD),
                            );
                            ui.add_space(10.0);
                            ui.label(
                                egui::RichText::new(
                                    "Нажмите «ВЫБРАТЬ ФАЙЛ С ДИСКА...», чтобы сразу осмотреть любой файл,\n\
                                     либо выполните «1. АНАЛИЗ ФАЙЛОВ» в главном окне, чтобы увидеть все файлы и план их укладки.",
                                )
                                .size(12.5)
                                .color(C::TXT_PARCH),
                            );
                            ui.add_space(18.0);
                            ui.horizontal(|ui| {
                                if ui
                                    .button(
                                        egui::RichText::new("ВЫБРАТЬ ПАПКУ ДЛЯ ПРОСМОТРА")
                                            .strong()
                                            .size(13.0)
                                            .color(C::LED_GREEN),
                                    )
                                    .clicked()
                                    && let Some(folder) = rfd::FileDialog::new()
                                        .set_title("Выберите папку для осмотра")
                                        .pick_folder()
                                {
                                    action = Some(DialogAction::ScanFolderForPreview(folder));
                                }
                                ui.add_space(8.0);
                                if ui
                                    .button(
                                        egui::RichText::new("ВЫБРАТЬ ФАЙЛ ДЛЯ ПРЕДПРОСМОТРА")
                                            .strong()
                                            .size(13.0)
                                            .color(C::TXT_GOLD),
                                    )
                                    .clicked()
                                    && let Some(picked) = rfd::FileDialog::new()
                                        .set_title("Выберите файл для предпросмотра")
                                        .pick_file()
                                {
                                    self.standalone_preview_item =
                                        Some(build_standalone_item(&picked, settings));
                                    self.selected_preview_idx = None;
                                }
                            });
                        });
                    });
                } else if files.is_empty() {
                    // Only standalone file is open
                    inner_panel_frame().show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .max_height(410.0)
                            .show(ui, |ui| {
                                if let Some(item) = &self.standalone_preview_item {
                                    self.draw_item_details(ui, item, dest_dir, settings);
                                }
                            });
                    });
                } else {
                    let query = self.preview_search.trim().to_ascii_lowercase();
                    ui.columns(2, |cols| {
                        inner_panel_frame().show(&mut cols[0], |ui| {
                            egui::ScrollArea::vertical()
                                .max_height(400.0)
                                .show(ui, |ui| {
                                    let mut shown = 0usize;
                                    for (idx, item) in files.iter().enumerate().take(2000) {
                                        if let Some(cat) = self.preview_filter_cat
                                            && item.category != cat
                                        {
                                            continue;
                                        }
                                        if !query.is_empty()
                                            && !item.name.to_ascii_lowercase().contains(&query)
                                        {
                                            continue;
                                        }
                                        shown += 1;
                                        let selected = self.standalone_preview_item.is_none()
                                            && self.selected_preview_idx == Some(idx);
                                        let label =
                                            format!("{} ({})", item.name, format_bytes(item.size));
                                        if ui.selectable_label(selected, label).clicked() {
                                            crate::infrastructure::audio::play_effect(
                                                crate::infrastructure::audio::SoundEffect::GearTick,
                                                settings.sound_notifications,
                                                settings.sound_volume,
                                            );
                                            self.standalone_preview_item = None;
                                            self.selected_preview_idx = Some(idx);
                                        }
                                    }
                                    if shown == 0 {
                                        ui.label(
                                            egui::RichText::new("Нет файлов по текущему фильтру.")
                                                .color(C::TXT_DIM),
                                        );
                                    }
                                });
                        });

                        inner_panel_frame().show(&mut cols[1], |ui| {
                            egui::ScrollArea::vertical()
                                .max_height(400.0)
                                .show(ui, |ui| {
                                    if let Some(item) = &self.standalone_preview_item {
                                        self.draw_item_details(ui, item, dest_dir, settings);
                                    } else if let Some(idx) = self.selected_preview_idx
                                        && let Some(item) = files.get(idx)
                                    {
                                        self.draw_item_details(ui, item, dest_dir, settings);
                                    } else {
                                        ui.add_space(40.0);
                                        ui.label(
                                            egui::RichText::new(
                                                "Выберите файл слева или нажмите «ВЫБРАТЬ ФАЙЛ С ДИСКА...».",
                                            )
                                            .size(12.5)
                                            .color(C::TXT_DIM),
                                        );
                                    }
                                });
                        });
                    });
                }

                ui.add_space(8.0);
                ui.separator();
                ui.horizontal(|ui| {
                    if !files.is_empty() {
                        let cur = self.selected_preview_idx.unwrap_or(0);
                        if ui.add_enabled(cur > 0, egui::Button::new("◀ Предыдущий")).clicked() {
                            self.standalone_preview_item = None;
                            self.selected_preview_idx = Some(cur.saturating_sub(1));
                        }
                        if ui
                            .add_enabled(cur + 1 < files.len(), egui::Button::new("Следующий ▶"))
                            .clicked()
                        {
                            self.standalone_preview_item = None;
                            self.selected_preview_idx = Some((cur + 1).min(files.len() - 1));
                        }
                        ui.label(
                            egui::RichText::new(format!(
                                "Позиция: {} из {}",
                                cur.saturating_add(1).min(files.len()),
                                files.len()
                            ))
                            .size(11.0)
                            .color(C::TXT_DIM),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(egui::RichText::new("  ЗАКРЫТЬ  ").strong().color(C::TXT_GOLD))
                            .clicked()
                        {
                            close_clicked = true;
                        }
                    });
                });
            });
        self.show_preview = open && !close_clicked;
        action
    }
}
