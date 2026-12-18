use crate::domain::entities::{
    CategoryId, CategoryStatsMap, HardwareInfo, LogEntry, LogLevel, SortResult,
};
use crate::presentation::theme::{
    C, dark_text_edit, draw_led_dot, draw_rivet, draw_slotted_screw, draw_vertical_gradient,
    format_bytes,
};
use eframe::egui::{self, Color32, CornerRadius, FontId, Pos2, Rect, Stroke, Vec2};

/// Compact single-line steampunk category row (`CategoryRow`, 24px tall).
pub fn draw_category_row(
    ui: &mut egui::Ui,
    category: CategoryId,
    count: usize,
    bytes: u64,
    total_files: usize,
    selected: bool,
) -> egui::Response {
    draw_named_category_row(
        ui,
        category.steampunk_label(),
        category.as_str(),
        category.rgb(),
        count,
        bytes,
        total_files,
        selected,
    )
}

/// Renders one category row with custom label, RGB accent, count, bytes, and mini bar.
#[allow(clippy::too_many_arguments)]
pub fn draw_named_category_row(
    ui: &mut egui::Ui,
    label: &str,
    canonical_name: &str,
    rgb: (u8, u8, u8),
    count: usize,
    bytes: u64,
    total_files: usize,
    selected: bool,
) -> egui::Response {
    let width = ui.available_width().max(120.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 28.0), egui::Sense::click());
    let painter = ui.painter();

    let (r, g, b) = rgb;
    let accent = Color32::from_rgb(r, g, b);

    if selected || response.hovered() {
        painter.rect_filled(
            rect,
            CornerRadius::same(3),
            if selected { C::BG_HOVER } else { Color32::from_rgba_unmultiplied(0x50, 0x22, 0x0e, 140) },
        );
        if selected {
            painter.rect_stroke(
                rect,
                CornerRadius::same(3),
                Stroke::new(1.0_f32, accent),
                egui::StrokeKind::Inside,
            );
        }
    }

    let cy = rect.center().y;
    draw_led_dot(painter, Pos2::new(rect.left() + 8.0, cy), 3.4, accent, count > 0);

    // Category label on left in category accent color
    painter.text(
        Pos2::new(rect.left() + 17.0, cy),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        accent,
    );

    // Measure right-side bytes & count so they never overlap on 4-5 digit counts
    let bytes_text = format_bytes(bytes);
    let count_text = format!("{count} шт.");
    let bytes_color = if count > 0 { C::TXT_PARCH } else { C::TXT_DIM };
    let count_color = if count > 0 { C::TXT_GOLD } else { C::TXT_CREAM };
    let bytes_galley = painter.layout_no_wrap(bytes_text, FontId::monospace(12.0), bytes_color);
    let count_galley = painter.layout_no_wrap(count_text, FontId::monospace(12.0), count_color);

    let bytes_w = bytes_galley.size().x;
    let count_w = count_galley.size().x;
    let bytes_x = rect.right() - 4.0 - bytes_w;
    let count_x = bytes_x - 8.0 - count_w;

    painter.galley(Pos2::new(bytes_x, cy - bytes_galley.size().y * 0.5), bytes_galley, bytes_color);
    painter.galley(Pos2::new(count_x, cy - count_galley.size().y * 0.5), count_galley, count_color);

    // Mini 5-segment gauge bar positioned cleanly between label and count
    let bar_right = count_x - 8.0;
    let bar_left = (bar_right - 38.0).max(rect.left() + 114.0);
    let bar_w = bar_right - bar_left;
    if bar_w >= 18.0 {
        let bar_rect = Rect::from_min_size(Pos2::new(bar_left, cy - 3.0), Vec2::new(bar_w, 6.0));
        painter.rect_filled(bar_rect, 2.0, C::BG_ABYSS);
        painter.rect_stroke(bar_rect, 2.0, Stroke::new(0.7_f32, C::BR_DARK), egui::StrokeKind::Inside);
        if total_files > 0 && count > 0 {
            let frac = (count as f32 / total_files as f32).clamp(0.06, 1.0);
            let fill = Rect::from_min_size(bar_rect.min + Vec2::splat(1.0), Vec2::new((bar_rect.width() - 2.0) * frac, 4.0));
            painter.rect_filled(fill, 1.0, accent);
        }
    }

    let category_desc = match canonical_name {
        "Фото" => "Сюда попадают все фотографии и картинки (JPG, PNG, HEIC, RAW, WebP и др.). При сортировке раскладываются по годам и месяцам съёмки.",
        "Видео" => "Сюда попадают все видеозаписи и ролики (MP4, MOV, AVI, MKV, 3GP, MOD и др.). При сортировке раскладываются по годам и месяцам съёмки.",
        "Документы" => "Текстовые документы, таблицы, презентации, PDF и электронные книги. Раскладываются в отдельную папку «Документы».",
        "Аудио и Музыка" => "Музыка, диктофонные записи, подкасты и звуковые файлы (MP3, WAV, FLAC, M4A, OGG и др.). Раскладываются в папку «Аудио и Музыка».",
        "Архивы" => "Сжатые архивы и резервные копии (ZIP, RAR, 7Z, TAR и др.). Раскладываются в папку «Архивы».",
        "Программы" => "Установщики, исполняемые файлы и образы дисков (EXE, MSI, ISO, APK и др.). Раскладываются в папку «Программы».",
        "Код" => "Исходный код, скрипты, конфиги и разметка (RS, PY, JS, HTML, JSON и др.). Раскладываются в папку «Код».",
        _ => "Редкие или нестандартные форматы, которые не вошли в основные категории. По умолчанию защищены от случайного удаления дубликатов.",
    };
    response.on_hover_text(format!(
        "{label} — найдено: {count} ({})\n{category_desc}\nНажмите на строку, чтобы открыть просмотр файлов этой категории.",
        format_bytes(bytes)
    ))
}

fn format_elapsed_short(secs: f64) -> String {
    if secs <= 0.05 {
        return "0.0 с".to_owned();
    }
    if secs < 60.0 {
        return format!("{secs:.1} с");
    }
    let total = secs.round() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

/// Renders the 4x2 `СВОДКА ОПЕРАЦИИ` card grid. Returns `(errors_clicked, [card_rects; 8])`.
pub fn draw_metrics_grid(
    ui: &mut egui::Ui,
    result: &SortResult,
    _eta_text: &str,
) -> (bool, [Rect; 8]) {
    let mut errors_clicked = false;
    let mut card_rects = [Rect::NOTHING; 8];

    let dup_sub = if result.duplicates_size_bytes > 0 {
        format!("весят {}", format_bytes(result.duplicates_size_bytes))
    } else {
        "100% копии".to_owned()
    };
    let rem_sub = if result.duplicates_removed > 0 {
        if result.space_saved_bytes > 0 {
            format!("освобождено {}", format_bytes(result.space_saved_bytes))
        } else {
            "очищено".to_owned()
        }
    } else if result.duplicates_found > 0 {
        format!("ждут очистки: {}", result.duplicates_found)
    } else {
        "копий нет".to_owned()
    };
    let sorted_sub = if result.files_skipped > 0 {
        format!("пропущено: {}", result.files_skipped)
    } else {
        "по годам и типам".to_owned()
    };
    let err_col = if result.errors_count > 0 {
        C::LED_HOT
    } else {
        C::LED_GREEN
    };
    let err_sub = if result.errors_count > 0 {
        "нажмите -> показать в журнале".to_owned()
    } else {
        "всё чисто".to_owned()
    };

    let cards: [(&str, String, Color32, String); 8] = [
        (
            "НАЙДЕНО",
            format!("{}", result.total_files),
            C::TXT_GOLD,
            "НАЙДЕНО ФАЙЛОВ\nОбщее количество файлов, найденных при описи или анализе выбранных папок."
                .to_owned(),
        ),
        (
            "ОБЪЁМ",
            if result.total_size_bytes == 0 {
                "0 Б".to_owned()
            } else {
                format_bytes(result.total_size_bytes)
            },
            C::LED_TEAL,
            "ОБЩИЙ ОБЪЁМ\nСуммарный вес всех найденных файлов — помогает оценить, хватит ли места на диске."
                .to_owned(),
        ),
        (
            "ДУБЛИКАТЫ",
            format!("{}", result.duplicates_found),
            C::LED_AMBER,
            format!(
                "НАЙДЕНО ДУБЛИКАТОВ ({dup_sub})\nКоличество 100% одинаковых копий файлов, которые можно безопасно убрать."
            ),
        ),
        (
            "УДАЛЕНО",
            format!("{}", result.duplicates_removed),
            C::LED_PURPLE,
            format!(
                "УДАЛЕНО ДУБЛИКАТОВ ({rem_sub})\nСколько лишних копий уже убрано (в Корзину или Карантин) и сколько места освободилось."
            ),
        ),
        (
            "УЛОЖЕНО",
            format!("{}", result.files_moved),
            C::LED_LIME,
            format!(
                "ОТСОРТИРОВАНО ({sorted_sub})\nСколько файлов уже разложено по папкам (по годам, месяцам, «Проверить дату» и «Битые файлы»)."
            ),
        ),
        (
            "СКОРОСТЬ",
            format!("{:.1} МБ/с", result.average_speed_mb_per_sec.max(0.0)),
            C::LED_GREEN,
            "СРЕДНЯЯ СКОРОСТЬ\nРеальная скорость чтения, проверки и переноса файлов на ваших дисках."
                .to_owned(),
        ),
        (
            "ВРЕМЯ",
            format_elapsed_short(result.duration_seconds),
            C::TXT_CREAM,
            "ЗАТРАЧЕНО ВРЕМЕНИ\nСколько времени заняло выполнение последнего сканирования, проверки, отсева или сортировки."
                .to_owned(),
        ),
        (
            "ОШИБКИ",
            format!("{}", result.errors_count),
            err_col,
            format!(
                "ОШИБОК ({err_sub})\nКоличество ошибок доступа (например, занятый файл). Нажмите, чтобы отфильтровать ошибки в журнале."
            ),
        ),
    ];

    let avail_w = ui.available_width().max(560.0);
    let gap = 5.0_f32;
    let card_w = ((avail_w - gap * 7.0) / 8.0).max(64.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (idx, (title, val, accent, tip)) in cards.iter().enumerate() {
            let is_err_card = idx == 7;
            let sense = if is_err_card {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            };
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(card_w, 38.0), sense);
            let p = ui.painter();
            let hov = resp.hovered();
            p.rect_filled(
                rect,
                CornerRadius::same(4),
                if hov && is_err_card {
                    Color32::from_rgb(0x28, 0x13, 0x09)
                } else {
                    C::BG_ABYSS
                },
            );
            // Left colored indicator stripe
            p.rect_filled(
                Rect::from_min_size(
                    rect.min + Vec2::new(1.0, 2.0),
                    Vec2::new(3.0, rect.height() - 4.0),
                ),
                CornerRadius::same(2),
                *accent,
            );
            p.rect_stroke(
                rect,
                CornerRadius::same(4),
                Stroke::new(
                    if is_err_card && result.errors_count > 0 {
                        1.2_f32
                    } else {
                        0.9_f32
                    },
                    if hov && is_err_card {
                        C::BR_SHINE
                    } else if is_err_card && result.errors_count > 0 {
                        C::LED_HOT
                    } else {
                        C::BR_DARK
                    },
                ),
                egui::StrokeKind::Inside,
            );

            p.text(
                Pos2::new(rect.left() + 8.0, rect.top() + 10.0),
                egui::Align2::LEFT_CENTER,
                *title,
                FontId::proportional(9.0),
                C::TXT_DIM,
            );
            p.text(
                Pos2::new(rect.left() + 8.0, rect.top() + 26.0),
                egui::Align2::LEFT_CENTER,
                val,
                FontId::monospace(13.5),
                *accent,
            );

            card_rects[idx] = rect;
            if resp.on_hover_text(tip.as_str()).clicked() && is_err_card {
                errors_clicked = true;
            }
        }
    });

    (errors_clicked, card_rects)
}

/// Renders rich storage bunker cards (`БУНКЕРЫ ХРАНЕНИЯ`, 48px tall) with left status stripe,
/// 4 slotted corner rivets, 10-segment bar gauge, and used/total/free/% breakdown (`main_window.png`).
pub fn draw_disks_list(ui: &mut egui::Ui, hw: &HardwareInfo) -> Option<String> {
    let mut selected_mount = None;
    if hw.disks.is_empty() {
        ui.label(egui::RichText::new("Нет данных о томах...").size(10.5).color(C::TXT_DIM));
        return None;
    }

    for disk in &hw.disks {
        let width = ui.available_width().max(120.0);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 52.0), egui::Sense::click());
        let painter = ui.painter();

        let status_col = if disk.used_percent > 90.0 {
            C::LED_HOT
        } else if disk.used_percent > 75.0 {
            C::LED_AMBER
        } else {
            C::LED_GREEN
        };

        draw_vertical_gradient(
            painter,
            rect,
            if resp.hovered() { Color32::from_rgb(0x3a, 0x1d, 0x0b) } else { Color32::from_rgb(0x28, 0x14, 0x07) },
            Color32::from_rgb(0x16, 0x0a, 0x03),
        );
        // 4px left status stripe
        painter.rect_filled(
            Rect::from_min_size(rect.min + Vec2::new(1.0, 2.0), Vec2::new(4.0, rect.height() - 4.0)),
            CornerRadius::same(2),
            status_col,
        );
        painter.rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(if resp.hovered() { 1.3 } else { 1.0_f32 }, if resp.hovered() { C::BR_BASE } else { C::BR_MID }),
            egui::StrokeKind::Inside,
        );
        for pos in [
            Pos2::new(rect.left() + 8.0, rect.top() + 5.0),
            Pos2::new(rect.right() - 5.0, rect.top() + 5.0),
            Pos2::new(rect.left() + 8.0, rect.bottom() - 5.0),
            Pos2::new(rect.right() - 5.0, rect.bottom() - 5.0),
        ] {
            draw_slotted_screw(painter, pos, 1.3);
        }

        let label = if disk.label.is_empty() { "Без метки" } else { disk.label.as_str() };
        let star = if disk.mount_point.to_ascii_lowercase().starts_with('c') { " ★" } else { "" };
        let drive_prefix = disk.mount_point.trim_end_matches(['\\', '/']);
        painter.text(
            Pos2::new(rect.left() + 12.0, rect.top() + 12.0),
            egui::Align2::LEFT_CENTER,
            format!("{drive_prefix} {label}{star}"),
            FontId::proportional(12.5),
            C::TXT_GOLD,
        );
        painter.text(
            Pos2::new(rect.right() - 12.0, rect.top() + 12.0),
            egui::Align2::RIGHT_CENTER,
            format!("[{}]", disk.disk_kind),
            FontId::monospace(11.0),
            C::TXT_DIM,
        );

        // 10-segment gauge bar
        let bar = Rect::from_min_size(
            Pos2::new(rect.left() + 10.0, rect.top() + 22.0),
            Vec2::new((rect.width() - 22.0).max(20.0), 8.0),
        );
        painter.rect_filled(bar, 2.0, C::BG_ABYSS);
        let fill_w = bar.width() * (disk.used_percent / 100.0).clamp(0.02, 1.0);
        painter.rect_filled(Rect::from_min_size(bar.min + Vec2::splat(1.0), Vec2::new((fill_w - 2.0).max(2.0), 6.0)), 1.5, status_col);
        for s in 1..10 {
            let sx = bar.left() + bar.width() * (s as f32 / 10.0);
            painter.line_segment([Pos2::new(sx, bar.top()), Pos2::new(sx, bar.bottom())], Stroke::new(1.0_f32, C::BG_ABYSS));
        }
        painter.rect_stroke(bar, 2.0, Stroke::new(0.8_f32, C::BR_DARK), egui::StrokeKind::Inside);

        // Bottom line: used / total · Своб. free ГБ + pct%
        painter.text(
            Pos2::new(rect.left() + 10.0, rect.bottom() - 9.0),
            egui::Align2::LEFT_CENTER,
            format!("{:.0} / {:.0} ГБ · Своб. {:.0} ГБ", disk.used_gb, disk.total_gb, disk.free_gb),
            FontId::monospace(10.5),
            C::TXT_CREAM,
        );
        painter.text(
            Pos2::new(rect.right() - 12.0, rect.bottom() - 9.0),
            egui::Align2::RIGHT_CENTER,
            format!("{:.0}%", disk.used_percent),
            FontId::monospace(11.5),
            status_col,
        );

        if resp.clicked() {
            selected_mount = Some(disk.mount_point.clone());
        }
        let _ = resp.on_hover_text(format!(
            "Накопитель {drive_prefix} ({label}) · Тип: {} ({})\nСвободно: {:.1} ГБ из {:.1} ГБ (занято {:.0}%)\nНажмите на карточку, чтобы выбрать весь этот диск в «1. ОТКУДА БРАТЬ ФАЙЛЫ».",
            disk.disk_kind, disk.fs_type, disk.free_gb, disk.total_gb, disk.used_percent
        ));
        ui.add_space(3.0);
    }
    selected_mount
}

/// Renders balanced, full-width engineer logbook cards (`ЗАМЕТКИ ИНЖЕНЕРА`).
pub fn draw_optimizer_tips(ui: &mut egui::Ui, hw: &HardwareInfo, stats: &CategoryStatsMap) {
    let mut entries: Vec<(&str, Color32, String)> = Vec::new();
    entries.push((
        "[✓ КАЛИБРОВКА]",
        C::LED_GREEN,
        format!(
            "Потоков: {} · Буфер: {} КБ · BLAKE3 + SQLite WAL",
            hw.recommended_threads, hw.recommended_buffer_kb
        ),
    ));

    let ram_free_gb = (hw.ram_total_gb - hw.ram_used_gb).max(0.0);
    let (ram_badge, ram_col) = if hw.ram_used_percent > 85.0 {
        ("[⚠ НАГРУЗКА]", C::LED_AMBER)
    } else {
        ("[✓ РЕСУРСЫ]", C::LED_TEAL)
    };
    entries.push((
        ram_badge,
        ram_col,
        format!(
            "CPU: {:.0}% · Свободно RAM: {:.1} из {:.1} ГБ",
            hw.cpu_usage_percent, ram_free_gb, hw.ram_total_gb
        ),
    ));

    if let Some(low_disk) = hw.disks.iter().find(|d| d.used_percent > 80.0 && d.total_gb > 1.0) {
        entries.push((
            "[⚠ РЕЗЕРВ <20%]",
            C::LED_AMBER,
            format!(
                "Том {}: свободно {:.1} ГБ — включится пакетный режим.",
                low_disk.mount_point.trim_end_matches(['\\', '/']),
                low_disk.free_gb
            ),
        ));
    } else if let Some(main_disk) = hw.disks.first() {
        entries.push((
            "[✓ БУНКЕР]",
            C::LED_GREEN,
            format!(
                "Том {} в норме: свободно {:.1} из {:.1} ГБ.",
                main_disk.mount_point.trim_end_matches(['\\', '/']),
                main_disk.free_gb,
                main_disk.total_gb
            ),
        ));
    }

    if let Some((count, _)) = stats.get(&CategoryId::Other)
        && *count > 50
    {
        entries.push((
            "[? КЛАДЬ]",
            C::LED_AMBER,
            format!("В «Разной клади» {count} файлов — проверьте сигнатуры."),
        ));
    }

    let card_w = ui.available_width().max(160.0);
    egui::Frame::new()
        .fill(C::BG_ABYSS)
        .stroke(Stroke::new(1.0_f32, C::BR_DARK))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width((card_w - 16.0).max(140.0));
            for (idx, (badge, badge_col, msg)) in entries.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("ЗАП-{:02}", idx + 1))
                            .monospace()
                            .size(9.5)
                            .strong()
                            .color(C::BR_BASE),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(*badge)
                                .monospace()
                                .size(9.0)
                                .strong()
                                .color(*badge_col),
                        );
                    });
                });
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(msg)
                            .size(10.0)
                            .color(C::TXT_PARCH),
                    )
                    .wrap(),
                );
                if idx + 1 < entries.len() {
                    ui.add_space(4.0);
                    ui.painter().line_segment(
                        [
                            Pos2::new(ui.min_rect().left(), ui.cursor().top()),
                            Pos2::new(ui.min_rect().right(), ui.cursor().top()),
                        ],
                        Stroke::new(0.7_f32, C::BR_SHADOW),
                    );
                    ui.add_space(4.0);
                }
            }
        });
}

/// Filter state for the center onboard log panel.
#[derive(Debug, Clone)]
pub struct LogFilters {
    pub search: String,
    pub show_error: bool,
    pub show_warning: bool,
    pub show_info: bool,
    pub show_success: bool,
}

impl Default for LogFilters {
    fn default() -> Self {
        Self {
            search: String::new(),
            show_error: true,
            show_warning: true,
            show_info: true,
            show_success: true,
        }
    }
}

impl LogFilters {
    #[must_use]
    pub fn matches(&self, entry: &LogEntry) -> bool {
        let level_ok = match entry.level {
            LogLevel::Error => self.show_error,
            LogLevel::Warning => self.show_warning,
            LogLevel::Info => self.show_info,
            LogLevel::Success => self.show_success,
        };
        if !level_ok {
            return false;
        }
        if self.search.trim().is_empty() {
            return true;
        }
        let needle = self.search.trim().to_lowercase();
        entry.message.to_lowercase().contains(&needle)
    }
}

/// Screen rectangles captured from `draw_log_panel` for Gnome hover-tips & spotlight.
#[derive(Debug, Clone)]
pub struct LogPanelRects {
    pub search_edit: Rect,
    pub error_check: Rect,
    pub warn_check: Rect,
    pub info_check: Rect,
    pub done_check: Rect,
    pub log_panel: Rect,
    pub double_clicked_entry: Option<LogEntry>,
}

/// Renders the onboard log stream (`БОРТОВОЙ ЖУРНАЛ`) with search, bordered LED filter pills,
/// and inner `◆ БОРТОВОЙ ЖУРНАЛ МАШИНЫ` header (`main_window.png`).
pub fn draw_log_panel(ui: &mut egui::Ui, logs: &[LogEntry], filters: &mut LogFilters) -> LogPanelRects {
    let mut search_rect = Rect::NOTHING;
    let mut err_rect = Rect::NOTHING;
    let mut warn_rect = Rect::NOTHING;
    let mut info_rect = Rect::NOTHING;
    let mut done_rect = Rect::NOTHING;
    ui.horizontal(|ui| {
        let pills_w = 296.0_f32;
        let search_w = (ui.available_width() - pills_w - 16.0).max(120.0);
        search_rect = dark_text_edit(
            ui,
            &mut filters.search,
            "Поиск по телеграфным записям...",
            C::TXT_PARCH,
            search_w,
        )
        .rect;
        err_rect = led_checkbox(ui, &mut filters.show_error, "Сбои", C::LED_HOT);
        warn_rect = led_checkbox(ui, &mut filters.show_warning, "Тревоги", C::LED_AMBER);
        info_rect = led_checkbox(ui, &mut filters.show_info, "Депеши", C::LED_GREEN);
        done_rect = led_checkbox(ui, &mut filters.show_success, "Рейс", C::LED_TEAL);
    });

    ui.add_space(4.0);
    let mut double_clicked_entry = None;
    let panel_resp = egui::Frame::new()
        .fill(C::BG_ABYSS)
        .stroke(Stroke::new(1.1_f32, C::BR_MID))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::same(6))
        .show(ui, |ui| {
            // Inner journal header bar matching `◆ БОРТОВОЙ ЖУРНАЛ МАШИНЫ`
            let h_w = ui.available_width().max(120.0);
            let (hrect, _) = ui.allocate_exact_size(Vec2::new(h_w, 20.0), egui::Sense::hover());
            let hp = ui.painter();
            draw_vertical_gradient(hp, hrect, Color32::from_rgb(0x28, 0x16, 0x07), Color32::from_rgb(0x16, 0x0b, 0x03));
            hp.line_segment(
                [hrect.left_bottom(), hrect.right_bottom()],
                Stroke::new(1.0_f32, C::BR_DARK),
            );
            draw_rivet(hp, Pos2::new(hrect.right() - 8.0, hrect.center().y), 1.8);
            hp.text(
                Pos2::new(hrect.left() + 8.0, hrect.center().y),
                egui::Align2::LEFT_CENTER,
                "◆  БОРТОВОЙ ЖУРНАЛ МАШИНЫ",
                FontId::proportional(10.0),
                C::TXT_GOLD,
            );
            ui.add_space(3.0);

            let avail_h = ui.available_height().max(95.0);
            egui::ScrollArea::vertical()
                .max_height(avail_h)
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    let mut shown = 0_usize;
                    for entry in logs.iter().rev().take(250).collect::<Vec<_>>().into_iter().rev() {
                        if !filters.matches(entry) {
                            continue;
                        }
                        shown += 1;
                        let col = match entry.level {
                            LogLevel::Error => C::LED_HOT,
                            LogLevel::Warning => C::LED_AMBER,
                            LogLevel::Info => C::LED_GREEN,
                            LogLevel::Success => C::TXT_GOLD,
                        };
                        let resp = ui.add(
                            egui::Label::new(
                                egui::RichText::new(format!(
                                    "[{}] {}",
                                    entry.timestamp.format("%H:%M:%S"),
                                    entry.message
                                ))
                                .monospace()
                                .size(10.5)
                                .color(col),
                            )
                            .sense(egui::Sense::click()),
                        );
                        if resp.double_clicked() {
                            double_clicked_entry = Some((*entry).clone());
                        }
                    }
                    if shown == 0 {
                        ui.label(
                            egui::RichText::new("Записей, удовлетворяющих фильтру, нет.")
                                .monospace()
                                .size(10.5)
                                .color(C::TXT_DIM),
                        );
                    }
                });
        });
    LogPanelRects {
        search_edit: search_rect,
        error_check: err_rect,
        warn_check: warn_rect,
        info_check: info_rect,
        done_check: done_rect,
        log_panel: panel_resp.response.rect,
        double_clicked_entry,
    }
}

fn led_checkbox(ui: &mut egui::Ui, value: &mut bool, label: &str, color: Color32) -> Rect {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(68.0, 21.0), egui::Sense::click());
    if resp.clicked() {
        *value = !*value;
    }
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        CornerRadius::same(10),
        if *value { Color32::from_rgb(0x1b, 0x0f, 0x05) } else { C::BG_ABYSS },
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(10),
        Stroke::new(0.9_f32, if resp.hovered() { color } else { C::BR_DARK }),
        egui::StrokeKind::Inside,
    );
    draw_led_dot(painter, Pos2::new(rect.left() + 9.0, rect.center().y), 3.6, color, *value);
    painter.text(
        Pos2::new(rect.left() + 17.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(10.0),
        if *value { color } else { C::TXT_DIM },
    );
    rect
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Local;

    #[test]
    fn log_filters_match_cyrillic_case_insensitively() {
        let entry = LogEntry {
            timestamp: Local::now(),
            level: LogLevel::Error,
            message: "ОШИБКА чтения файла Фотографии".to_owned(),
        };
        let mut filters = LogFilters {
            search: "ошибка".to_owned(),
            ..Default::default()
        };
        assert!(filters.matches(&entry));
        filters.search = "фото".to_owned();
        assert!(filters.matches(&entry));
        filters.search = "несуществующий".to_owned();
        assert!(!filters.matches(&entry));
    }
}
