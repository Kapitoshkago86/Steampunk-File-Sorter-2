use crate::presentation::theme::{C, draw_rivet, draw_slotted_screw, draw_victorian_corners};
use chrono::{DateTime, Datelike, Local, Timelike};
use eframe::egui::{
    self, Color32, CornerRadius, FontId, Mesh, Pos2, Rect, Shape, Stroke, Vec2,
    epaint::{PathShape, Vertex},
};
use std::f32::consts::PI;

/// Draws `ХОД РЕЙСА` matching `steampunk_percent_widget.py` + `steampunk_digital_clock.py` 1:1.
pub fn draw_progress_instrument(
    ui: &mut egui::Ui,
    frac: f32,
    is_complete: bool,
    width: f32,
    height: f32,
) -> Rect {
    let val: u32 = if is_complete {
        100
    } else {
        (frac.clamp(0.0, 1.0) * 100.0).round() as u32
    };
    let val_col = if val >= 100 {
        C::LED_GREEN
    } else if val >= 50 {
        C::BR_SHINE
    } else if val > 0 {
        C::LED_AMBER
    } else {
        Color32::from_rgb(0x9a, 0x72, 0x34)
    };

    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
    let p = ui.painter();
    draw_steampunk_instrument_panel(p, rect, "ХОД РЕЙСА", val_col);

    // 1. Upper water-glass steam pressure tube (`Rect(18, 23, w - 36, 13)`)
    let cap_w = 5.5_f32;
    let tube = Rect::from_min_size(
        Pos2::new(rect.left() + 18.0, rect.top() + 23.0),
        Vec2::new((width - 36.0).max(20.0), 13.0),
    );
    fill_rrect_gradient_v(
        p,
        tube,
        3.0,
        &[
            (0.0, Color32::from_rgb(0x06, 0x04, 0x02)),
            (0.5, Color32::from_rgb(0x15, 0x0b, 0x04)),
            (1.0, Color32::from_rgb(0x08, 0x05, 0x02)),
        ],
    );
    p.rect_stroke(
        tube,
        CornerRadius::same(3),
        Stroke::new(1.0_f32, Color32::from_rgb(0x5a, 0x3a, 0x12)),
        egui::StrokeKind::Middle,
    );

    if val > 0 {
        let fill_w = ((tube.width() - 2.0) * (val as f32 / 100.0)).max(4.0);
        let fill_rect = Rect::from_min_size(
            Pos2::new(tube.left() + 1.0, tube.top() + 1.5),
            Vec2::new(fill_w, tube.height() - 3.0),
        );
        fill_rrect_gradient_v(
            p,
            fill_rect,
            2.0,
            &[
                (0.00, lighten(val_col, 1.45)),
                (0.45, val_col),
                (1.00, darken(val_col, 0.65)),
            ],
        );
    }

    // Engraved 25% / 50% / 75% ticks & glass glare strip
    let tick_col = Color32::from_rgba_unmultiplied(225, 180, 96, 85);
    for frac_t in [0.25_f32, 0.50, 0.75] {
        let tx = tube.left() + tube.width() * frac_t;
        p.line_segment(
            [Pos2::new(tx, tube.top() + 1.5), Pos2::new(tx, tube.top() + 5.0)],
            Stroke::new(0.85_f32, tick_col),
        );
        p.line_segment(
            [Pos2::new(tx, tube.bottom() - 5.0), Pos2::new(tx, tube.bottom() - 1.5)],
            Stroke::new(0.85_f32, tick_col),
        );
    }
    p.rect_filled(
        Rect::from_min_size(
            Pos2::new(tube.left() + 2.0, tube.top() + 1.5),
            Vec2::new((tube.width() - 4.0).max(2.0), 3.2),
        ),
        CornerRadius::same(2),
        Color32::from_rgba_unmultiplied(255, 245, 220, 42),
    );

    // Two brass end-caps flanking the water tube
    for cx in [tube.left() - cap_w + 1.0, tube.right() - 1.0] {
        let cap_r = Rect::from_min_size(
            Pos2::new(cx, tube.top() - 1.0),
            Vec2::new(cap_w, tube.height() + 2.0),
        );
        fill_rrect_gradient_v(
            p,
            cap_r,
            1.8,
            &[
                (0.00, Color32::from_rgb(0x2a, 0x16, 0x05)),
                (0.35, Color32::from_rgb(0xef, 0xc8, 0x62)),
                (1.00, Color32::from_rgb(0x3a, 0x20, 0x08)),
            ],
        );
        p.rect_stroke(
            cap_r,
            CornerRadius::same(2),
            Stroke::new(0.8_f32, Color32::from_rgb(0x18, 0x0b, 0x02)),
            egui::StrokeKind::Middle,
        );
    }

    // 2. Pilot lamp + beveled 7-segment display (`Rect(34, 41.5, w - 48, 30)`)
    let lamp_x = rect.left() + 22.0;
    draw_pilot_lamp(
        p,
        Pos2::new(lamp_x, rect.top() + 56.5),
        4.3,
        if val >= 100 { C::LED_GREEN } else { C::LED_AMBER },
        val > 0,
    );
    let win_left = lamp_x + 12.0;
    let win_rect = Rect::from_min_size(
        Pos2::new(win_left, rect.top() + 41.5),
        Vec2::new((width - 34.0 - 14.0).max(50.0), 30.0),
    );
    draw_digital_window(p, win_rect, val_col);
    let txt = format!("{val:>3}%");
    draw_seven_segment_string(p, win_rect, &txt, val_col, true);
    draw_glass_sheen(p, win_rect);
    rect
}

/// Draws `ДО СТАНЦИИ` matching `steampunk_eta_widget.py` + `steampunk_digital_clock.py` 1:1.
pub fn draw_eta_instrument(ui: &mut egui::Ui, eta_seconds: Option<u64>, width: f32, height: f32) -> Rect {
    let sec = eta_seconds.unwrap_or(0);
    let active = sec > 0;
    let accent = if active {
        C::LED_AMBER
    } else {
        Color32::from_rgb(0x9a, 0x72, 0x34)
    };
    let text = if !active {
        "--:--:--".to_owned()
    } else {
        let capped = sec.min(99 * 3600 + 59 * 60 + 59);
        format!("{:02}:{:02}:{:02}", capped / 3600, (capped % 3600) / 60, capped % 60)
    };

    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
    let p = ui.painter();
    draw_steampunk_instrument_panel(p, rect, "ДО СТАНЦИИ", accent);

    draw_pilot_lamp(p, Pos2::new(rect.left() + 21.0, rect.top() + 41.0), 4.2, C::LED_AMBER, active);

    let clock_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 33.0, rect.top() + 23.0),
        Vec2::new((width - 47.0).max(90.0), 36.0),
    );
    draw_digital_window(p, clock_rect, accent);
    draw_seven_segment_string(p, clock_rect, &text, accent, true);
    draw_glass_sheen(p, clock_rect);

    p.text(
        Pos2::new(clock_rect.center().x, rect.top() + 67.5),
        egui::Align2::CENTER_CENTER,
        "ЧАС   ·   МИН   ·   СЕК",
        FontId::monospace(8.5),
        if active {
            Color32::from_rgb(0xb8, 0x8e, 0x46)
        } else {
            Color32::from_rgb(0x78, 0x5a, 0x2c)
        },
    );
    rect
}

/// Draws `ХРОНОМЕТР` matching `steampunk_datetime_widget.py` + `steampunk_digital_clock.py` 1:1.
pub fn draw_chronometer_instrument(
    ui: &mut egui::Ui,
    now: &DateTime<Local>,
    width: f32,
    height: f32,
) -> Rect {
    let time_str = now.format("%H:%M:%S").to_string();
    let day = format!("{:02}", now.day());
    let month = format!("{:02}", now.month());
    let year = format!("{:04}", now.year());
    let second = now.second();
    let clock_col = Color32::from_rgb(0xff, 0xbe, 0x3b);
    let pulse_on = second.is_multiple_of(2);

    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
    let p = ui.painter();
    draw_steampunk_instrument_panel(p, rect, "ХРОНОМЕТР", C::BR_SHINE);

    // Blinking emerald-teal live pilot lamp
    draw_pilot_lamp(p, Pos2::new(rect.left() + 21.0, rect.top() + 40.0), 4.0, C::LED_TEAL, pulse_on);

    let clock_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 33.0, rect.top() + 22.5),
        Vec2::new((width - 47.0).max(90.0), 34.0),
    );
    draw_digital_window(p, clock_rect, clock_col);
    draw_seven_segment_string(p, clock_rect, &time_str, clock_col, pulse_on);
    draw_glass_sheen(p, clock_rect);

    // Bottom unified mechanical drum calendar (`ДД | ММ | ГГГГ`)
    let cal_rect = Rect::from_min_size(
        Pos2::new(clock_rect.left(), rect.top() + 59.5),
        Vec2::new(clock_rect.width(), 14.5),
    );
    fill_rrect_gradient_v(
        p,
        cal_rect,
        3.0,
        &[
            (0.0, Color32::from_rgb(0x0d, 0x07, 0x03)),
            (0.5, Color32::from_rgb(0x18, 0x0e, 0x06)),
            (1.0, Color32::from_rgb(0x0b, 0x06, 0x02)),
        ],
    );
    p.rect_stroke(
        cal_rect,
        CornerRadius::same(3),
        Stroke::new(0.9_f32, Color32::from_rgb(0x78, 0x52, 0x1a)),
        egui::StrokeKind::Middle,
    );

    let mut cur_x = cal_rect.left();
    for (idx, (val, share)) in [(day.as_str(), 0.25_f32), (month.as_str(), 0.25), (year.as_str(), 0.50)].into_iter().enumerate() {
        let cw = cal_rect.width() * share;
        if idx > 0 {
            p.line_segment(
                [Pos2::new(cur_x, cal_rect.top() + 2.0), Pos2::new(cur_x, cal_rect.bottom() - 2.0)],
                Stroke::new(0.9_f32, Color32::from_rgb(0x6d, 0x49, 0x16)),
            );
        }
        let center = Pos2::new(cur_x + cw * 0.5, cal_rect.center().y);
        p.text(
            center + Vec2::new(0.6, 0.6),
            egui::Align2::CENTER_CENTER,
            val,
            FontId::monospace(10.0),
            Color32::from_rgba_unmultiplied(0, 0, 0, 175),
        );
        p.text(
            center,
            egui::Align2::CENTER_CENTER,
            val,
            FontId::monospace(10.0),
            Color32::from_rgb(0xeb, 0xd0, 0x8a),
        );
        cur_x += cw;
    }
    rect
}

fn draw_steampunk_instrument_panel(p: &egui::Painter, rect: Rect, title: &str, accent: Color32) {
    let outer = rect.shrink(1.0);
    fill_rrect_gradient_v(
        p,
        outer,
        6.0,
        &[
            (0.00, Color32::from_rgb(0x22, 0x13, 0x07)),
            (0.35, Color32::from_rgb(0x17, 0x0c, 0x04)),
            (0.80, Color32::from_rgb(0x12, 0x09, 0x03)),
            (1.00, Color32::from_rgb(0x0a, 0x05, 0x01)),
        ],
    );

    // Subtle brushed-metal lines & top ambient glow
    let tex_col = Color32::from_rgba_unmultiplied(215, 160, 72, 10);
    let mut y = outer.top() + 4.0;
    while y < outer.bottom() - 2.0 {
        p.line_segment(
            [Pos2::new(outer.left() + 3.0, y), Pos2::new(outer.right() - 3.0, y)],
            Stroke::new(0.6_f32, tex_col),
        );
        y += 4.0;
    }
    fill_rrect_gradient_v(
        p,
        Rect::from_min_size(outer.min, Vec2::new(outer.width(), 22.0_f32.min(outer.height()))),
        5.0,
        &[
            (0.0, Color32::from_rgba_unmultiplied(255, 204, 105, 28)),
            (1.0, Color32::from_rgba_unmultiplied(0, 0, 0, 0)),
        ],
    );

    // Outer beveled metallic brass border
    p.rect_stroke(
        outer,
        CornerRadius::same(6),
        Stroke::new(1.8_f32, Color32::from_rgb(0xa4, 0x6e, 0x20)),
        egui::StrokeKind::Middle,
    );
    p.line_segment(
        [outer.left_top() + Vec2::new(6.0, 0.5), outer.right_top() + Vec2::new(-6.0, 0.5)],
        Stroke::new(1.4_f32, Color32::from_rgb(0xe0, 0xac, 0x48)),
    );

    // Inner accent frame & Victorian corners
    let inner = rect.shrink(3.5);
    p.rect_stroke(
        inner,
        CornerRadius::same(4),
        Stroke::new(0.9_f32, Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 110)),
        egui::StrokeKind::Middle,
    );
    draw_victorian_corners(p, inner, accent);

    // Riveted header plaque (`Rect(18, 3.5, w - 36, 15.5)`)
    let plate = Rect::from_min_size(
        Pos2::new(rect.left() + 18.0, rect.top() + 3.5),
        Vec2::new((rect.width() - 36.0).max(20.0), 15.5),
    );
    fill_rrect_gradient_v(
        p,
        plate,
        3.0,
        &[
            (0.00, Color32::from_rgb(0x36, 0x1f, 0x0a)),
            (0.45, Color32::from_rgb(0x24, 0x13, 0x05)),
            (1.00, Color32::from_rgb(0x14, 0x0a, 0x02)),
        ],
    );
    p.rect_stroke(
        plate,
        CornerRadius::same(3),
        Stroke::new(0.85_f32, Color32::from_rgb(0x8c, 0x5e, 0x1c)),
        egui::StrokeKind::Middle,
    );
    draw_rivet(p, Pos2::new(plate.left() + 5.5, plate.center().y), 1.7);
    draw_rivet(p, Pos2::new(plate.right() - 5.5, plate.center().y), 1.7);

    p.text(
        plate.center() + Vec2::new(0.7, 0.8),
        egui::Align2::CENTER_CENTER,
        title,
        FontId::proportional(10.0),
        Color32::from_rgba_unmultiplied(0, 0, 0, 175),
    );
    p.text(
        plate.center(),
        egui::Align2::CENTER_CENTER,
        title,
        FontId::proportional(10.0),
        C::TXT_GOLD,
    );

    // 4 Corner slotted screws
    for pos in [
        Pos2::new(rect.left() + 8.5, rect.top() + 8.5),
        Pos2::new(rect.right() - 8.5, rect.top() + 8.5),
        Pos2::new(rect.left() + 8.5, rect.bottom() - 8.5),
        Pos2::new(rect.right() - 8.5, rect.bottom() - 8.5),
    ] {
        draw_slotted_screw(p, pos, 2.3);
    }
}

fn draw_digital_window(p: &egui::Painter, rect: Rect, accent: Color32) {
    let bezel = rect.expand(1.5);
    fill_rrect_gradient_v(
        p,
        bezel,
        4.5,
        &[
            (0.0, Color32::from_rgb(0x3a, 0x1e, 0x08)),
            (0.5, Color32::from_rgb(0x9a, 0x65, 0x22)),
            (1.0, Color32::from_rgb(0xe0, 0xaa, 0x46)),
        ],
    );
    p.rect_stroke(
        bezel,
        CornerRadius::same(4),
        Stroke::new(0.9_f32, Color32::from_rgb(0x1a, 0x0c, 0x03)),
        egui::StrokeKind::Middle,
    );

    fill_rrect_gradient_v(
        p,
        rect,
        3.2,
        &[
            (0.00, Color32::from_rgb(0x06, 0x04, 0x02)),
            (0.45, Color32::from_rgb(0x10, 0x09, 0x04)),
            (1.00, Color32::from_rgb(0x09, 0x05, 0x02)),
        ],
    );
    p.rect_stroke(
        rect,
        CornerRadius::same(3),
        Stroke::new(0.8_f32, Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 85)),
        egui::StrokeKind::Middle,
    );

    // Top inner bezel drop-shadow + faint bronze scanlines
    fill_rrect_gradient_v(
        p,
        Rect::from_min_size(rect.min + Vec2::splat(0.8), Vec2::new((rect.width() - 1.6).max(2.0), 7.0)),
        2.0,
        &[
            (0.0, Color32::from_rgba_unmultiplied(0, 0, 0, 170)),
            (1.0, Color32::from_rgba_unmultiplied(0, 0, 0, 0)),
        ],
    );
    let grid_col = Color32::from_rgba_unmultiplied(180, 120, 42, 14);
    let mut y = rect.top() + 3.0;
    while y < rect.bottom() - 2.0 {
        p.line_segment(
            [Pos2::new(rect.left() + 1.0, y), Pos2::new(rect.right() - 1.0, y)],
            Stroke::new(0.6_f32, grid_col),
        );
        y += 3.0;
    }
}

fn draw_glass_sheen(p: &egui::Painter, rect: Rect) {
    let sheen_rect = Rect::from_min_size(
        rect.min + Vec2::new(1.0, 1.0),
        Vec2::new((rect.width() - 2.0).max(1.0), (rect.height() * 0.44).max(1.0)),
    );
    fill_rrect_gradient_v(
        p,
        sheen_rect,
        2.5,
        &[
            (0.00, Color32::from_rgba_unmultiplied(255, 244, 214, 34)),
            (0.55, Color32::from_rgba_unmultiplied(255, 240, 200, 10)),
            (1.00, Color32::from_rgba_unmultiplied(255, 240, 200, 0)),
        ],
    );
}

fn draw_pilot_lamp(p: &egui::Painter, center: Pos2, r: f32, color: Color32, lit: bool) {
    fill_radial_circle(
        p,
        center - Vec2::splat(r * 0.15),
        r + 1.4,
        &[
            (0.0, Color32::from_rgb(0xf4, 0xd0, 0x6a)),
            (0.6, Color32::from_rgb(0x8e, 0x5e, 0x18)),
            (1.0, Color32::from_rgb(0x2a, 0x16, 0x04)),
        ],
    );
    p.circle_stroke(center, r + 1.4, Stroke::new(0.7_f32, Color32::from_rgb(0x14, 0x09, 0x02)));

    if lit {
        fill_radial_circle(
            p,
            center,
            r * 2.4,
            &[
                (0.0, Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 95)),
                (1.0, Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 0)),
            ],
        );
        fill_radial_circle(
            p,
            center - Vec2::splat(r * 0.2),
            r,
            &[
                (0.0, Color32::from_rgb(0xff, 0xf7, 0xdc)),
                (0.45, lighten(color, 1.2)),
                (1.0, darken(color, 0.67)),
            ],
        );
    } else {
        fill_radial_circle(
            p,
            center - Vec2::splat(r * 0.2),
            r,
            &[
                (0.0, Color32::from_rgb(0x4d, 0x33, 0x18)),
                (1.0, Color32::from_rgb(0x18, 0x0d, 0x04)),
            ],
        );
    }
    p.circle_stroke(center, r, Stroke::new(0.6_f32, Color32::from_rgb(0x1d, 0x0d, 0x04)));
}

fn draw_seven_segment_string(
    p: &egui::Painter,
    rect: Rect,
    text: &str,
    active_color: Color32,
    colon_bright: bool,
) {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() || rect.height() < 10.0 || rect.width() < 16.0 {
        return;
    }

    let weights: Vec<f32> = chars
        .iter()
        .map(|&ch| if ch == ':' { 0.36 } else if ch == '%' { 0.92 } else { 1.0 })
        .collect();
    let gap_weight = 0.24_f32;
    let total_units = weights.iter().sum::<f32>() + gap_weight * (chars.len().saturating_sub(1) as f32);
    let pad_x = (rect.width() * 0.045).max(5.0);
    let pad_y = (rect.height() * 0.15).max(3.5);
    let avail_w = (rect.width() - pad_x * 2.0).max(12.0);
    let dh = (rect.height() - pad_y * 2.0).max(10.0);
    let unit_w = (avail_w / total_units.max(1.0)).min(dh * 0.64);
    let rendered_w = unit_w * total_units;

    let mut cur_x = rect.left() + (rect.width() - rendered_w) * 0.5;
    let top_y = rect.top() + (rect.height() - dh) * 0.5;
    let slant = (dh * 0.095).max(1.2);
    let t = (unit_w * 0.20).min(dh * 0.125).max(1.6);

    let ghost = Color32::from_rgba_unmultiplied(58, 36, 14, 72);
    let halo_col = Color32::from_rgba_unmultiplied(active_color.r(), active_color.g(), active_color.b(), 72);
    let core_col = lighten(active_color, 1.35);

    for (idx, &ch) in chars.iter().enumerate() {
        let cw = unit_w * weights[idx];
        if ch == ':' {
            let dot_r = (t * 0.56).max(1.1);
            let mid_x = cur_x + cw * 0.5;
            let alpha_scale = if colon_bright { 1.0 } else { 0.34 };
            let dc_glow = Color32::from_rgba_unmultiplied(
                active_color.r(),
                active_color.g(),
                active_color.b(),
                (85.0 * alpha_scale) as u8,
            );
            let dc_main = Color32::from_rgba_unmultiplied(
                core_col.r(),
                core_col.g(),
                core_col.b(),
                (245.0 * alpha_scale) as u8,
            );
            for py in [top_y + dh * 0.32, top_y + dh * 0.68] {
                let cx_dot = mid_x + (1.0 - (py - top_y) / dh) * slant;
                p.circle_filled(Pos2::new(cx_dot, py), dot_r * 1.9, dc_glow);
                p.circle_filled(Pos2::new(cx_dot, py), dot_r, dc_main);
            }
        } else if ch == '%' {
            draw_percent_glyph(p, cur_x, top_y, cw, dh, active_color, slant);
        } else {
            let mask: u8 = match ch {
                '0' => 0b011_1111,
                '1' => 0b000_0110,
                '2' => 0b101_1011,
                '3' => 0b100_1111,
                '4' => 0b110_0110,
                '5' => 0b110_1101,
                '6' => 0b111_1101,
                '7' => 0b000_0111,
                '8' => 0b111_1111,
                '9' => 0b110_1111,
                '-' => 0b100_0000,
                _ => 0,
            };
            // Warm bronze ghost grid for unlit segments
            for s_idx in 0..7 {
                if (mask & (1 << s_idx)) == 0 {
                    let poly = segment_polygon(s_idx, cur_x, top_y, cw, dh, t, slant);
                    p.add(Shape::convex_polygon(poly, ghost, Stroke::NONE));
                }
            }
            // Active glowing segments (halo stroke + bright core fill)
            let halo_w = (t * 0.55).max(1.2);
            for s_idx in 0..7 {
                if (mask & (1 << s_idx)) == 0 {
                    continue;
                }
                let poly = segment_polygon(s_idx, cur_x, top_y, cw, dh, t, slant);
                let mut halo_shape = PathShape::convex_polygon(poly.clone(), halo_col, Stroke::new(halo_w, halo_col));
                halo_shape.closed = true;
                p.add(Shape::Path(halo_shape));
                p.add(Shape::convex_polygon(poly, core_col, Stroke::NONE));
            }
        }
        cur_x += cw + unit_w * gap_weight;
    }
}

fn segment_polygon(idx: usize, x: f32, y: f32, dw: f32, dh: f32, t: f32, slant: f32) -> Vec<Pos2> {
    let g = (t * 0.28).max(0.7);
    let half_h = dh * 0.5;
    let ht = t * 0.5;
    let pt = |px: f32, py: f32| -> Pos2 {
        let lean = (1.0 - (py - y) / dh.max(1.0)) * slant;
        Pos2::new(px + lean, py)
    };
    let raw: [(f32, f32); 6] = match idx {
        0 => [
            (x + g, y + ht),
            (x + g + ht, y),
            (x + dw - g - ht, y),
            (x + dw - g, y + ht),
            (x + dw - g - ht, y + t),
            (x + g + ht, y + t),
        ],
        3 => [
            (x + g, y + dh - ht),
            (x + g + ht, y + dh - t),
            (x + dw - g - ht, y + dh - t),
            (x + dw - g, y + dh - ht),
            (x + dw - g - ht, y + dh),
            (x + g + ht, y + dh),
        ],
        6 => {
            let my = y + half_h;
            [
                (x + g + ht * 0.5, my),
                (x + g + t * 0.75, my - ht),
                (x + dw - g - t * 0.75, my - ht),
                (x + dw - g - ht * 0.5, my),
                (x + dw - g - t * 0.75, my + ht),
                (x + g + t * 0.75, my + ht),
            ]
        }
        5 => [
            (x + ht, y + g),
            (x + t, y + g + ht),
            (x + t, y + half_h - g - ht * 0.4),
            (x + ht, y + half_h - g * 0.4),
            (x, y + half_h - g - ht * 0.4),
            (x, y + g + ht),
        ],
        4 => [
            (x + ht, y + half_h + g * 0.4),
            (x + t, y + half_h + g + ht * 0.4),
            (x + t, y + dh - g - ht),
            (x + ht, y + dh - g),
            (x, y + dh - g - ht),
            (x, y + half_h + g + ht * 0.4),
        ],
        1 => [
            (x + dw - ht, y + g),
            (x + dw, y + g + ht),
            (x + dw, y + half_h - g - ht * 0.4),
            (x + dw - ht, y + half_h - g * 0.4),
            (x + dw - t, y + half_h - g - ht * 0.4),
            (x + dw - t, y + g + ht),
        ],
        _ => [
            (x + dw - ht, y + half_h + g * 0.4),
            (x + dw, y + half_h + g + ht * 0.4),
            (x + dw, y + dh - g - ht),
            (x + dw - ht, y + dh - g),
            (x + dw - t, y + dh - g - ht),
            (x + dw - t, y + half_h + g + ht * 0.4),
        ],
    };
    raw.into_iter().map(|(px, py)| pt(px, py)).collect()
}

fn draw_percent_glyph(p: &egui::Painter, x: f32, y: f32, w: f32, h: f32, active_color: Color32, slant: f32) {
    let r = (w.min(h) * 0.145).max(1.6);
    let c1 = Pos2::new(x + w * 0.28 + slant * 0.8, y + h * 0.24);
    let c2 = Pos2::new(x + w * 0.72 + slant * 0.2, y + h * 0.76);
    let p_top = Pos2::new(x + w * 0.76 + slant, y + h * 0.14);
    let p_bot = Pos2::new(x + w * 0.20, y + h * 0.86);

    let glow = Color32::from_rgba_unmultiplied(active_color.r(), active_color.g(), active_color.b(), 75);
    p.line_segment([p_top, p_bot], Stroke::new((r * 1.4).max(2.2), glow));
    p.line_segment([p_top, p_bot], Stroke::new((r * 0.75).max(1.2), lighten(active_color, 1.15)));

    let ring_col = lighten(active_color, 1.2);
    for center in [c1, c2] {
        p.circle_stroke(center, r, Stroke::new((r * 0.7).max(1.8), glow));
        p.circle_stroke(center, r, Stroke::new((r * 0.45).max(1.0), ring_col));
    }
}

fn lighten(c: Color32, factor: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        (c.r() as f32 * factor).min(255.0) as u8,
        (c.g() as f32 * factor).min(255.0) as u8,
        (c.b() as f32 * factor).min(255.0) as u8,
        c.a(),
    )
}

fn darken(c: Color32, factor: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        (c.r() as f32 * factor).clamp(0.0, 255.0) as u8,
        (c.g() as f32 * factor).clamp(0.0, 255.0) as u8,
        (c.b() as f32 * factor).clamp(0.0, 255.0) as u8,
        c.a(),
    )
}

fn sample_stops(stops: &[(f32, Color32)], t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    for w in stops.windows(2) {
        let (t0, c0) = w[0];
        let (t1, c1) = w[1];
        if t <= t1 {
            let f = if (t1 - t0).abs() > 1e-5 { (t - t0) / (t1 - t0) } else { 0.0 };
            return Color32::from_rgba_unmultiplied(
                (c0.r() as f32 + (c1.r() as f32 - c0.r() as f32) * f) as u8,
                (c0.g() as f32 + (c1.g() as f32 - c0.g() as f32) * f) as u8,
                (c0.b() as f32 + (c1.b() as f32 - c0.b() as f32) * f) as u8,
                (c0.a() as f32 + (c1.a() as f32 - c0.a() as f32) * f) as u8,
            );
        }
    }
    stops.last().map_or(Color32::TRANSPARENT, |s| s.1)
}

fn fill_rrect_gradient_v(p: &egui::Painter, rect: Rect, r: f32, stops: &[(f32, Color32)]) {
    let (w, h) = (rect.width(), rect.height());
    if w <= 0.0 || h <= 0.0 || stops.len() < 2 {
        return;
    }
    let rad = r.min(w * 0.5).min(h * 0.5).max(0.0);
    let mut ts: Vec<f32> = stops.iter().map(|s| s.0.clamp(0.0, 1.0)).collect();
    if rad > 0.0 {
        for i in 0..=5 {
            let f = i as f32 / 5.0;
            ts.push((f * rad / h).clamp(0.0, 1.0));
            ts.push((1.0 - f * rad / h).clamp(0.0, 1.0));
        }
    }
    ts.sort_by(|a, b| a.total_cmp(b));
    ts.dedup_by(|a, b| (*a - *b).abs() < 1e-4);

    let mut mesh = Mesh::default();
    for &t in &ts {
        let ly = t * h;
        let inset = if rad > 0.0 {
            if ly < rad {
                let dy = rad - ly;
                rad - (rad * rad - dy * dy).max(0.0).sqrt()
            } else if ly > h - rad {
                let dy = ly - (h - rad);
                rad - (rad * rad - dy * dy).max(0.0).sqrt()
            } else {
                0.0
            }
        } else {
            0.0
        };
        let col = sample_stops(stops, t);
        let py = rect.top() + ly;
        mesh.vertices.push(Vertex { pos: Pos2::new(rect.left() + inset, py), uv: Pos2::ZERO, color: col });
        mesh.vertices.push(Vertex { pos: Pos2::new(rect.right() - inset, py), uv: Pos2::ZERO, color: col });
    }
    for i in 0..ts.len().saturating_sub(1) {
        let b = (i * 2) as u32;
        mesh.indices.extend_from_slice(&[b, b + 1, b + 2, b + 1, b + 3, b + 2]);
    }
    p.add(Shape::mesh(mesh));
}

fn fill_radial_circle(p: &egui::Painter, center: Pos2, radius: f32, stops: &[(f32, Color32)]) {
    if radius <= 0.1 || stops.len() < 2 {
        return;
    }
    let segs = 16;
    let mut mesh = Mesh::default();
    mesh.vertices.push(Vertex { pos: center, uv: Pos2::ZERO, color: stops[0].1 });
    let mut prev_ring: u32 = 0;
    for (ri, &(t, col)) in stops[1..].iter().enumerate() {
        let start = mesh.vertices.len() as u32;
        for s in 0..segs {
            let a = (s as f32 / segs as f32) * PI * 2.0;
            mesh.vertices.push(Vertex {
                pos: Pos2::new(center.x + radius * t * a.cos(), center.y + radius * t * a.sin()),
                uv: Pos2::ZERO,
                color: col,
            });
        }
        if ri == 0 {
            for s in 0..segs {
                let next = (s + 1) % segs;
                mesh.indices.extend_from_slice(&[0, start + s as u32, start + next as u32]);
            }
        } else {
            for s in 0..segs {
                let next = (s + 1) % segs;
                let (i0, i1, o0, o1) = (prev_ring + s as u32, prev_ring + next as u32, start + s as u32, start + next as u32);
                mesh.indices.extend_from_slice(&[i0, o0, o1, i0, o1, i1]);
            }
        }
        prev_ring = start;
    }
    p.add(Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segment_polygon_builds_six_skewed_vertices() {
        let poly = segment_polygon(0, 10.0, 10.0, 20.0, 30.0, 4.0, 3.0);
        assert_eq!(poly.len(), 6);
        assert!(poly[1].x > 10.0);
    }
}
