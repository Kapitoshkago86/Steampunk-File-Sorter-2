use super::{DialogAction, DialogsState};
use crate::domain::entities::FileItem;
use crate::presentation::theme::{C, format_bytes};
use eframe::egui;

impl DialogsState {
    pub(super) fn draw_quality_inspection(
        &mut self,
        ctx: &egui::Context,
        files: &[FileItem],
    ) -> Option<DialogAction> {
        let mut open = self.show_quality_inspection;
        let mut close_clicked = false;
        let mut action = None;

        let max_size = (ctx.screen_rect().size() - egui::Vec2::splat(24.0)).max(egui::Vec2::new(400.0, 300.0));
        let win_size = egui::vec2(820.0_f32.min(max_size.x), 540.0_f32.min(max_size.y));

        egui::Window::new("ИНСПЕКЦИЯ КАЧЕСТВА — ПОХОЖИЕ ФОТО И БИТЫЕ ФАЙЛЫ")
            .open(&mut open)
            .order(egui::Order::Foreground)
            .frame(super::steampunk_dialog_frame())
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .fixed_size(win_size)
            .movable(false)
            .resizable(true)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new(
                        "Безопасный отчёт (только чтение): поиск визуально похожих фото (dHash) и повреждённых изображений/ZIP-архивов.",
                    )
                    .size(11.0)
                    .color(C::TXT_PARCH),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let can_run = !files.is_empty() && !self.inspection_busy;
                    if ui
                        .add_enabled(can_run, egui::Button::new("ЗАПУСТИТЬ ИНСПЕКЦИЮ"))
                        .clicked()
                    {
                        self.inspection_busy = true;
                        action = Some(DialogAction::RunQualityInspection);
                    }
                    if self.inspection_report.is_some()
                        && !self.inspection_busy
                        && ui.button("Очистить отчёт").clicked()
                    {
                        self.inspection_report = None;
                    }
                    if files.is_empty() {
                        ui.label(
                            egui::RichText::new("Сначала нажмите «① СНЯТЬ ОПИСЬ» слева.")
                                .color(C::LED_AMBER),
                        );
                    } else if self.inspection_busy {
                        ui.label(
                            egui::RichText::new("⏳ Идёт анализ изображений и архивов...")
                                .color(C::LED_TEAL),
                        );
                    }
                });
                ui.separator();

                if let Some(report) = &self.inspection_report {
                    ui.label(
                        egui::RichText::new(format!(
                            "Фото: {} | Видео: {} | Архивы: {} | Похожих фото: {} | Похожих видео: {} | Споры имён: {} | Битых: {}",
                            report.checked_images,
                            report.checked_videos,
                            report.checked_archives,
                            report.similar_groups.len(),
                            report.similar_videos.len(),
                            report.same_name_groups.len(),
                            report.broken_files.len()
                        ))
                        .monospace()
                        .size(11.0)
                        .color(C::TXT_GOLD),
                    );
                    if !report.similar_groups.is_empty()
                        || !report.same_name_groups.is_empty()
                        || !report.similar_videos.is_empty()
                    {
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if ui
                                .button("Сложить спорные в папку «Сомнительные файлы»")
                                .clicked()
                            {
                                action = Some(DialogAction::ExportDoubtfulFiles);
                            }
                            if !report.similar_groups.is_empty()
                                && ui
                                    .button("Удалить пережатые копии фото в Корзину (оставить оригиналы)")
                                    .clicked()
                            {
                                action = Some(DialogAction::RecycleSimilarPhotos);
                            }
                        });
                    }
                    ui.add_space(4.0);

                    egui::ScrollArea::vertical().max_height(315.0).show(ui, |ui| {
                        ui.label(
                            egui::RichText::new("Похожие изображения (перцептивный dHash):")
                                .strong()
                                .color(C::LED_TEAL),
                        );
                        if report.similar_groups.is_empty() {
                            ui.label("Похожих изображений не найдено.");
                        } else {
                            for (idx, g) in report.similar_groups.iter().enumerate() {
                                ui.group(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "Группа #{}: {} ({})",
                                            idx + 1,
                                            g.representative.name,
                                            format_bytes(g.representative.size)
                                        ))
                                        .strong()
                                        .color(C::TXT_GOLD),
                                    );
                                    for (m, dist) in &g.members {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "  • {} (различие dHash: {dist}/64) — {}",
                                                m.name,
                                                m.path.display()
                                            ))
                                            .size(10.5)
                                            .color(C::TXT_PARCH),
                                        );
                                    }
                                });
                            }
                        }

                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new("Одинаковые имена при разном размере/содержимом:")
                                .strong()
                                .color(C::LED_AMBER),
                        );
                        if report.same_name_groups.is_empty() {
                            ui.label("Конфликтов имён не найдено.");
                        } else {
                            for (idx, g) in report.same_name_groups.iter().enumerate().take(60) {
                                ui.group(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!("Имя #{}: {}", idx + 1, g.name))
                                            .strong()
                                            .color(C::TXT_GOLD),
                                    );
                                    for f in &g.files {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "  • {} — {}",
                                                format_bytes(f.size),
                                                f.path.display()
                                            ))
                                            .size(10.0)
                                            .color(C::TXT_PARCH),
                                        );
                                    }
                                });
                            }
                        }

                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new("Похожие видео (возможные перекодированные дубли):")
                                .strong()
                                .color(C::CU_BRIGHT),
                        );
                        if report.similar_videos.is_empty() {
                            ui.label("Похожих видео в разных форматах не найдено.");
                        } else {
                            for (idx, vg) in report.similar_videos.iter().enumerate().take(40) {
                                ui.group(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!("Видео #{}: {}", idx + 1, vg.label))
                                            .strong()
                                            .color(C::TXT_GOLD),
                                    );
                                    for vf in &vg.files {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "  • {} ({}) — {}",
                                                vf.name,
                                                format_bytes(vf.size),
                                                vf.path.display()
                                            ))
                                            .size(10.0)
                                            .color(C::TXT_PARCH),
                                        );
                                    }
                                });
                            }
                        }

                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new("Повреждённые файлы:")
                                .strong()
                                .color(C::LED_HOT),
                        );
                        if report.broken_files.is_empty() {
                            ui.label("Повреждённых фото и ZIP-архивов не обнаружено.");
                        } else {
                            for b in &report.broken_files {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "[!] {} — {}",
                                        b.path.display(),
                                        b.reason
                                    ))
                                    .size(10.5)
                                    .color(C::LED_HOT),
                                );
                            }
                        }
                    });
                }

                ui.separator();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("  ЗАКРЫТЬ  ")
                                    .strong()
                                    .color(C::TXT_GOLD),
                            )
                            .min_size(egui::vec2(105.0, 26.0)),
                        )
                        .clicked()
                    {
                        close_clicked = true;
                    }
                });
            });

        self.show_quality_inspection = open && !close_clicked;
        action
    }

}