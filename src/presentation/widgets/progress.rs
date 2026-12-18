use crate::domain::entities::PipelineStage;
use crate::presentation::theme::{C, draw_led_dot, draw_multi_gradient_v, draw_rivet, draw_vertical_gradient};
use eframe::egui::{self, Color32, CornerRadius, FontId, Pos2, Rect, Stroke, Vec2};

/// Telegraph perforated parchment punch-tape (`TickerTape`) matching `main_window.png`.
pub fn draw_ticker_tape(
    ui: &mut egui::Ui,
    current_text: &str,
    time_secs: f64,
    active: bool,
    animations_enabled: bool,
) -> egui::Response {
    let width = ui.available_width().max(120.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 32.0), egui::Sense::hover());
    let painter = ui.painter();

    // Dark recessed metal slot housing + warm parchment paper strip inside
    painter.rect_filled(rect, CornerRadius::same(3), C::BG_ABYSS);
    let tape_rect = rect.shrink2(Vec2::new(3.0, 2.5));
    draw_multi_gradient_v(
        painter,
        tape_rect,
        &[
            (0.0, Color32::from_rgb(0x88, 0x6a, 0x3c)),
            (0.2, Color32::from_rgb(0xd4, 0xae, 0x70)),
            (0.8, Color32::from_rgb(0xc8, 0x9e, 0x5c)),
            (1.0, Color32::from_rgb(0x78, 0x58, 0x2c)),
        ],
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(3),
        Stroke::new(1.2_f32, C::BR_MID),
        egui::StrokeKind::Inside,
    );

    // Perforated sprocket holes along top and bottom borders
    let hole_speed = if !animations_enabled {
        0.0
    } else if active {
        56.0
    } else {
        14.0
    };
    let scroll = if hole_speed > 0.0 {
        ((time_secs * hole_speed) as f32) % 14.0
    } else {
        0.0
    };
    let mut x = tape_rect.left() + 8.0 - scroll;
    while x < tape_rect.right() - 6.0 {
        if x > tape_rect.left() + 4.0 {
            painter.rect_filled(
                Rect::from_center_size(Pos2::new(x, tape_rect.top() + 3.2), Vec2::new(3.6, 2.8)),
                1.0,
                C::BG_ABYSS,
            );
            painter.rect_filled(
                Rect::from_center_size(Pos2::new(x, tape_rect.bottom() - 3.2), Vec2::new(3.6, 2.8)),
                1.0,
                C::BG_ABYSS,
            );
        }
        x += 14.0;
    }

    let ink_col = Color32::from_rgb(0x1a, 0x0a, 0x02);
    let clip_rect = tape_rect.shrink2(Vec2::new(8.0, 2.0));
    let tape_painter = painter.with_clip_rect(clip_rect);
    let font = FontId::monospace(11.5);
    let galley = tape_painter.layout_no_wrap(current_text.to_owned(), font.clone(), ink_col);
    let text_w = galley.size().x;
    let text_h = galley.size().y;
    let ty = clip_rect.center().y - text_h * 0.5;

    if animations_enabled && (active || text_w > clip_rect.width() - 8.0) {
        let gap = 72.0_f32;
        let cycle = (text_w + gap).max(clip_rect.width());
        let text_speed = if active { 64.0 } else { 28.0 };
        let shift = ((time_secs * text_speed) as f32) % cycle;
        let x1 = clip_rect.left() + 8.0 - shift;
        let x2 = x1 + cycle;

        tape_painter.galley(Pos2::new(x1, ty), galley, ink_col);
        if x2 < clip_rect.right() {
            let galley2 = tape_painter.layout_no_wrap(current_text.to_owned(), font, ink_col);
            tape_painter.galley(Pos2::new(x2, ty), galley2, ink_col);
        }
    } else if text_w <= clip_rect.width() {
        let tx = clip_rect.center().x - text_w * 0.5;
        tape_painter.galley(Pos2::new(tx, ty), galley, ink_col);
    } else {
        tape_painter.galley(Pos2::new(clip_rect.left() + 4.0, ty), galley, ink_col);
    }

    // Brass guide spindles on left and right of punch-tape slot
    for sx in [tape_rect.left() + 3.0, tape_rect.right() - 3.0] {
        let spindle = Rect::from_center_size(Pos2::new(sx, tape_rect.center().y), Vec2::new(4.0, tape_rect.height() - 4.0));
        draw_vertical_gradient(painter, spindle, C::BR_SHINE, C::BR_DARK);
        painter.rect_stroke(spindle, 1.0, Stroke::new(0.7_f32, C::BG_ABYSS), egui::StrokeKind::Inside);
    }

    resp
}

/// Riveted brass status plaque (`НА СТОЯНКЕ`, `СНЯТИЕ ОПИСИ`, etc.).
pub fn draw_status_plaque(ui: &mut egui::Ui, stage: PipelineStage) {
    let text = stage.plaque_text();
    let accent = match stage {
        PipelineStage::Idle => C::TXT_CREAM,
        PipelineStage::Scanning => C::LED_LIME,
        PipelineStage::Verifying => C::LED_TEAL,
        PipelineStage::Deduplicating => C::LED_PURPLE,
        PipelineStage::Sorting => C::BR_SHINE,
        PipelineStage::Undoing => C::LED_TEAL,
        PipelineStage::Paused => C::LED_AMBER,
        PipelineStage::Completed => C::LED_GREEN,
        PipelineStage::Cancelled | PipelineStage::Failed => C::LED_HOT,
    };

    let (rect, _) = ui.allocate_exact_size(Vec2::new(156.0, 22.0), egui::Sense::hover());
    let painter = ui.painter();
    draw_vertical_gradient(
        painter,
        rect,
        Color32::from_rgb(0x22, 0x13, 0x06),
        Color32::from_rgb(0x10, 0x08, 0x03),
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(3),
        Stroke::new(1.2_f32, if stage == PipelineStage::Idle { C::BR_MID } else { accent }),
        egui::StrokeKind::Inside,
    );
    draw_led_dot(
        painter,
        Pos2::new(rect.left() + 12.0, rect.center().y),
        3.2,
        accent,
        stage != PipelineStage::Idle,
    );
    draw_rivet(painter, Pos2::new(rect.right() - 7.0, rect.center().y), 1.8);
    painter.text(
        rect.center() + Vec2::new(4.0, 0.0),
        egui::Align2::CENTER_CENTER,
        text,
        FontId::proportional(10.0),
        accent,
    );
}

/// Glass boiler-tube progress bar (`SteamProgressBar`) with brass end-caps, optical glare,
/// 25/50/75% engraved tick marks, and internal liquid pressure bubbles.
pub fn draw_steam_progress_bar(
    ui: &mut egui::Ui,
    label: &str,
    sublabel: &str,
    fraction: f32,
    fill_color: Color32,
    time_secs: f64,
    active: bool,
) {
    let clamped = fraction.clamp(0.0, 1.0);
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(186.0, 18.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.label(
                    egui::RichText::new(label)
                        .size(10.0)
                        .strong()
                        .color(C::TXT_PARCH),
                );
            },
        );

        let bar_w = (ui.available_width() - 56.0).max(80.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(bar_w, 15.0), egui::Sense::hover());
        let painter = ui.painter();

        // Glass boiler tube recess
        painter.rect_filled(rect, CornerRadius::same(3), C::BG_ABYSS);

        let inner_tube = rect.shrink2(Vec2::new(6.0, 2.0));
        if clamped > 0.005 {
            let fill_rect = Rect::from_min_size(
                inner_tube.min,
                Vec2::new(inner_tube.width() * clamped, inner_tube.height()),
            );
            draw_vertical_gradient(painter, fill_rect, fill_color.linear_multiply(1.25), fill_color.linear_multiply(0.65));

            // Glowing pressure front cap at leading edge
            painter.line_segment(
                [fill_rect.right_top(), fill_rect.right_bottom()],
                Stroke::new(1.6_f32, Color32::from_rgba_unmultiplied(255, 250, 220, 180)),
            );

            // Pressure bubbles & flow shimmer inside active tube
            if active {
                let offset = ((time_secs * 60.0) as f32) % 24.0;
                let mut sx = fill_rect.left() + offset;
                while sx < fill_rect.right() - 6.0 {
                    painter.line_segment(
                        [Pos2::new(sx, fill_rect.bottom()), Pos2::new(sx + 6.0, fill_rect.top())],
                        Stroke::new(2.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 45)),
                    );
                    painter.circle_filled(
                        Pos2::new(sx + 2.0, fill_rect.center().y),
                        1.6,
                        Color32::from_rgba_unmultiplied(255, 255, 240, 90),
                    );
                    sx += 24.0;
                }
            }
        }

        // Top & bottom glass glare + 25/50/75% scale ticks
        painter.line_segment(
            [
                Pos2::new(inner_tube.left() + 2.0, inner_tube.top() + 1.5),
                Pos2::new(inner_tube.right() - 2.0, inner_tube.top() + 1.5),
            ],
            Stroke::new(1.1_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 42)),
        );
        painter.line_segment(
            [
                Pos2::new(inner_tube.left() + 2.0, inner_tube.bottom() - 1.5),
                Pos2::new(inner_tube.right() - 2.0, inner_tube.bottom() - 1.5),
            ],
            Stroke::new(0.8_f32, Color32::from_rgba_unmultiplied(160, 210, 220, 22)),
        );
        for q in [0.25_f32, 0.50, 0.75] {
            let qx = inner_tube.left() + inner_tube.width() * q;
            painter.line_segment(
                [Pos2::new(qx, rect.top() + 1.0), Pos2::new(qx, rect.top() + 5.0)],
                Stroke::new(0.9_f32, C::BR_MID),
            );
        }

        painter.rect_stroke(
            rect,
            CornerRadius::same(3),
            Stroke::new(1.1_f32, C::BR_MID),
            egui::StrokeKind::Inside,
        );

        // Cast-brass end caps on left & right of tube
        for cap_x in [rect.left(), rect.right() - 6.0] {
            let cap = Rect::from_min_size(Pos2::new(cap_x, rect.top() - 1.0), Vec2::new(6.0, rect.height() + 2.0));
            draw_vertical_gradient(painter, cap, C::BR_SHINE, C::BR_DARK);
            painter.rect_stroke(cap, 1.5, Stroke::new(0.8_f32, C::BR_DARK), egui::StrokeKind::Inside);
        }

        let pct_text = if clamped >= 1.0 {
            "100%".to_owned()
        } else if clamped <= 0.0 {
            "0%".to_owned()
        } else {
            format!("{:.2}%", (clamped * 100.0).min(99.99))
        };
        ui.label(
            egui::RichText::new(pct_text)
                .monospace()
                .size(11.5)
                .color(fill_color),
        );
    });

    let detail = if sublabel.trim().is_empty() { "--" } else { sublabel };
    ui.label(
        egui::RichText::new(format!("               {detail}"))
            .monospace()
            .size(10.0)
            .color(C::TXT_FADED),
    );
}
