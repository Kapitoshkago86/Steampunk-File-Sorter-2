use crate::presentation::theme::{C, draw_slotted_screw};
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Stroke, Vec2};
use std::f32::consts::TAU;

/// Style and interaction definition for an animated interlocking steampunk gear.
#[derive(Debug, Clone, Copy)]
pub struct GearSpec {
    pub radius: f32,
    pub teeth: usize,
    pub speed_rad: f32,
    pub is_copper: bool,
    pub tooltip: &'static str,
}

/// Draws a recessed iron-brass square header bay (`_GearBayWidget`) matching Python v1.
pub fn draw_gear_bay(painter: &egui::Painter, rect: Rect) {
    painter.rect_filled(rect, CornerRadius::same(5), C::BG_ABYSS);
    painter.rect_filled(rect.shrink(3.0), CornerRadius::same(4), Color32::from_rgb(0x16, 0x0c, 0x05));
    // Hairline crosshair calibration lines
    let c = rect.center();
    let grid = Color32::from_rgba_unmultiplied(160, 110, 35, 32);
    painter.line_segment([Pos2::new(rect.left() + 6.0, c.y), Pos2::new(rect.right() - 6.0, c.y)], Stroke::new(0.8_f32, grid));
    painter.line_segment([Pos2::new(c.x, rect.top() + 6.0), Pos2::new(c.x, rect.bottom() - 6.0)], Stroke::new(0.8_f32, grid));
    painter.rect_stroke(rect, CornerRadius::same(5), Stroke::new(1.5_f32, C::BR_MID), egui::StrokeKind::Inside);
    painter.rect_stroke(rect.shrink(2.0), CornerRadius::same(4), Stroke::new(0.8_f32, C::BR_DARK), egui::StrokeKind::Inside);
    for pos in [
        rect.left_top() + Vec2::new(5.5, 5.5),
        rect.right_top() + Vec2::new(-5.5, 5.5),
        rect.left_bottom() + Vec2::new(5.5, -5.5),
        rect.right_bottom() + Vec2::new(-5.5, -5.5),
    ] {
        draw_slotted_screw(painter, pos, 2.0);
    }
}

/// Draws a detailed rotating clockwork gear using valid convex tooth quads (zero concave polygon bugs),
/// rim bevels, cutouts/spokes, and jewel axle bearing, returning click response.
pub fn draw_gear(
    ui: &mut egui::Ui,
    center: Pos2,
    spec: GearSpec,
    time_secs: f64,
    id_salt: &str,
) -> egui::Response {
    let hit_rect = Rect::from_center_size(center, Vec2::splat(spec.radius * 2.25));
    let response = ui.interact(hit_rect, ui.make_persistent_id(id_salt), egui::Sense::click());
    let hovered = response.hovered();

    let angle = (time_secs as f32) * spec.speed_rad;
    let painter = ui.painter();

    let (base, light, dark, jewel) = if spec.is_copper {
        (C::CU_MID, C::CU_BRIGHT, C::CU_DARK, C::LED_TEAL)
    } else {
        (C::BR_BASE, C::BR_SHINE, C::BR_DARK, C::LED_HOT)
    };
    let face = if hovered { light } else { base };

    if hovered {
        painter.circle_filled(
            center,
            spec.radius * 1.18,
            Color32::from_rgba_unmultiplied(C::BR_GLOW.r(), C::BR_GLOW.g(), C::BR_GLOW.b(), 36),
        );
    }

    // Individual trapezoidal teeth (each tooth is a guaranteed convex quad -> clean triangulation)
    let outer_r = spec.radius;
    let inner_r = spec.radius * 0.80;
    let step = TAU / (spec.teeth.max(6) as f32);
    for i in 0..spec.teeth {
        let a0 = angle + (i as f32) * step;
        let a1 = a0 + step * 0.16;
        let a2 = a0 + step * 0.44;
        let a3 = a0 + step * 0.60;
        let quad = vec![
            center + Vec2::angled(a0) * inner_r,
            center + Vec2::angled(a1) * outer_r,
            center + Vec2::angled(a2) * outer_r,
            center + Vec2::angled(a3) * inner_r,
        ];
        painter.add(egui::Shape::convex_polygon(
            quad,
            face,
            Stroke::new(0.8_f32, dark),
        ));
    }

    // Solid rim ring + cutout inner recess
    painter.circle_filled(center, inner_r, face);
    painter.circle_stroke(center, inner_r, Stroke::new(1.2_f32, dark));
    painter.circle_stroke(center, spec.radius * 0.68, Stroke::new(1.0_f32, light));

    let cutout_r = spec.radius * 0.56;
    if spec.teeth >= 12 {
        // Big wheel: spoked openwork cutout
        painter.circle_filled(center, cutout_r, C::BG_ABYSS);
        painter.circle_stroke(center, cutout_r, Stroke::new(1.2_f32, dark));
        let spoke_count = 5_usize;
        for s in 0..spoke_count {
            let sa = angle + (s as f32) * (TAU / spoke_count as f32);
            painter.line_segment(
                [center, center + Vec2::angled(sa) * cutout_r],
                Stroke::new((spec.radius * 0.14).max(2.0), face),
            );
        }
    } else if spec.radius >= 13.0 {
        // Medium wheel: 5 circular weight-relief holes
        let hole_orbit = spec.radius * 0.44;
        let hole_r = spec.radius * 0.14;
        for s in 0..5 {
            let sa = angle + (s as f32) * (TAU / 5.0);
            let hc = center + Vec2::angled(sa) * hole_orbit;
            painter.circle_filled(hc, hole_r, C::BG_ABYSS);
            painter.circle_stroke(hc, hole_r, Stroke::new(0.8_f32, dark));
        }
    }

    // Center hub + jewel bearing + axle pin
    painter.circle_filled(center, spec.radius * 0.25, light);
    painter.circle_stroke(center, spec.radius * 0.25, Stroke::new(1.0_f32, dark));
    painter.circle_filled(center, (spec.radius * 0.12).max(2.2), jewel);
    painter.circle_filled(center - Vec2::new(0.7, 0.7), (spec.radius * 0.05).max(1.0), Color32::WHITE);

    if hovered {
        response.clone().on_hover_text(spec.tooltip)
    } else {
        response
    }
}
