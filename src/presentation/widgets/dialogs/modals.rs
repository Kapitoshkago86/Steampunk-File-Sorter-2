use super::{DialogAction, DialogsState, ModalConfirmKind};
use crate::domain::entities::{AppSettings, FileItem};
use crate::presentation::theme::{C, format_bytes};
use eframe::egui::{self, Vec2};

impl DialogsState {
    pub(super) fn draw_backup_warning(
        &mut self,
        ctx: &egui::Context,
        settings: &mut AppSettings,
        files: &[FileItem],
    ) -> Option<DialogAction> {
        let mut open = self.show_backup_warning;
        let mut close_clicked = false;
        let mut action = None;

        egui::Window::new("⚠ ВАЖНОЕ ПРЕДУПРЕЖДЕНИЕ")
            .open(&mut open)
            .order(egui::Order::Foreground)
            .frame(super::steampunk_dialog_frame())
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_size([480.0, 260.0])
            .collapsible(false)
            .show(ctx, |ui| {
                let total_bytes: u64 = files.iter().map(|f| f.size).sum();
                ui.label(
                    egui::RichText::new(
                        "Вы собираетесь запустить перемещение файлов и удаление дубликатов.",
                    )
                    .strong()
                    .color(C::LED_AMBER),
                );
                ui.add_space(6.0);
                if !files.is_empty() {
                    ui.label(format!(
                        "• Описано файлов: {} ({})",
                        files.len(),
                        format_bytes(total_bytes)
                    ));
                }
                ui.label(format!(
                    "• Удаление дубликатов: {}",
                    if settings.remove_duplicates {
                        "ВКЛ (в Корзину)"
                    } else {
                        "ОТКЛ"
                    }
                ));
                ui.label(
                    "• При необходимости сессию можно отменить кнопкой «РЕВЕРС · ОТКАТ» (Ctrl+Z).",
                );
                ui.add_space(6.0);

                ui.checkbox(
                    &mut settings.skip_backup_warning,
                    "Больше не показывать это предупреждение",
                );
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("ОТМЕНА").clicked() {
                        close_clicked = true;
                    }
                    if ui.button("ПРОДОЛЖИТЬ").clicked() {
                        close_clicked = true;
                        action = Some(DialogAction::ConfirmStartSort);
                    }
                });
            });

        self.show_backup_warning = open && !close_clicked;
        action
    }


    pub(super) fn draw_about_dialog(&mut self, ctx: &egui::Context) {
        let mut open = self.show_about;
        let mut close_clicked = false;
                egui::Window::new("⚙ О МАШИНЕ — STEAMPUNK FILE SORTER 2")
            .open(&mut open)
            .order(egui::Order::Foreground)
            .frame(super::steampunk_dialog_frame())
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_size([480.0, 340.0])
            .collapsible(false)
            .show(ctx, |ui| {
                if self.svg_emblem_tex.is_none() {
                    self.svg_emblem_tex = crate::presentation::svg_assets::load_svg_texture(
                        ctx,
                        "steampunk_gear_emblem",
                        crate::presentation::svg_assets::STEAMPUNK_GEAR_EMBLEM_SVG,
                        42,
                    );
                }
                ui.horizontal(|ui| {
                    if let Some(tex) = &self.svg_emblem_tex {
                        ui.image((tex.id(), Vec2::splat(42.0)));
                    }
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new("МЕХАНИЧЕСКИЙ СОРТИРОВЩИК ФАЙЛОВ · STEAMPUNK FILE SORTER 2")
                                .strong()
                                .size(14.0)
                                .color(C::TXT_GOLD),
                        );
                        ui.label("Версия: 2.1.0 (чистый Rust Edition 2024 + egui/eframe + rodio + resvg)");
                        ui.label("Автор: Яковлев Антон | Лицензия: MIT");
                    });
                });
                ui.separator();
                ui.label(egui::RichText::new("Горячие клавиши:").strong().color(C::TXT_GOLD));
                ui.label("• Ctrl+O — выбрать склад отправления");
                ui.label("• Ctrl+S — дать пар (запуск сортировки)");
                ui.label("• Esc — стоп-кран (отмена)");
                ui.label("• Ctrl+Z — реверс · откат последнего рейса");
                ui.label("• Ctrl+E — мастерская механика (настройки и пресеты)");
                ui.label("• Ctrl+L — бортовой самописец (журнал)");
                ui.label("• F5 — обновить телеметрию железа");
                ui.label("• F1 — справка о машине");
                ui.separator();
                if ui.button("ЗАКРЫТЬ").clicked() {
                    close_clicked = true;
                }
            });
        self.show_about = open && !close_clicked;
    }

    pub(super) fn draw_steam_modal(&mut self, ctx: &egui::Context) -> Option<DialogAction> {
        let modal = self.modal.clone()?;
        let mut close = false;
        let mut action = None;

        egui::Window::new(format!("⚙ {}", modal.title))
            .frame(super::steampunk_dialog_frame())
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_size([440.0, 180.0])
            .show(ctx, |ui| {
                let col = if modal.is_error { C::LED_HOT } else { C::TXT_PARCH };
                ui.label(egui::RichText::new(&modal.body).size(12.0).color(col));
                ui.add_space(10.0);
                ui.separator();
                ui.horizontal(|ui| {
                    if let Some(kind) = modal.confirm_action {
                        if ui.button("ОТМЕНА").clicked() {
                            close = true;
                        }
                        let confirm_lbl = if kind == ModalConfirmKind::ConfirmDeleteDuplicates {
                            "✓ Да, удалить копии"
                        } else {
                            "✓ ПОДТВЕРДИТЬ"
                        };
                        if ui.button(confirm_lbl).clicked() {
                            close = true;
                            action = Some(match kind {
                                ModalConfirmKind::StartLargeSort => DialogAction::ConfirmStartSort,
                                ModalConfirmKind::ConfirmDeleteDuplicates => {
                                    DialogAction::ConfirmDeleteDuplicates
                                }
                                ModalConfirmKind::ConfirmUndo => DialogAction::ConfirmUndo,
                                ModalConfirmKind::ConfirmClearLogs => DialogAction::ClearLogs,
                                ModalConfirmKind::ConfirmExitWhileBusy => {
                                    DialogAction::ConfirmForceExit
                                }
                            });
                        }
                    } else {
                        if modal.title.contains("Работа завершена")
                            && ui.button("СКАЧАТЬ ОТЧЁТ (.TXT)").clicked()
                        {
                            action = Some(DialogAction::SaveReportTxt);
                        }
                        if ui.button("ОКЕЙ · ПРИНЯТО").clicked() {
                            close = true;
                        }
                    }
                });
            });

        if close {
            self.modal = None;
        }
        action
    }
}