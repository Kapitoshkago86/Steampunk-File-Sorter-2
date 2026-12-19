use super::system_summary::rec_badge;
use super::{DialogAction, DialogsState};
use crate::domain::categorizer::{compile_ignore_globs, parse_glob_rules};
use crate::domain::entities::{
    AppSettings, ConflictStrategy, DuplicateDeleteMode, HardwareInfo, HashAlgorithm, KeepStrategy,
    OriginalLocationFormat,
};
use crate::infrastructure::audio::{SoundEffect, play_effect};
use crate::infrastructure::hardware::apply_hardware_auto_tuning;
use crate::infrastructure::settings::{delete_preset, list_presets, load_preset, save_preset};
use crate::infrastructure::windows_shell::{install_context_menu, uninstall_context_menu};
use crate::presentation::theme::C;
use eframe::egui::{self, Color32, CornerRadius, Stroke};
use std::path::Path;

fn expert_card(ui: &mut egui::Ui, title: &str, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::NONE
        .fill(Color32::from_rgb(0x16, 0x0b, 0x05))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0x52, 0x35, 0x12)))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                egui::RichText::new(title)
                    .strong()
                    .size(11.0)
                    .color(C::TXT_GOLD),
            );
            ui.add_space(4.0);
            add_contents(ui);
        });
    ui.add_space(7.0);
}

fn status_pill(ui: &mut egui::Ui, text: &str, ok: bool) {
    let (bg, border, fg) = if ok {
        (
            Color32::from_rgb(0x13, 0x38, 0x22),
            Color32::from_rgb(0x2e, 0x7d, 0x4b),
            Color32::from_rgb(0x88, 0xe8, 0xa8),
        )
    } else {
        (
            Color32::from_rgb(0x3a, 0x26, 0x0c),
            Color32::from_rgb(0x8c, 0x5c, 0x18),
            C::TXT_GOLD,
        )
    };
    egui::Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).size(10.5).strong().color(fg));
        });
}

fn styled_action_btn(
    ui: &mut egui::Ui,
    label: &str,
    fill: Color32,
    border: Color32,
    text_color: Color32,
) -> egui::Response {
    ui.add(
        egui::Button::new(egui::RichText::new(label).strong().size(12.0).color(text_color))
            .fill(fill)
            .stroke(Stroke::new(1.2_f32, border))
            .corner_radius(CornerRadius::same(5))
            .min_size(egui::vec2(118.0, 28.0)),
    )
}

impl DialogsState {
    pub(super) fn draw_expert_mode(
        &mut self,
        ctx: &egui::Context,
        hw: &HardwareInfo,
        presets_dir: &Path,
    ) -> Option<DialogAction> {
        let mut open = self.show_expert_mode;
        let mut close_clicked = false;
        let mut action = None;

        let default_size = egui::vec2(860.0, 620.0);
        let max_size = (ctx.screen_rect().size() - egui::Vec2::splat(24.0)).max(egui::Vec2::new(400.0, 300.0));
        let win_size = egui::vec2(default_size.x.min(max_size.x), default_size.y.min(max_size.y));

        egui::Window::new("ЭКСПЕРТНЫЙ РЕЖИМ — РАСШИРЕННЫЕ НАСТРОЙКИ")
            .open(&mut open)
            .order(egui::Order::Foreground)
            .frame(super::steampunk_dialog_frame())
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .fixed_size(win_size)
            .movable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                // Header banner card
                let is_optimized = self.draft_settings.thread_count == hw.recommended_threads
                    && self.draft_settings.io_buffer_size_kb == hw.recommended_buffer_kb;
                egui::Frame::NONE
                    .fill(Color32::from_rgb(0x21, 0x12, 0x07))
                    .stroke(Stroke::new(1.2_f32, C::BR_MID))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    egui::RichText::new("МАСТЕРСКАЯ МЕХАНИКА · КАЛИБРОВКА УЗЛОВ")
                                        .strong()
                                        .size(14.0)
                                        .color(C::TXT_GOLD),
                                );
                                ui.label(
                                    egui::RichText::new(
                                        "Расширенные настройки паровой машины с привязкой к параметрам вашего ПК",
                                    )
                                    .size(10.5)
                                    .color(C::TXT_CREAM),
                                );
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if is_optimized {
                                    status_pill(ui, "Оптимизировано под ПК", true);
                                } else {
                                    status_pill(ui, "Доступна автокалибровка", false);
                                }
                            });
                        });
                    });
                ui.add_space(6.0);

                // Preset profiles bar
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Пресет:").color(C::TXT_CREAM));
                    egui::ComboBox::from_id_salt("preset_selector")
                        .selected_text(self.selected_preset.as_deref().unwrap_or("— выберите —"))
                        .show_ui(ui, |ui| {
                            for name in &self.available_presets {
                                ui.selectable_value(
                                    &mut self.selected_preset,
                                    Some(name.clone()),
                                    name,
                                );
                            }
                        });
                    if ui.button("Загрузить").clicked()
                        && let Some(name) = &self.selected_preset
                        && let Ok(loaded) = load_preset(presets_dir, name)
                    {
                        self.draft_settings = loaded;
                    }
                    if ui.button("Удалить").clicked()
                        && let Some(name) = self.selected_preset.take()
                    {
                        let _ = delete_preset(presets_dir, &name);
                        self.available_presets = list_presets(presets_dir);
                    }
                    ui.add(
                        egui::TextEdit::singleline(&mut self.preset_name_input)
                            .hint_text("Имя нового пресета...")
                            .desired_width(145.0),
                    );
                    if ui.button("Сохранить").clicked()
                        && save_preset(presets_dir, &self.preset_name_input, &self.draft_settings)
                            .is_ok()
                    {
                        self.selected_preset = Some(self.preset_name_input.trim().to_owned());
                        self.preset_name_input.clear();
                        self.available_presets = list_presets(presets_dir);
                    }
                });
                ui.add_space(4.0);

                // Steampunk tab strip
                ui.horizontal(|ui| {
                    for (idx, name) in [
                        "Основные",
                        "Производительность",
                        "Медиа и форматы",
                    ]
                    .iter()
                    .enumerate()
                    {
                        let selected = self.expert_tab == idx;
                        let btn = egui::Button::new(
                            egui::RichText::new(*name)
                                .strong()
                                .size(12.0)
                                .color(if selected { C::TXT_GOLD } else { C::TXT_CREAM }),
                        )
                        .fill(if selected {
                            Color32::from_rgb(0x36, 0x1e, 0x0a)
                        } else {
                            Color32::from_rgb(0x18, 0x0d, 0x05)
                        })
                        .stroke(Stroke::new(
                            if selected { 1.4_f32 } else { 0.8_f32 },
                            if selected { C::BR_BASE } else { Color32::from_rgb(0x4c, 0x30, 0x12) },
                        ))
                        .corner_radius(CornerRadius::same(4))
                        .min_size(egui::vec2(145.0, 26.0));
                        if ui.add(btn).clicked() {
                            self.expert_tab = idx;
                        }
                    }
                });
                ui.separator();

                let scroll_h = (ui.available_height() - 44.0).max(240.0);
                {
                    let s = &mut self.draft_settings;
                    egui::ScrollArea::vertical()
                        .max_height(scroll_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| match self.expert_tab {
                            0 => Self::draw_tab_general(ui, s),
                            1 => Self::draw_tab_performance(
                                ui,
                                s,
                                hw,
                                &mut self.context_menu_installed,
                            ),
                            _ => Self::draw_tab_media(ui, s),
                        });
                }

                ui.separator();
                ui.horizontal(|ui| {
                    if styled_action_btn(
                        ui,
                        "Автонастройка под ПК",
                        Color32::from_rgb(0x13, 0x42, 0x3f),
                        Color32::from_rgb(0x28, 0x7c, 0x74),
                        Color32::from_rgb(0xb8, 0xf4, 0xec),
                    )
                    .clicked()
                    {
                        self.draft_settings.auto_hardware_tuning = true;
                        apply_hardware_auto_tuning(&mut self.draft_settings, hw);
                    }
                    if styled_action_btn(
                        ui,
                        "Сбросить к заводским",
                        Color32::from_rgb(0x4a, 0x1e, 0x10),
                        Color32::from_rgb(0x9a, 0x48, 0x26),
                        Color32::from_rgb(0xf8, 0xd4, 0xb8),
                    )
                    .clicked()
                    {
                        self.draft_settings = AppSettings::default();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if styled_action_btn(
                            ui,
                            "Отмена",
                            Color32::from_rgb(0x26, 0x16, 0x0a),
                            Color32::from_rgb(0x68, 0x44, 0x1c),
                            C::TXT_CREAM,
                        )
                        .clicked()
                        {
                            close_clicked = true;
                        }
                        if styled_action_btn(
                            ui,
                            "Применить",
                            Color32::from_rgb(0x18, 0x4e, 0x28),
                            Color32::from_rgb(0x3a, 0x9c, 0x54),
                            Color32::from_rgb(0xd8, 0xff, 0xe2),
                        )
                        .clicked()
                        {
                            action = Some(DialogAction::SaveSettings(Box::new(
                                self.draft_settings.clone(),
                            )));
                            close_clicked = true;
                        }
                    });
                });
            });

        self.show_expert_mode = open && !close_clicked;
        action
    }

    fn draw_tab_general(ui: &mut egui::Ui, s: &mut AppSettings) {
        let prev_ro = s.read_only_mode;
        let prev_dry = s.preview_mode;
        let non_destructive = s.read_only_mode || s.preview_mode;

        expert_card(ui, "ОБРАБОТКА ФАЙЛОВ", |ui| {
            if non_destructive {
                ui.label(
                    egui::RichText::new(
                        "Включён безопасный режим без изменений: удаление, перенос и резервное копирование отключены автоматически.",
                    )
                    .size(11.0)
                    .color(C::LED_AMBER),
                );
                ui.add_space(3.0);
            }
            egui::Grid::new("expert_files_grid")
                .num_columns(2)
                .spacing([24.0, 5.0])
                .show(ui, |ui| {
                    ui.checkbox(&mut s.keep_subfolders, "Сохранять структуру исходных подпапок");
                    ui.checkbox(&mut s.skip_system_files, "Пропускать системные и скрытые файлы");
                    ui.end_row();

                    ui.add_enabled(
                        !non_destructive,
                        egui::Checkbox::new(&mut s.remove_duplicates, "Удалять найденные дубликаты"),
                    );
                    ui.add_enabled(
                        !non_destructive,
                        egui::Checkbox::new(
                            &mut s.backup_before_processing,
                            "Резервная копия (_BACKUP) перед работой",
                        ),
                    );
                    ui.end_row();

                    let dupe_opts_enabled = !non_destructive && s.remove_duplicates;
                    ui.add_enabled(
                        dupe_opts_enabled,
                        egui::Checkbox::new(
                            &mut s.use_recycle_bin,
                            "Удалять дубликаты в Корзину (безопасно)",
                        ),
                    );
                    ui.add_enabled(
                        dupe_opts_enabled,
                        egui::Checkbox::new(
                            &mut s.backup_before_duplicate_removal,
                            "Копировать дубликаты в _BACKUP_DUPES",
                        ),
                    );
                    ui.end_row();

                    ui.add_enabled(
                        dupe_opts_enabled,
                        egui::Checkbox::new(
                            &mut s.protect_unknown_from_dedup,
                            "Не удалять неизвестные файлы при отсеве",
                        ),
                    );
                    ui.checkbox(&mut s.save_original_locations, "Сохранять карту исходных путей");
                    ui.end_row();

                    ui.add_enabled(
                        !non_destructive,
                        egui::Checkbox::new(
                            &mut s.copy_instead_of_move,
                            "Безопасное копирование (исходники не трогать)",
                        ),
                    );
                    ui.checkbox(&mut s.preview_mode, "Режим осмотра (Dry-run без перемещения)");
                    ui.end_row();

                    ui.add_enabled(
                        !non_destructive && !s.copy_instead_of_move,
                        egui::Checkbox::new(
                            &mut s.remove_empty_dirs,
                            "Удалять пустые подпапки после сортировки",
                        ),
                    );
                    ui.checkbox(&mut s.read_only_mode, "Строгий режим «Только чтение»");
                    ui.end_row();

                    ui.add_enabled(
                        !non_destructive,
                        egui::Checkbox::new(&mut s.rollback_on_error, "Откатывать всю сессию при ошибке"),
                    );
                    ui.label("");
                    ui.end_row();
                });
        });

        let changed_ro = s.read_only_mode != prev_ro;
        let changed_dry = s.preview_mode != prev_dry;
        sanitize_settings_conflicts(s, changed_ro, changed_dry);

        expert_card(ui, "ИСКЛЮЧЕНИЯ И ОГРАНИЧЕНИЯ", |ui| {
            egui::Grid::new("expert_limits_grid")
                .num_columns(2)
                .spacing([14.0, 6.0])
                .show(ui, |ui| {
                    ui.label("Макс. глубина скана (0 = без лимита):");
                    ui.add(egui::DragValue::new(&mut s.max_scan_depth).range(0..=64));
                    ui.end_row();

                    ui.label("Исключённые расширения:");
                    ui.add(
                        egui::TextEdit::singleline(&mut s.excluded_extensions).desired_width(380.0),
                    );
                    ui.end_row();

                    ui.label("Макс. размер файла в МБ (0 = без лимита):");
                    ui.add(egui::DragValue::new(&mut s.max_file_size_mb).range(0..=500_000));
                    ui.end_row();

                    ui.label("Макс. длина пути:");
                    ui.add(egui::DragValue::new(&mut s.max_path_length).range(80..=1024));
                    ui.end_row();

                    ui.label("Папка для бэкапов (пусто = авто):");
                    ui.add(
                        egui::TextEdit::singleline(&mut s.backup_folder)
                            .hint_text("По умолчанию: <назначение>/_BACKUP")
                            .desired_width(380.0),
                    );
                    ui.end_row();
                });
        });

        expert_card(ui, "РАЗРЕШЕНИЕ КОНФЛИКТОВ И ЗАПАС МЕСТА", |ui| {
            egui::Grid::new("expert_conflicts_grid")
                .num_columns(3)
                .spacing([14.0, 6.0])
                .show(ui, |ui| {
                    ui.label("Стратегия выбора оригинала:");
                    egui::ComboBox::from_id_salt("keep_strategy")
                        .selected_text(s.duplicate_keep_strategy.label())
                        .show_ui(ui, |ui| {
                            for st in [
                                KeepStrategy::BestQuality,
                                KeepStrategy::Newest,
                                KeepStrategy::Oldest,
                                KeepStrategy::Largest,
                                KeepStrategy::First,
                            ] {
                                ui.selectable_value(
                                    &mut s.duplicate_keep_strategy,
                                    st,
                                    st.label(),
                                );
                            }
                        });
                    ui.label("");
                    ui.end_row();

                    ui.label("Конфликты имён:");
                    egui::ComboBox::from_id_salt("conflict_strategy")
                        .selected_text(s.conflict_strategy.label())
                        .show_ui(ui, |ui| {
                            for st in [
                                ConflictStrategy::Suffix,
                                ConflictStrategy::Overwrite,
                                ConflictStrategy::Skip,
                            ] {
                                ui.selectable_value(&mut s.conflict_strategy, st, st.label());
                            }
                        });
                    ui.label("");
                    ui.end_row();

                    ui.label("Удаление дубликатов:");
                    egui::ComboBox::from_id_salt("dupe_delete_mode")
                        .selected_text(s.duplicate_delete_mode.label())
                        .show_ui(ui, |ui| {
                            for m in [
                                DuplicateDeleteMode::QuarantineFallback,
                                DuplicateDeleteMode::Quarantine,
                                DuplicateDeleteMode::RecycleBin,
                            ] {
                                ui.selectable_value(&mut s.duplicate_delete_mode, m, m.label());
                            }
                        });
                    ui.label("");
                    ui.end_row();

                    ui.label("Формат карты путей:");
                    ui.horizontal(|ui| {
                        ui.selectable_value(
                            &mut s.original_location_format,
                            OriginalLocationFormat::JSON,
                            "JSON",
                        );
                        ui.selectable_value(
                            &mut s.original_location_format,
                            OriginalLocationFormat::CSV,
                            "CSV",
                        );
                    });
                    ui.label("");
                    ui.end_row();

                    ui.label("Мин. свободное место на диске (МБ):");
                    ui.add(egui::DragValue::new(&mut s.min_free_space_mb).range(0..=50_000));
                    if s.min_free_space_mb >= 500 {
                        status_pill(ui, "Оптимум (>=500 МБ)", true);
                    } else {
                        ui.label("");
                    }
                    ui.end_row();

                    ui.checkbox(&mut s.confirm_large_operations, "Подтверждать крупные операции");
                    if s.confirm_large_operations {
                        ui.horizontal(|ui| {
                            ui.label("Порог:");
                            ui.add(
                                egui::DragValue::new(&mut s.large_operation_threshold)
                                    .range(50..=500_000),
                            );
                            ui.label("файлов");
                        });
                    } else {
                        ui.label("");
                    }
                    ui.label("");
                    ui.end_row();
                });
        });
    }

    fn draw_tab_performance(
        ui: &mut egui::Ui,
        s: &mut AppSettings,
        hw: &HardwareInfo,
        context_menu_installed: &mut bool,
    ) {
        let thread_ratio = (s.thread_count as f32 / hw.recommended_threads.max(1) as f32).min(1.0);
        let buf_ratio =
            (s.io_buffer_size_kb as f32 / hw.recommended_buffer_kb.max(1) as f32).min(1.0);
        let turbo_pct = ((thread_ratio * 0.6 + buf_ratio * 0.4) * 100.0).round() as u32;

        expert_card(ui, "КАЛИБРОВКА СКОРОСТИ", |ui| {
            ui.label(
                egui::RichText::new(format!(
                    "CPU: {} ({} логич. потоков) · RAM: {:.1} ГБ · Рекомендовано: {} потоков / {} КБ буфер",
                    hw.cpu_brand,
                    hw.logical_cores,
                    hw.ram_total_gb,
                    hw.recommended_threads,
                    hw.recommended_buffer_kb
                ))
                .size(11.0)
                .color(C::TXT_CREAM),
            );
            ui.add_space(4.0);
            ui.add(
                egui::ProgressBar::new((turbo_pct as f32 / 100.0).clamp(0.0, 1.0))
                    .text(
                        egui::RichText::new(format!("Калибровка скорости: {turbo_pct}% / 100%"))
                            .color(C::TXT_CREAM)
                            .strong(),
                    )
                    .fill(Color32::from_rgb(0x1f, 0x62, 0x40)),
            );
        });

        expert_card(ui, "АДАПТАЦИЯ ПОД ЖЕЛЕЗО ПК", |ui| {
            ui.horizontal(|ui| {
                ui.checkbox(
                    &mut s.auto_hardware_tuning,
                    "Автоматически подстраивать производительность под этот ПК при запуске",
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if s.auto_hardware_tuning {
                        status_pill(ui, "Оптимум", true);
                    }
                });
            });
        });

        expert_card(ui, "МНОГОПОТОЧНОСТЬ И БУФЕР", |ui| {
            egui::Grid::new("expert_threads_grid")
                .num_columns(3)
                .spacing([14.0, 6.0])
                .show(ui, |ui| {
                    ui.label("Количество потоков:");
                    ui.add(egui::Slider::new(&mut s.thread_count, 1..=32));
                    if s.thread_count == hw.recommended_threads {
                        status_pill(ui, &format!("Оптимум ({})", hw.recommended_threads), true);
                    } else {
                        rec_badge(ui, &format!("реком. {}", hw.recommended_threads));
                    }
                    ui.end_row();

                    ui.label("Буфер чтения/записи (КБ):");
                    ui.add(egui::Slider::new(&mut s.io_buffer_size_kb, 32..=2048));
                    if s.io_buffer_size_kb == hw.recommended_buffer_kb {
                        status_pill(
                            ui,
                            &format!("Оптимум ({} КБ)", hw.recommended_buffer_kb),
                            true,
                        );
                    } else {
                        rec_badge(ui, &format!("реком. {} КБ", hw.recommended_buffer_kb));
                    }
                    ui.end_row();
                });
        });

        expert_card(ui, "СВЕРКА ДУБЛИКАТОВ И КЭШИРОВАНИЕ", |ui| {
            ui.horizontal(|ui| {
                ui.label("Алгоритм хэширования:");
                egui::ComboBox::from_id_salt("hash_algo_combo")
                    .selected_text(s.hash_algorithm.label())
                    .show_ui(ui, |ui| {
                        for algo in [
                            HashAlgorithm::XxHash64,
                            HashAlgorithm::Blake3,
                            HashAlgorithm::Sha256,
                            HashAlgorithm::Md5,
                        ] {
                            ui.selectable_value(&mut s.hash_algorithm, algo, algo.label());
                        }
                    });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if matches!(
                        s.hash_algorithm,
                        HashAlgorithm::Blake3 | HashAlgorithm::XxHash64
                    ) {
                        status_pill(ui, "Оптимум (высокая скорость)", true);
                    }
                });
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.checkbox(&mut s.enable_cache, "Ускорять повторное сканирование (кэш)");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if s.enable_cache {
                        status_pill(ui, "Оптимум", true);
                    }
                });
            });
            ui.checkbox(
                &mut s.skip_locked_files,
                "Пропускать занятые другими программами файлы",
            );
        });

        expert_card(ui, "ИНТЕРФЕЙС, ЗВУК И ПРОВОДНИК WINDOWS", |ui| {
            ui.horizontal(|ui| {
                ui.checkbox(
                    &mut s.enable_animations,
                    "Включить анимации механизмов (паровоз, трубы, дым)",
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if s.enable_animations {
                        status_pill(ui, "Оптимум", true);
                    }
                });
            });
            ui.add_enabled(
                s.enable_animations,
                egui::Checkbox::new(
                    &mut s.cursor_steam_enabled,
                    "Пар у курсора при движении и клике",
                ),
            );
            ui.checkbox(
                &mut s.sound_notifications,
                "Звуковые эффекты",
            );
            ui.horizontal(|ui| {
                ui.label("Громкость звуков:");
                ui.add(egui::Slider::new(&mut s.sound_volume, 0.0..=1.0).fixed_decimals(2));
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Прослушать:");
                for (effect, title) in SoundEffect::ALL {
                    if ui.small_button(title).clicked() {
                        play_effect(effect, true, s.sound_volume);
                    }
                }
            });
            ui.checkbox(
                &mut s.show_backup_warning,
                "Предупреждение перед запуском сортировки",
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Контекстное меню Windows (Проводник):");
                if *context_menu_installed {
                    if ui.button("Удалить пункт").clicked() && uninstall_context_menu().is_ok()
                    {
                        *context_menu_installed = false;
                    }
                } else if ui
                    .button("Добавить «Разобрать в Steampunk File Sorter 2»")
                    .clicked()
                    && let Ok(exe) = std::env::current_exe()
                    && install_context_menu(&exe).is_ok()
                {
                    *context_menu_installed = true;
                }
            });
        });
    }

    fn draw_tab_media(ui: &mut egui::Ui, s: &mut AppSettings) {
        expert_card(ui, "ОБРАБОТКА МЕДИАФАЙЛОВ", |ui| {
            ui.checkbox(
                &mut s.rename_media,
                "Переименовывать медиафайлы по дате съёмки (ДД_ММ_ГГГГ_ЧЧ_ММ_СС)",
            );
            ui.checkbox(
                &mut s.preserve_exif,
                "Сохранять и читать EXIF, MP4/MOV даты и аудио-теги",
            );
        });

        expert_card(ui, "ЗАЩИТА И РАСПОЗНАВАНИЕ РЕДКИХ ФОРМАТОВ", |ui| {
            ui.checkbox(
                &mut s.deep_signature_detection,
                "Глубокое определение неизвестных файлов по сигнатурам байтов и ZIP",
            );
            ui.checkbox(
                &mut s.group_unknown_by_extension,
                "Раскладывать неизвестные форматы по подпапкам их расширений",
            );
            ui.checkbox(
                &mut s.auto_shorten_long_paths,
                "Автоматически укорачивать слишком длинные пути",
            );
            ui.add_space(4.0);
            egui::Grid::new("expert_media_rules_grid")
                .num_columns(2)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    ui.label("Свои правила (.ext=Категория):");
                    ui.add(
                        egui::TextEdit::singleline(&mut s.custom_extension_rules)
                            .hint_text(".myk=Документы; .myraw=Фото и Видео")
                            .desired_width(360.0),
                    );
                    ui.end_row();

                    ui.label("Маски игнорирования (globset):");
                    ui.add(
                        egui::TextEdit::singleline(&mut s.ignore_glob_patterns)
                            .hint_text("*.tmp; **/cache/**; ~$*")
                            .desired_width(360.0),
                    );
                    ui.end_row();

                    ui.label("Правила масок (маска=Категория):");
                    ui.add(
                        egui::TextEdit::singleline(&mut s.custom_glob_rules)
                            .hint_text("*отчёт*.pdf=Документы")
                            .desired_width(360.0),
                    );
                    ui.end_row();
                });
            if let Err(err) = compile_ignore_globs(&s.ignore_glob_patterns) {
                ui.label(egui::RichText::new(err).size(11.0).color(C::LED_HOT));
            }
            if let Err(err) = parse_glob_rules(&s.custom_glob_rules) {
                ui.label(egui::RichText::new(err).size(11.0).color(C::LED_HOT));
            }
        });

        expert_card(ui, "КАТАЛОГ ПОДДЕРЖИВАЕМЫХ ФОРМАТОВ", |ui| {
            for line in [
                "• Фото и Видео: JPG, PNG, HEIC, AVIF, JXL, QOI, RAW (CR2/CR3/NEF/ARW/DNG), PSD, SVG, MP4, MKV, MOV, MOD/MOI, BRAW",
                "• Документы: PDF, DOCX, XLSX, PPTX, DJVU, EPUB, FB2, RTF, ODT, SQLite, BLEND, FBX, STL, GLB, DWG, TTF/WOFF2",
                "• Аудио и Музыка: MP3, FLAC, WAV, OGG, OPUS, M4A, DSD/DSF, APE, MIDI, FLP, ALS, AUP3, M3U8, CUE",
                "• Архивы: ZIP, RAR, 7Z, TAR.GZ/ZST/XZ, ISO, QCOW2, VHDX, OVA, NUPKG, WHL, VSIX",
                "• Программы и Код: EXE, MSI, APK, DEB, RPM, DMG, AppImage, DLL, PY, RS, JS/TS, C/C++, HTML/CSS, JSON, YAML, TOML",
            ] {
                ui.label(egui::RichText::new(line).size(10.5).color(C::TXT_CREAM));
            }
        });
    }
}

/// Ensures mutually exclusive and non-contradictory flags in `AppSettings`.
pub fn sanitize_settings_conflicts(
    s: &mut AppSettings,
    changed_read_only: bool,
    changed_preview: bool,
) {
    if changed_read_only && s.read_only_mode {
        s.preview_mode = false;
    } else if changed_preview && s.preview_mode {
        s.read_only_mode = false;
    }
    if s.read_only_mode || s.preview_mode {
        s.remove_duplicates = false;
        s.remove_empty_dirs = false;
        s.backup_before_processing = false;
        s.backup_before_duplicate_removal = false;
        s.copy_instead_of_move = false;
        s.fast_direct_move = false;
    } else if s.copy_instead_of_move {
        s.fast_direct_move = false;
        s.remove_empty_dirs = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_destructive_modes_disable_conflicting_flags() {
        let mut s = AppSettings {
            remove_duplicates: true,
            remove_empty_dirs: true,
            backup_before_processing: true,
            backup_before_duplicate_removal: true,
            copy_instead_of_move: true,
            fast_direct_move: true,
            read_only_mode: true,
            preview_mode: true,
            ..AppSettings::default()
        };
        sanitize_settings_conflicts(&mut s, true, false);
        assert!(s.read_only_mode);
        assert!(!s.preview_mode);
        assert!(!s.remove_duplicates);
        assert!(!s.remove_empty_dirs);
        assert!(!s.backup_before_processing);
        assert!(!s.backup_before_duplicate_removal);
        assert!(!s.copy_instead_of_move);
        assert!(!s.fast_direct_move);
    }

    #[test]
    fn copy_mode_disables_fast_move_and_empty_dir_removal() {
        let mut s = AppSettings {
            copy_instead_of_move: true,
            fast_direct_move: true,
            remove_empty_dirs: true,
            ..AppSettings::default()
        };
        sanitize_settings_conflicts(&mut s, false, false);
        assert!(!s.fast_direct_move);
        assert!(!s.remove_empty_dirs);
    }
}
