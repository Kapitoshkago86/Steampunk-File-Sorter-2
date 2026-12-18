use crate::presentation::theme::{C, draw_slotted_screw};
use eframe::egui::{self, Color32, CornerRadius, FontId, Pos2, Rect, Stroke, Vec2};

/// Authentic steampunk ivory-dial analog Manometer gauge (`CPU`, `RAM`, `GPU`) matching `main_window.png`:
/// bottom threaded brass fitting + hex nut, cast brass bezel with 6 slotted screws, ivory enamel dial,
/// green/amber/red pressure zone arcs, bold scale numbers (0..100), spade needle with counterweight,
/// sunken digital readout plaque, and convex watch-crystal glare.
pub fn draw_manometer(
    ui: &mut egui::Ui,
    title: &str,
    value_percent: f32,
    unit_text: &str,
    accent: Color32,
    size: f32,
    id_salt: &str,
) -> egui::Response {
    let total_h = if unit_text.is_empty() { size + 12.0 } else { size + 26.0 };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(size, total_h), egui::Sense::click());
    let painter = ui.painter();
    let center = Pos2::new(rect.center().x, rect.top() + size * 0.48);
    let radius = size * 0.43;
    let danger = value_percent >= 85.0;

    // 1. Bottom threaded brass steam fitting + hex union nut
    let pipe_neck = Rect::from_center_size(Pos2::new(center.x, center.y + radius + 5.5), Vec2::new(10.0, 9.0));
    painter.rect_filled(pipe_neck, 1.0, C::CU_MID);
    painter.rect_stroke(pipe_neck, 1.0, Stroke::new(0.8_f32, C::BR_DARK), egui::StrokeKind::Inside);
    let hex_nut = Rect::from_center_size(Pos2::new(center.x, center.y + radius + 3.5), Vec2::new(16.0, 6.0));
    painter.rect_filled(hex_nut, 1.5, C::BR_BASE);
    painter.rect_stroke(hex_nut, 1.5, Stroke::new(0.9_f32, C::BR_DARK), egui::StrokeKind::Inside);

    // 2. Danger aura & cast brass outer bezel + copper inner step ring
    if danger {
        painter.circle_filled(
            center,
            radius + 7.5,
            Color32::from_rgba_unmultiplied(255, 58, 16, 48),
        );
    }
    painter.circle_filled(center + Vec2::new(1.5, 2.0), radius + 5.0, C::BG_ABYSS);
    painter.circle_filled(center, radius + 5.0, C::BR_DARK);
    painter.circle_stroke(
        center,
        radius + 5.0,
        Stroke::new(2.2_f32, if response.hovered() { C::BR_SHINE } else { C::BR_BASE }),
    );
    painter.circle_stroke(center, radius + 1.8, Stroke::new(1.5_f32, C::CU_MID));

    // 6 bezel screws
    for k in 0..6 {
        let ang = (k as f32) * std::f32::consts::FRAC_PI_3 + std::f32::consts::FRAC_PI_6;
        let spos = center + Vec2::angled(ang) * (radius + 3.4);
        draw_slotted_screw(painter, spos, 1.7);
    }

    // 3. Warm ivory enamel dial (`#fbf2d6` inner to `#a88444` rim)
    painter.circle_filled(center, radius - 0.5, Color32::from_rgb(0xa8, 0x84, 0x44));
    painter.circle_filled(center, radius - 3.5, Color32::from_rgb(0xdc, 0xc2, 0x8e));
    painter.circle_filled(center, radius - 7.5, Color32::from_rgb(0xf5, 0xe8, 0xc4));

    // 4. Colored arc zones (`135°` to `405°`, 270° clockwise sweep)
    let start_ang = 135.0_f32.to_radians();
    let sweep = 270.0_f32.to_radians();
    let arc_r = radius * 0.78;
    for seg in 0..30 {
        let f0 = seg as f32 / 30.0;
        let f1 = (seg + 1) as f32 / 30.0;
        let a0 = start_ang + f0 * sweep;
        let a1 = start_ang + f1 * sweep;
        let zone_col = if f0 < 0.60 {
            Color32::from_rgb(0x28, 0x7e, 0x36)
        } else if f0 < 0.80 {
            Color32::from_rgb(0xc8, 0x74, 0x10)
        } else {
            Color32::from_rgb(0xc0, 0x22, 0x12)
        };
        painter.line_segment(
            [center + Vec2::angled(a0) * arc_r, center + Vec2::angled(a1) * arc_r],
            Stroke::new(3.0_f32, Color32::from_rgba_unmultiplied(zone_col.r(), zone_col.g(), zone_col.b(), 185)),
        );
    }

    // 5. Scale ticks & bold numbers (0, 20, 40, 60, 80, 100)
    for i in 0..=20 {
        let frac = (i as f32) / 20.0;
        let ang = start_ang + frac * sweep;
        let dir = Vec2::angled(ang);
        let is_major = i % 4 == 0;
        let inner = radius * if is_major { 0.70 } else { 0.79 };
        let outer = radius * 0.90;
        let tick_col = if frac >= 0.80 {
            Color32::from_rgb(0xb0, 0x18, 0x10)
        } else {
            Color32::from_rgb(0x2a, 0x16, 0x06)
        };
        painter.line_segment(
            [center + dir * inner, center + dir * outer],
            Stroke::new(if is_major { 1.6 } else { 0.8_f32 }, tick_col),
        );
        if is_major {
            let num = (i * 5).to_string();
            let num_pos = center + dir * (radius * 0.54);
            painter.text(
                num_pos,
                egui::Align2::CENTER_CENTER,
                num,
                FontId::proportional((size * 0.082).max(7.5)),
                Color32::from_rgb(0x26, 0x14, 0x06),
            );
        }
    }

    // 6. Dial title (`CPU` / `RAM` / `GPU`) + sunken brass digital readout plaque (`0%`)
    painter.text(
        Pos2::new(center.x, center.y - radius * 0.22),
        egui::Align2::CENTER_CENTER,
        title,
        FontId::proportional((size * 0.086).max(8.0)),
        Color32::from_rgb(0x3a, 0x1e, 0x08),
    );
    let plaque = Rect::from_center_size(
        Pos2::new(center.x, center.y + radius * 0.56),
        Vec2::new(radius * 0.94, 16.0),
    );
    painter.rect_filled(plaque, CornerRadius::same(2), C::BG_ABYSS);
    painter.rect_stroke(plaque, CornerRadius::same(2), Stroke::new(1.0_f32, C::BR_MID), egui::StrokeKind::Inside);
    let readout = format!("{value_percent:.0}%");
    painter.text(
        plaque.center(),
        egui::Align2::CENTER_CENTER,
        readout,
        FontId::monospace(11.0),
        accent,
    );
    if !unit_text.is_empty() {
        let sub_rect = Rect::from_center_size(
            Pos2::new(center.x, rect.bottom() - 9.5),
            Vec2::new(size + 8.0, 17.0),
        );
        painter.rect_filled(sub_rect, CornerRadius::same(3), C::BG_ABYSS);
        painter.rect_stroke(
            sub_rect,
            CornerRadius::same(3),
            Stroke::new(1.0_f32, C::BR_MID),
            egui::StrokeKind::Inside,
        );
        painter.text(
            sub_rect.center(),
            egui::Align2::CENTER_CENTER,
            unit_text,
            FontId::monospace(10.5),
            C::TXT_GOLD,
        );
    }

    // 7. Blued-steel / red spade needle with drop shadow + brass center cap
    let clamped = value_percent.clamp(0.0, 100.0) / 100.0;
    let needle_ang = start_ang + clamped * sweep;
    let dir = Vec2::angled(needle_ang);
    let perp = Vec2::new(-dir.y, dir.x);
    let tip = center + dir * (radius * 0.68);
    let tail = center - dir * (radius * 0.22);

    // Shadow
    painter.line_segment(
        [tail + Vec2::new(1.2, 1.5), tip + Vec2::new(1.2, 1.5)],
        Stroke::new(2.2_f32, Color32::from_rgba_unmultiplied(0, 0, 0, 80)),
    );
    // Needle body & crimson tip
    painter.add(egui::Shape::convex_polygon(
        vec![
            tail + perp * 1.8,
            center + perp * 2.2,
            tip,
            center - perp * 2.2,
            tail - perp * 1.8,
        ],
        Color32::from_rgb(0x1a, 0x26, 0x36),
        Stroke::NONE,
    ));
    painter.line_segment(
        [center + dir * (radius * 0.45), tip],
        Stroke::new(1.8_f32, C::LED_HOT),
    );
    painter.circle_filled(center, 4.8, C::BR_BASE);
    painter.circle_stroke(center, 4.8, Stroke::new(1.0_f32, C::BR_DARK));
    painter.circle_filled(center - Vec2::new(1.0, 1.0), 1.8, C::BR_GLOW);

    // 8. Subtle convex watch-crystal top-left glare crescent
    painter.line_segment(
        [
            center + Vec2::new(-radius * 0.56, -radius * 0.25),
            center + Vec2::new(-radius * 0.18, -radius * 0.60),
        ],
        Stroke::new(2.4_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 55)),
    );

    let _ = id_salt;
    response
}
