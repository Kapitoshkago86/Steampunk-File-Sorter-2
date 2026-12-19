use super::{DialogAction, DialogsState, LogDateRange, ModalConfirmKind, SteamModal};
use crate::domain::entities::{LogEntry, LogLevel};
use crate::presentation::theme::C;
use eframe::egui;
use std::path::PathBuf;

impl DialogsState {
    pub(super) fn draw_event_log(&mut self, ctx: &egui::Context, logs: &[LogEntry]) -> Option<DialogAction> {
        let mut open = self.show_event_log;
        let mut close_clicked = false;
        let mut action = None;

        let max_size = (ctx.screen_rect().size() - egui::Vec2::splat(24.0)).max(egui::Vec2::new(400.0, 300.0));
        let win_size = egui::Vec2::new(820.0_f32.min(max_size.x), 520.0_f32.min(max_size.y));
        egui::Window::new("БОРТОВОЙ САМОПИСЕЦ — ЖУРНАЛ СОБЫТИЙ")
            .open(&mut open)
            .order(egui::Order::Foreground)
            .frame(super::steampunk_dialog_frame())
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .fixed_size(win_size)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Период:");
                    egui::ComboBox::from_id_salt("log_date_range")
                        .selected_text(self.log_date_range.label())
                        .show_ui(ui, |ui| {
                            for dr in [
                                LogDateRange::All,
                                LogDateRange::Today,
                                LogDateRange::Yesterday,
                                LogDateRange::Last7Days,
                                LogDateRange::Last30Days,
                            ] {
                                ui.selectable_value(&mut self.log_date_range, dr, dr.label());
                            }
                        });
                    ui.label("Поиск:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.log_search).desired_width(170.0),
                    );
                    ui.selectable_value(&mut self.log_level_filter, None, "Все");
                    ui.selectable_value(&mut self.log_level_filter, Some(LogLevel::Error), "Ошибки");
                    ui.selectable_value(
                        &mut self.log_level_filter,
                        Some(LogLevel::Warning),
                        "Тревоги",
                    );
                    ui.selectable_value(&mut self.log_level_filter, Some(LogLevel::Info), "Инфо");
                    ui.selectable_value(
                        &mut self.log_level_filter,
                        Some(LogLevel::Success),
                        "Завершено",
                    );
                });

                let needle = self.log_search.trim().to_ascii_lowercase();
                let visible: Vec<&LogEntry> = logs
                    .iter()
                    .filter(|e| {
                        if !self.log_date_range.matches(e.timestamp) {
                            return false;
                        }
                        if let Some(lvl) = self.log_level_filter
                            && e.level != lvl
                        {
                            return false;
                        }
                        needle.is_empty() || e.message.to_ascii_lowercase().contains(&needle)
                    })
                    .collect();

                ui.label(
                    egui::RichText::new(format!("Записей: {} / {}", visible.len(), logs.len()))
                        .monospace()
                        .size(10.5)
                        .color(C::TXT_DIM),
                );
                ui.separator();

                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    egui::Grid::new("event_log_table")
                        .num_columns(3)
                        .striped(true)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            ui.strong("Время");
                            ui.strong("Уровень");
                            ui.strong("Сообщение");
                            ui.end_row();

                            for entry in &visible {
                                let col = match entry.level {
                                    LogLevel::Error => C::LED_HOT,
                                    LogLevel::Warning => C::LED_AMBER,
                                    LogLevel::Info => C::TXT_PARCH,
                                    LogLevel::Success => C::LED_GREEN,
                                };
                                ui.label(
                                    egui::RichText::new(
                                        entry.timestamp.format("%Y-%m-%d %H:%M:%S").to_string(),
                                    )
                                    .monospace()
                                    .size(10.5),
                                );
                                ui.label(egui::RichText::new(entry.level.russian_label()).color(col));
                                ui.label(egui::RichText::new(&entry.message).color(col));
                                ui.end_row();
                            }
                        });
                });

                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Копировать видимые").clicked() {
                        let text: String = visible
                            .iter()
                            .map(|e| {
                                format!(
                                    "[{}] [{}] {}",
                                    e.timestamp.format("%Y-%m-%d %H:%M:%S"),
                                    e.level.russian_label(),
                                    e.message
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("\n");
                        ctx.copy_text(text);
                    }
                    if ui.button("Экспорт в CSV").clicked() {
                        action = Some(DialogAction::ExportLogsCsv);
                    }
                    if ui.button("Экспорт в HTML").clicked() {
                        action = Some(DialogAction::ExportLogsHtml);
                    }
                    if ui.button("Очистить журнал").clicked() {
                        self.modal = Some(SteamModal {
                            title: "Очистка бортового самописца".to_owned(),
                            body: "Удалить все записи из текущего журнала событий?".to_owned(),
                            is_error: false,
                            confirm_action: Some(ModalConfirmKind::ConfirmClearLogs),
                        });
                    }
                    if ui.button("Копировать логи").clicked() {
                        let text: String = visible
                            .iter()
                            .map(|l| {
                                format!(
                                    "[{}] [{}] {}",
                                    l.timestamp.format("%H:%M:%S"),
                                    l.level.russian_label(),
                                    l.message
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("\n");
                        ctx.copy_text(text);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Закрыть").clicked() {
                            close_clicked = true;
                        }
                    });
                });
            });

        self.show_event_log = open && !close_clicked;
        action
    }

}

pub fn export_logs(logs: &[LogEntry], html: bool) -> Option<PathBuf> {
    let ext = if html { "html" } else { "csv" };
    let path = rfd::FileDialog::new()
        .add_filter(ext.to_uppercase(), &[ext])
        .set_file_name(format!("steampunk_log.{ext}"))
        .save_file()?;

    let content = if html {
        let mut s = String::from(
            "<!DOCTYPE html><html><meta charset='utf-8'><body style='background:#150c04;color:#e8c878;font-family:monospace'><h2>Бортовой самописец Steampunk File Sorter 2</h2><table border='1' cellpadding='6'><tr><th>Время</th><th>Уровень</th><th>Сообщение</th></tr>",
        );
        for l in logs {
            s.push_str(&format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td></tr>",
                l.timestamp.format("%Y-%m-%d %H:%M:%S"),
                l.level.russian_label(),
                l.message.replace('<', "&lt;").replace('>', "&gt;")
            ));
        }
        s.push_str("</table></body></html>");
        s
    } else {
        let mut s = String::from("timestamp,level,message\n");
        for l in logs {
            s.push_str(&format!(
                "\"{}\",\"{}\",\"{}\"\n",
                l.timestamp.format("%Y-%m-%d %H:%M:%S"),
                l.level.russian_label(),
                l.message.replace('"', "\"\"")
            ));
        }
        s
    };

    if std::fs::write(&path, content).is_ok() {
        Some(path)
    } else {
        None
    }
}