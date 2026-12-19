use super::{DialogAction, DialogsState, kv};
use crate::domain::entities::{AppSettings, HardwareInfo};
use crate::presentation::theme::C;
use eframe::egui;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SystemTab {
    #[default]
    Config,
    Cpu,
    Ram,
    Gpu,
    Disks,
    Network,
    Processes,
    Temperatures,
    Recommendations,
}

impl SystemTab {
    pub const ALL: [(Self, &'static str); 9] = [
        (Self::Config, "Конфигурация"),
        (Self::Cpu, "CPU"),
        (Self::Ram, "RAM"),
        (Self::Gpu, "GPU / Процесс"),
        (Self::Disks, "Диски"),
        (Self::Network, "Сеть"),
        (Self::Processes, "Процессы"),
        (Self::Temperatures, "Температуры"),
        (Self::Recommendations, "Рекомендации"),
    ];
}

impl DialogsState {
    pub(super) fn draw_system_summary(
        &mut self,
        ctx: &egui::Context,
        hw: &HardwareInfo,
        settings: &AppSettings,
    ) -> Option<DialogAction> {
        let mut open = self.show_system_summary;
        let mut close_clicked = false;
        let mut action = None;

        let max_size = (ctx.screen_rect().size() - egui::Vec2::splat(24.0)).max(egui::Vec2::new(400.0, 300.0));
        let win_size = egui::Vec2::new(820.0_f32.min(max_size.x), 540.0_f32.min(max_size.y));
        egui::Window::new("ПАСПОРТ ПК — СВОДКА СИСТЕМЫ")
            .open(&mut open)
            .order(egui::Order::Foreground)
            .frame(super::steampunk_dialog_frame())
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .fixed_size(win_size)
            .movable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new("ПАСПОРТ ПАРОВОЙ МАШИНЫ (STEAMPUNK FILE SORTER 2)")
                        .strong()
                        .size(14.0)
                        .color(C::TXT_GOLD),
                );
                ui.add_space(4.0);

                ui.horizontal_wrapped(|ui| {
                    for (tab, title) in SystemTab::ALL {
                        if ui.selectable_label(self.system_tab == tab, title).clicked() {
                            self.system_tab = tab;
                        }
                    }
                });
                ui.separator();

                egui::ScrollArea::vertical()
                    .max_height(345.0)
                    .show(ui, |ui| match self.system_tab {
                        SystemTab::Config => {
                            kv(ui, "ОС:", &format!("{} {}", hw.os_name, hw.os_version));
                            kv(ui, "Имя узла:", &hw.host_name);
                            kv(ui, "Архитектура:", &hw.cpu_arch);
                            kv(ui, "Процессор:", &hw.cpu_brand);
                            kv(ui, "Оперативная память:", &format!("{:.2} ГБ", hw.ram_total_gb));
                            kv(ui, "Томов обнаружено:", &format!("{}", hw.disks.len()));
                            kv(ui, "Сетевых интерфейсов:", &format!("{}", hw.networks.len()));
                        }
                        SystemTab::Cpu => {
                            kv(ui, "Модель CPU:", &hw.cpu_brand);
                            kv(ui, "Физических ядер:", &format!("{}", hw.physical_cores));
                            kv(ui, "Логических потоков:", &format!("{}", hw.logical_cores));
                            kv(ui, "Частота:", &format!("{} МГц", hw.cpu_freq_mhz));
                            kv(ui, "Общая тяга (CPU):", &format!("{:.1}%", hw.cpu_usage_percent));
                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new("Загрузка по логическим ядрам:")
                                    .strong()
                                    .color(C::TXT_GOLD),
                            );
                            egui::Grid::new("per_core_grid")
                                .num_columns(4)
                                .spacing([12.0, 4.0])
                                .show(ui, |ui| {
                                    for (i, &usage) in hw.per_core_usage.iter().enumerate() {
                                        let col = if usage > 85.0 {
                                            C::LED_HOT
                                        } else if usage > 55.0 {
                                            C::LED_AMBER
                                        } else {
                                            C::LED_GREEN
                                        };
                                        ui.label(
                                            egui::RichText::new(format!("Ядро #{i:02}: {usage:5.1}%"))
                                                .monospace()
                                                .size(10.5)
                                                .color(col),
                                        );
                                        if i % 4 == 3 {
                                            ui.end_row();
                                        }
                                    }
                                });
                        }
                        SystemTab::Ram => {
                            kv(ui, "Всего RAM:", &format!("{:.2} ГБ", hw.ram_total_gb));
                            kv(
                                ui,
                                "Занято:",
                                &format!("{:.2} ГБ ({:.1}%)", hw.ram_used_gb, hw.ram_used_percent),
                            );
                            kv(ui, "Доступно:", &format!("{:.2} ГБ", hw.ram_available_gb));
                            kv(ui, "Реком. буфер I/O:", &format!("{} КБ", hw.recommended_buffer_kb));
                        }
                        SystemTab::Gpu => {
                            kv(ui, "Рендерер UI:", "OpenGL / eframe-glow (аппаратное ускорение)");
                            kv(
                                ui,
                                "Память процесса 2 Rast:",
                                &format!("{:.1} МБ", hw.process_memory_mb),
                            );
                            kv(ui, "Активных потоков:", &format!("{}", settings.thread_count));
                            kv(ui, "Алгоритм хэша:", settings.hash_algorithm.label());
                            kv(
                                ui,
                                "Кэш SQLite:",
                                if settings.enable_cache {
                                    "Включён (WAL)"
                                } else {
                                    "Отключён"
                                },
                            );
                        }
                        SystemTab::Disks => {
                            for d in &hw.disks {
                                ui.group(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{} [{}] — {} ({})",
                                            d.mount_point, d.label, d.disk_kind, d.fs_type
                                        ))
                                        .strong()
                                        .color(C::TXT_GOLD),
                                    );
                                    ui.label(format!(
                                        "Всего: {:.1} ГБ | Занято: {:.1} ГБ ({:.1}%) | Свободно: {:.1} ГБ",
                                        d.total_gb, d.used_gb, d.used_percent, d.free_gb
                                    ));
                                });
                            }
                        }
                        SystemTab::Network => {
                            if hw.networks.is_empty() {
                                if self.hw_refreshing {
                                    ui.horizontal(|ui| {
                                        ui.spinner();
                                        ui.label("Сбор данных о сетевых интерфейсах в фоне...");
                                    });
                                } else {
                                    ui.label("Нажмите «ОБНОВИТЬ ДАННЫЕ» для опроса сетевых интерфейсов.");
                                }
                            } else {
                                egui::Grid::new("net_table")
                                    .num_columns(4)
                                    .striped(true)
                                    .spacing([12.0, 4.0])
                                    .show(ui, |ui| {
                                        ui.strong("Интерфейс");
                                        ui.strong("MAC-адрес");
                                        ui.strong("Принято (МБ)");
                                        ui.strong("Отправлено (МБ)");
                                        ui.end_row();
                                        for n in &hw.networks {
                                            ui.label(&n.name);
                                            ui.label(egui::RichText::new(&n.mac_address).monospace());
                                            ui.label(format!("{:.1}", n.received_mb));
                                            ui.label(format!("{:.1}", n.transmitted_mb));
                                            ui.end_row();
                                        }
                                    });
                            }
                        }
                        SystemTab::Processes => {
                            if hw.top_processes.is_empty() {
                                if self.hw_refreshing {
                                    ui.horizontal(|ui| {
                                        ui.spinner();
                                        ui.label("Сбор списка процессов в фоне...");
                                    });
                                } else {
                                    ui.label("Нажмите «ОБНОВИТЬ ДАННЫЕ» для списка процессов.");
                                }
                            } else {
                                egui::Grid::new("proc_table")
                                    .num_columns(5)
                                    .striped(true)
                                    .spacing([12.0, 4.0])
                                    .show(ui, |ui| {
                                        ui.strong("PID");
                                        ui.strong("Процесс");
                                        ui.strong("CPU %");
                                        ui.strong("RAM (МБ)");
                                        ui.strong("Статус");
                                        ui.end_row();
                                        for p in &hw.top_processes {
                                            ui.label(egui::RichText::new(p.pid.to_string()).monospace());
                                            ui.label(&p.name);
                                            ui.label(format!("{:.1}%", p.cpu_usage));
                                            ui.label(format!("{:.1}", p.memory_mb));
                                            ui.label(&p.status);
                                            ui.end_row();
                                        }
                                    });
                            }
                        }
                        SystemTab::Temperatures => {
                            if hw.temperatures.is_empty() {
                                if self.hw_refreshing {
                                    ui.horizontal(|ui| {
                                        ui.spinner();
                                        ui.label("Опрос датчиков температуры в фоне...");
                                    });
                                } else {
                                    ui.label(
                                        egui::RichText::new(
                                            "Датчики температуры не отдаются ОС без прав администратора или драйвера WMI.",
                                        )
                                        .color(C::TXT_DIM),
                                    );
                                }
                            } else {
                                for t in &hw.temperatures {
                                    let max_str = t
                                        .max_c
                                        .map_or_else(String::new, |m| format!(" (макс. {m:.1}°C)"));
                                    kv(ui, &t.label, &format!("{:.1}°C{max_str}", t.temp_c));
                                }
                            }
                        }
                        SystemTab::Recommendations => {
                            ui.label(
                                egui::RichText::new("Оптимальная калибровка под ваш ПК:")
                                    .strong()
                                    .color(C::TXT_GOLD),
                            );
                            ui.add_space(4.0);
                            kv(ui, "Рекомендуемые потоки:", &format!("{}", hw.recommended_threads));
                            kv(ui, "Рекомендуемый буфер I/O:", &format!("{} КБ", hw.recommended_buffer_kb));
                            kv(ui, "Рекомендуемый хэш:", "xxHash64 (SIMD-ускорение)");
                            kv(ui, "Кэш сканирования:", "Включён");
                            ui.add_space(8.0);
                            if ui.button("ПРИМЕНИТЬ РЕКОМЕНДАЦИИ В 1 КЛИК").clicked() {
                                action = Some(DialogAction::ApplyRecommendedSettings);
                            }
                        }
                    });

                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("ОБНОВИТЬ ДАННЫЕ").clicked() {
                        action = Some(DialogAction::RefreshHardware);
                    }
                    if ui.button("ЗАКРЫТЬ").clicked() {
                        close_clicked = true;
                    }
                    if self.hw_refreshing {
                        ui.add_space(8.0);
                        ui.spinner();
                        ui.label(
                            egui::RichText::new("Обновление датчиков в фоне...")
                                .size(11.0)
                                .color(C::TXT_DIM),
                        );
                    }
                });
            });

        self.show_system_summary = open && !close_clicked;
        action
    }

}

pub(super) fn rec_badge(ui: &mut egui::Ui, text: &str) {
    ui.label(
        egui::RichText::new(format!("[{text}]"))
            .monospace()
            .size(10.0)
            .color(C::LED_GREEN),
    );
}