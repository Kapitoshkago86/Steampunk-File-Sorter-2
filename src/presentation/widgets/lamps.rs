use crate::domain::entities::LampState;
use crate::presentation::theme::{C, draw_rivet};
use eframe::egui::{self, Color32, CornerRadius, FontId, Pos2, Rect, Shape, Stroke, Vec2};
use std::time::Duration;

fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

fn rand_f32(seed: &mut u32) -> f32 {
    *seed = hash_u32(*seed);
    (*seed as f32) / (u32::MAX as f32)
}

/// Generates a midpoint-displacement lightning polyline from `start` to `end`.
fn build_lightning_bolt(
    start: Pos2,
    end: Pos2,
    generations: usize,
    displacement: f32,
    seed: &mut u32,
) -> Vec<Pos2> {
    let mut pts = vec![start, end];
    let mut disp = displacement;
    for _ in 0..generations {
        let mut next = Vec::with_capacity(pts.len() * 2);
        for pair in pts.windows(2) {
            let p1 = pair[0];
            let p2 = pair[1];
            let mid = Pos2::new((p1.x + p2.x) * 0.5, (p1.y + p2.y) * 0.5);
            let d = p2 - p1;
            let len = d.length().max(0.01);
            let normal = Vec2::new(-d.y / len, d.x / len);
            let offset = (rand_f32(seed) - 0.5) * disp;
            next.push(p1);
            next.push(mid + normal * offset);
        }
        if let Some(&last) = pts.last() {
            next.push(last);
        }
        pts = next;
        disp *= 0.52;
    }
    pts
}

fn draw_lightning_arc(
    painter: &egui::Painter,
    pts: &[Pos2],
    glow_color: Color32,
    core_color: Color32,
) {
    if pts.len() < 2 {
        return;
    }
    // Outer plasma bloom pass
    painter.add(Shape::line(
        pts.to_vec(),
        Stroke::new(3.8_f32, glow_color),
    ));
    // Mid halo pass
    painter.add(Shape::line(
        pts.to_vec(),
        Stroke::new(1.8_f32, Color32::from_rgba_unmultiplied(core_color.r(), core_color.g(), core_color.b(), 145)),
    ));
    // Crisp white-hot electric core
    painter.add(Shape::line(
        pts.to_vec(),
        Stroke::new(0.95_f32, core_color),
    ));
}

/// Authentic ST64 pear-shaped Edison vacuum filament & plasma-arc bulb with E27 3D brass screw base,
/// protective wire cage, optical glass reflections, and riveted nameplate plaque.
pub fn draw_edison_lamp(
    ui: &mut egui::Ui,
    label: &str,
    state: LampState,
    time_secs: f64,
    id_salt: &str,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(54.0, 68.0), egui::Sense::click());
    let painter = ui.painter();

    let (bulb_color, filament_color, plasma_glow, plasma_core, glow_alpha, lit, bolt_count) =
        match state {
            LampState::Off => (
                Color32::from_rgb(0x20, 0x14, 0x0c),
                C::TXT_FADED,
                Color32::TRANSPARENT,
                Color32::TRANSPARENT,
                0u8,
                false,
                0usize,
            ),
            LampState::Idle => (
                Color32::from_rgb(0x52, 0x36, 0x16),
                Color32::from_rgb(0xb8, 0x80, 0x30),
                Color32::from_rgba_unmultiplied(80, 175, 255, 55),
                Color32::from_rgba_unmultiplied(210, 240, 255, 165),
                26u8,
                false,
                1usize,
            ),
            LampState::Active => {
                let pulse = ((time_secs * 7.5).sin() * 0.20 + 0.80) as f32;
                (
                    C::LED_AMBER,
                    Color32::from_rgb(0xff, 0xf2, 0xb8),
                    Color32::from_rgba_unmultiplied(90, 210, 255, (125.0 * pulse) as u8),
                    Color32::from_rgba_unmultiplied(235, 250, 255, 235),
                    (138.0 * pulse) as u8,
                    true,
                    4usize,
                )
            }
            LampState::Done => (
                Color32::from_rgb(0xff, 0xa8, 0x2a),
                Color32::from_rgb(0xff, 0xf6, 0xc8),
                Color32::from_rgba_unmultiplied(110, 235, 175, 85),
                Color32::from_rgba_unmultiplied(230, 255, 240, 215),
                105u8,
                true,
                2usize,
            ),
            LampState::Error => {
                let blink = if (time_secs * 5.0).sin() > 0.0 { 130u8 } else { 45u8 };
                (
                    C::LED_HOT,
                    Color32::from_rgb(0xff, 0xd8, 0xb8),
                    Color32::from_rgba_unmultiplied(255, 70, 40, blink),
                    Color32::from_rgba_unmultiplied(255, 235, 230, 235),
                    blink,
                    true,
                    3usize,
                )
            }
        };

    if matches!(state, LampState::Active | LampState::Error) {
        ui.ctx().request_repaint_after(Duration::from_millis(55));
    }

    let cx = rect.center().x;
    let dome_c = Pos2::new(cx, rect.top() + 19.0);
    let neck_c = Pos2::new(cx, rect.top() + 28.5);
    let dome_r = 13.0_f32;

    // 1. Multi-layer volumetric ambient bloom
    if glow_alpha > 0 {
        painter.circle_filled(
            dome_c,
            25.0,
            Color32::from_rgba_unmultiplied(bulb_color.r(), bulb_color.g(), bulb_color.b(), glow_alpha / 3),
        );
        painter.circle_filled(
            dome_c,
            19.0,
            Color32::from_rgba_unmultiplied(bulb_color.r(), bulb_color.g(), bulb_color.b(), glow_alpha / 2),
        );
        painter.circle_filled(
            dome_c,
            14.5,
            Color32::from_rgba_unmultiplied(bulb_color.r(), bulb_color.g(), bulb_color.b(), glow_alpha),
        );
    }

    // 2. Top vacuum exhaust tip (ST64 glass nib)
    painter.circle_filled(
        Pos2::new(cx, dome_c.y - 14.0),
        2.1,
        Color32::from_rgba_unmultiplied(bulb_color.r(), bulb_color.g(), bulb_color.b(), 165),
    );

    // 3. Smoked glass ST64 pear body (dark interior + warm/electric tint)
    painter.circle_filled(dome_c, dome_r, Color32::from_rgba_unmultiplied(14, 9, 5, 215));
    painter.circle_filled(neck_c, 8.4, Color32::from_rgba_unmultiplied(14, 9, 5, 215));
    let glass_tint = Color32::from_rgba_unmultiplied(
        bulb_color.r(),
        bulb_color.g(),
        bulb_color.b(),
        if lit { 82 } else { 42 },
    );
    painter.circle_filled(dome_c, dome_r, glass_tint);
    painter.circle_filled(neck_c, 8.4, glass_tint);

    // 4. Internal glass stem + squirrel-cage tungsten filament with bloom
    painter.line_segment(
        [Pos2::new(cx, neck_c.y + 7.0), Pos2::new(cx, dome_c.y + 2.5)],
        Stroke::new(1.3_f32, Color32::from_rgba_unmultiplied(210, 185, 130, 145)),
    );
    let electrode = Pos2::new(cx, dome_c.y + 1.5);
    if lit {
        painter.circle_filled(
            electrode,
            4.5,
            Color32::from_rgba_unmultiplied(255, 200, 90, 95),
        );
    }
    for dx in [-4.5_f32, -1.5, 1.5, 4.5] {
        let p_bot = Pos2::new(cx + dx * 0.5, neck_c.y + 3.0);
        let p_top = Pos2::new(cx + dx, dome_c.y - 6.0);
        if lit {
            painter.line_segment(
                [p_bot, p_top],
                Stroke::new(2.8_f32, Color32::from_rgba_unmultiplied(255, 155, 30, 75)),
            );
        }
        painter.line_segment(
            [p_bot, p_top],
            Stroke::new(if lit { 1.25 } else { 0.85_f32 }, filament_color),
        );
    }
    painter.line_segment(
        [Pos2::new(cx - 4.5, dome_c.y - 6.0), Pos2::new(cx + 4.5, dome_c.y - 6.0)],
        Stroke::new(1.1_f32, filament_color),
    );

    // 5. Procedural midpoint-displacement electric lightning bolts inside bulb
    if bolt_count > 0 {
        let salt_hash = id_salt
            .bytes()
            .fold(0x9E37_79B9u32, |acc, b| acc.wrapping_mul(31).wrapping_add(u32::from(b)));
        let time_bucket = (time_secs * 15.0) as u32;
        let mut seed = salt_hash ^ time_bucket.wrapping_mul(0x85eb_ca6b);

        for i in 0..bolt_count {
            let base_angle = -std::f32::consts::FRAC_PI_2
                + ((i as f32) - (bolt_count as f32 - 1.0) * 0.5) * 0.85
                + (rand_f32(&mut seed) - 0.5) * 0.45;
            let reach = dome_r * (0.78 + rand_f32(&mut seed) * 0.16);
            let target = Pos2::new(
                dome_c.x + base_angle.cos() * reach,
                dome_c.y + base_angle.sin() * reach,
            );
            let pts = build_lightning_bolt(electrode, target, 3, 5.2, &mut seed);
            draw_lightning_arc(painter, &pts, plasma_glow, plasma_core);
        }
    }

    // 6. Optical glass rim + curved specular highlights
    let rim_col = if response.hovered() {
        C::BR_SHINE
    } else if lit {
        C::BR_LIGHT
    } else {
        C::BR_MID
    };
    painter.circle_stroke(dome_c, dome_r, Stroke::new(1.2_f32, rim_col));
    // Left bright crescent specular
    let spec_pts = [
        Pos2::new(cx - 9.2, dome_c.y - 5.2),
        Pos2::new(cx - 9.8, dome_c.y),
        Pos2::new(cx - 8.2, dome_c.y + 5.2),
    ];
    painter.add(Shape::line(
        spec_pts.to_vec(),
        Stroke::new(1.6_f32, Color32::from_rgba_unmultiplied(255, 252, 238, 130)),
    ));
    // Secondary right subtle glass glint
    painter.line_segment(
        [
            Pos2::new(cx + 8.5, dome_c.y - 4.0),
            Pos2::new(cx + 9.0, dome_c.y + 1.0),
        ],
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 240, 210, 55)),
    );

    // 7. Brass protective wire guard cage
    let guard_col = Color32::from_rgba_unmultiplied(C::BR_BASE.r(), C::BR_BASE.g(), C::BR_BASE.b(), 135);
    painter.circle_stroke(Pos2::new(cx, dome_c.y + 0.5), dome_r + 2.0, Stroke::new(0.75_f32, guard_col));
    painter.line_segment(
        [Pos2::new(cx, dome_c.y - 14.0), Pos2::new(cx, neck_c.y + 7.5)],
        Stroke::new(0.65_f32, guard_col),
    );

    // 8. Burgundy bakelite collar + 3D-shaded ribbed E27 brass screw base
    let bakelite = Rect::from_center_size(Pos2::new(cx, neck_c.y + 8.0), Vec2::new(14.5, 3.2));
    painter.rect_filled(bakelite, 1.0, Color32::from_rgb(0x4a, 0x16, 0x0e));
    let screw = Rect::from_center_size(Pos2::new(cx, neck_c.y + 13.0), Vec2::new(13.5, 7.5));
    painter.rect_filled(screw, 1.5, C::BR_BASE);
    // Cylindrical specular highlight on brass screw base
    let brass_hi = Rect::from_min_size(
        Pos2::new(screw.left() + 3.0, screw.top() + 0.5),
        Vec2::new(3.2, screw.height() - 1.0),
    );
    painter.rect_filled(
        brass_hi,
        0.5,
        Color32::from_rgba_unmultiplied(255, 242, 175, 95),
    );
    painter.rect_stroke(screw, 1.5, Stroke::new(0.9_f32, C::BR_DARK), egui::StrokeKind::Inside);
    for ty in [screw.top() + 2.5, screw.top() + 5.0] {
        painter.line_segment(
            [Pos2::new(screw.left() + 1.0, ty), Pos2::new(screw.right() - 1.0, ty)],
            Stroke::new(0.95_f32, C::BR_DARK),
        );
    }

    // 9. Riveted brass nameplate plaque (`ОПИСЬ`, `ОТСЕВ`, `УКЛАД`, `КОТЁЛ`)
    let plaque = Rect::from_min_size(
        Pos2::new(rect.left() + 4.0, rect.bottom() - 16.0),
        Vec2::new(rect.width() - 8.0, 14.0),
    );
    painter.rect_filled(plaque, CornerRadius::same(2), C::BG_ABYSS);
    painter.rect_stroke(plaque, CornerRadius::same(2), Stroke::new(0.95_f32, C::BR_MID), egui::StrokeKind::Inside);
    draw_rivet(painter, Pos2::new(plaque.left() + 3.5, plaque.center().y), 1.3);
    draw_rivet(painter, Pos2::new(plaque.right() - 3.5, plaque.center().y), 1.3);
    painter.text(
        plaque.center(),
        egui::Align2::CENTER_CENTER,
        label,
        FontId::proportional(8.2),
        if lit || response.hovered() { C::TXT_GOLD } else { C::TXT_CREAM },
    );

    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn midpoint_displacement_lightning_generates_expected_points() {
        let mut seed = 0x1234_5678u32;
        let pts = build_lightning_bolt(Pos2::new(0.0, 0.0), Pos2::new(0.0, -12.0), 3, 4.0, &mut seed);
        // 3 generations -> 2^3 + 1 = 9 points
        assert_eq!(pts.len(), 9);
        assert_eq!(pts[0], Pos2::new(0.0, 0.0));
        assert_eq!(pts[8], Pos2::new(0.0, -12.0));
    }
}
