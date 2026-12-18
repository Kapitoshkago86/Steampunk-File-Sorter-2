use crate::presentation::theme::{C, draw_horizontal_gradient, draw_rivet, draw_vertical_gradient};
use crate::presentation::widgets::smoke::draw_curved_copper_elbow;
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Stroke, Vec2};
use std::f32::consts::TAU;

#[derive(Debug, Clone, Copy)]
struct QuartzChamberSpec {
    side_idx: usize,
    glass_rect: Rect,
    steaming: bool,
    animations_enabled: bool,
    water_accent: Color32,
}

/// Geometry and state parameters for rendering one vertical copper sight-glass pipe.
#[derive(Debug, Clone, Copy)]
pub struct SidePipeSpec {
    pub side_idx: usize,
    pub x: f32,
    pub y_top: f32,
    pub y_bot: f32,
    pub progress_01: f32,
    pub steaming: bool,
    pub animations_enabled: bool,
    pub water_accent: Color32,
}

const BUBBLES_PER_PIPE: usize = 55;
const VAPOR_PER_PIPE: usize = 10;

#[derive(Debug, Clone)]
struct PipeBubble {
    x_norm: f32,
    y_norm: f32,
    speed: f32,
    radius: f32,
    wobble_phase: f32,
}

#[derive(Debug, Clone)]
struct PipeVapor {
    x_norm: f32,
    y_norm: f32,
    speed: f32,
    radius: f32,
}

/// Animated state for the left & right vertical copper sight-glass pipes
/// rising from the bottom locomotive bar.
#[derive(Debug)]
pub struct VerticalSightPipes {
    bubbles: [Vec<PipeBubble>; 2],
    vapors: [Vec<PipeVapor>; 2],
    wave_phase: f32,
    seed: u32,
}

impl Default for VerticalSightPipes {
    fn default() -> Self {
        let mut s = Self {
            bubbles: [
                Vec::with_capacity(BUBBLES_PER_PIPE),
                Vec::with_capacity(BUBBLES_PER_PIPE),
            ],
            vapors: [
                Vec::with_capacity(VAPOR_PER_PIPE),
                Vec::with_capacity(VAPOR_PER_PIPE),
            ],
            wave_phase: 0.0,
            seed: 0x4270_1885,
        };
        for side in 0..2 {
            for i in 0..BUBBLES_PER_PIPE {
                let r1 = s.next_rand();
                let r2 = s.next_rand();
                let r3 = s.next_rand();
                s.bubbles[side].push(PipeBubble {
                    x_norm: 0.14 + r1 * 0.72,
                    y_norm: (i as f32 / BUBBLES_PER_PIPE as f32 + r2 * 0.04) % 1.0,
                    speed: 0.18 + r3 * 0.38,
                    radius: 0.9 + (i % 4) as f32 * 0.55,
                    wobble_phase: r2 * TAU,
                });
            }
            for i in 0..VAPOR_PER_PIPE {
                let r1 = s.next_rand();
                let r2 = s.next_rand();
                s.vapors[side].push(PipeVapor {
                    x_norm: 0.22 + r1 * 0.56,
                    y_norm: (i as f32 / VAPOR_PER_PIPE as f32 + r2 * 0.1) % 1.0,
                    speed: 0.35 + r2 * 0.35,
                    radius: 2.8 + (i % 3) as f32 * 1.1,
                });
            }
        }
        s
    }
}

impl VerticalSightPipes {
    fn next_rand(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((self.seed >> 16) as f32) / 65535.0
    }

    /// Advances water waves, rising bubbles, and steam vapor when animations are enabled.
    pub fn step(&mut self, steaming: bool, animations_enabled: bool, dt: f32) {
        if !animations_enabled {
            return;
        }
        let dt = dt.clamp(0.001, 0.1);
        let speed_mul = if steaming { 1.8 } else { 0.75 };
        self.wave_phase += dt * 3.2 * speed_mul;

        for side in 0..2 {
            for b in &mut self.bubbles[side] {
                b.y_norm = (b.y_norm + dt * b.speed * speed_mul) % 1.0;
                b.wobble_phase += dt * 4.2 * speed_mul;
            }
            for v in &mut self.vapors[side] {
                v.y_norm = (v.y_norm + dt * v.speed * speed_mul) % 1.0;
            }
        }
    }

    /// Draws one vertical copper & quartz sight-glass pipe along `spec.x` from `spec.y_top` down to `spec.y_bot`,
    /// terminating with a riveted brass flange into the bottom locomotive bar.
    pub fn draw_pipe(&self, painter: &egui::Painter, spec: SidePipeSpec) {
        let SidePipeSpec {
            side_idx,
            x,
            y_top,
            y_bot,
            progress_01,
            steaming,
            animations_enabled,
            water_accent,
        } = spec;
        let pipe_half_w = 8.0_f32;
        let glass_half_w = 10.5_f32;

        // Dark recessed vertical channel behind the pipe so it pops against the chassis
        let channel = Rect::from_min_max(
            Pos2::new(x - glass_half_w - 2.0, y_top),
            Pos2::new(x + glass_half_w + 2.0, y_bot),
        );
        painter.rect_filled(channel, 0.0, C::BG_ABYSS);

        // 1. Copper base pipe running full vertical span (top & bottom sections)
        let full_pipe = Rect::from_min_max(Pos2::new(x - pipe_half_w, y_top), Pos2::new(x + pipe_half_w, y_bot));
        draw_horizontal_gradient(painter, full_pipe, C::CU_DARK, C::CU_MID);
        painter.line_segment(
            [Pos2::new(x - 3.0, y_top), Pos2::new(x - 3.0, y_bot)],
            Stroke::new(2.0_f32, C::CU_BRIGHT),
        );
        painter.line_segment(
            [Pos2::new(x + pipe_half_w - 0.8, y_top), Pos2::new(x + pipe_half_w - 0.8, y_bot)],
            Stroke::new(1.2_f32, C::BG_ABYSS),
        );

        // Full-height sight-glass quartz chamber along the pipe (water + clockwise bubbles)
        let elbow_r = 14.0_f32;
        let glass_top = y_top + 12.0;
        let glass_bot = (y_bot - elbow_r - 8.0).max(glass_top + 40.0);
        let glass_rect = Rect::from_min_max(
            Pos2::new(x - glass_half_w, glass_top),
            Pos2::new(x + glass_half_w, glass_bot),
        );
        self.draw_quartz_chamber(
            painter,
            QuartzChamberSpec {
                side_idx: side_idx.min(1),
                glass_rect,
                steaming,
                animations_enabled,
                water_accent,
            },
        );
        let _ = progress_01;

        // Bottom curved 90-degree copper elbow turning inward into the locomotive bar
        let is_left = side_idx == 0;
        let bend_center = if is_left {
            Pos2::new(x + elbow_r, y_bot - elbow_r)
        } else {
            Pos2::new(x - elbow_r, y_bot - elbow_r)
        };
        let (a0, a1) = if is_left {
            (std::f32::consts::FRAC_PI_2, std::f32::consts::PI)
        } else {
            (0.0, std::f32::consts::FRAC_PI_2)
        };
        draw_curved_copper_elbow(painter, bend_center, elbow_r, a0, a1);

        // Dark rubber/leather packing gaskets + riveted cast-brass flange collars at top/bottom of glass
        for cy in [glass_top, glass_bot] {
            let gasket = Rect::from_center_size(Pos2::new(x, cy), Vec2::new(22.0, 14.0));
            painter.rect_filled(gasket, 1.5, C::BG_ABYSS);

            let collar = Rect::from_center_size(Pos2::new(x, cy), Vec2::new(24.0, 11.0));
            draw_horizontal_gradient(painter, collar, C::BR_DARK, C::BR_BASE);
            painter.line_segment(
                [
                    Pos2::new(collar.left() + 3.0, collar.top() + 2.0),
                    Pos2::new(collar.left() + 3.0, collar.bottom() - 2.0),
                ],
                Stroke::new(1.5_f32, C::BR_SHINE),
            );
            painter.rect_stroke(collar, 2.0, Stroke::new(1.0_f32, C::BG_ABYSS), egui::StrokeKind::Inside);
            draw_rivet(painter, Pos2::new(x - 7.5, cy), 1.4);
            draw_rivet(painter, Pos2::new(x + 7.5, cy), 1.4);
        }

        // Brass protective cage tie-rods spanning vertically on both sides of the quartz glass
        for rx in [glass_rect.left() + 1.0, glass_rect.right() - 1.0] {
            painter.line_segment(
                [Pos2::new(rx, glass_top + 4.0), Pos2::new(rx, glass_bot - 4.0)],
                Stroke::new(1.1_f32, C::BR_BASE),
            );
        }

        // Three brass guard rings + mini side valve wheel along the full-height sight-glass tube
        for frac in [0.25_f32, 0.50, 0.75] {
            let gy = glass_top + (glass_bot - glass_top) * frac;
            let ring = Rect::from_center_size(Pos2::new(x, gy), Vec2::new(22.0, 5.0));
            draw_horizontal_gradient(painter, ring, C::BR_MID, C::BR_LIGHT);
            painter.rect_stroke(ring, 1.0, Stroke::new(0.8_f32, C::BG_ABYSS), egui::StrokeKind::Inside);
        }
        // Cast-brass miniature valve wheel on the middle collar
        let mid_y = (glass_top + glass_bot) * 0.5;
        let wheel_dir = if side_idx == 0 { 1.0_f32 } else { -1.0_f32 };
        let stem_x = x + wheel_dir * 12.0;
        painter.line_segment(
            [Pos2::new(x + wheel_dir * 9.0, mid_y), Pos2::new(stem_x, mid_y)],
            Stroke::new(2.2_f32, C::BR_BASE),
        );
        painter.rect_filled(
            Rect::from_center_size(Pos2::new(stem_x, mid_y), Vec2::new(3.0, 12.0)),
            1.0,
            C::LED_HOT,
        );
        painter.rect_stroke(
            Rect::from_center_size(Pos2::new(stem_x, mid_y), Vec2::new(3.0, 12.0)),
            1.0,
            Stroke::new(0.7_f32, C::BR_SHINE),
            egui::StrokeKind::Inside,
        );
    }

    fn draw_quartz_chamber(&self, painter: &egui::Painter, spec: QuartzChamberSpec) {
        let QuartzChamberSpec {
            side_idx,
            glass_rect,
            steaming,
            animations_enabled,
            water_accent,
        } = spec;
        // Dark quartz-glass interior
        draw_horizontal_gradient(
            painter,
            glass_rect,
            Color32::from_rgb(0x06, 0x0e, 0x10),
            Color32::from_rgb(0x0b, 0x18, 0x1c),
        );

        let clipped = painter.with_clip_rect(glass_rect.shrink(0.8));
        let h = glass_rect.height().max(24.0);

        // Full water column circulating clockwise (side 0 = UP, side 1 = DOWN)
        let top_a = if steaming { 225 } else { 200 };
        let water_top_col = Color32::from_rgba_unmultiplied(
            water_accent.r(),
            water_accent.g(),
            water_accent.b(),
            top_a,
        );
        let water_bot_col = Color32::from_rgba_unmultiplied(
            water_accent.r() / 3,
            water_accent.g() / 3,
            water_accent.b() / 2,
            240,
        );
        draw_vertical_gradient(&clipped, glass_rect, water_top_col, water_bot_col);

        // Top & bottom internal column illumination glow (bubble-column effect)
        let glow_h = 46.0_f32.min(h * 0.25);
        let glow_col = Color32::from_rgba_unmultiplied(
            water_accent.r().saturating_add(70),
            water_accent.g().saturating_add(70),
            water_accent.b().saturating_add(70),
            105,
        );
        draw_vertical_gradient(
            &clipped,
            Rect::from_min_max(glass_rect.left_top(), Pos2::new(glass_rect.right(), glass_rect.top() + glow_h)),
            glow_col,
            Color32::TRANSPARENT,
        );
        draw_vertical_gradient(
            &clipped,
            Rect::from_min_max(Pos2::new(glass_rect.left(), glass_rect.bottom() - glow_h), glass_rect.right_bottom()),
            Color32::TRANSPARENT,
            glow_col,
        );

        // Animated helical water-flow shimmer bands moving clockwise (left UP, right DOWN)
        let flow_dir = if side_idx == 0 { -1.0_f32 } else { 1.0_f32 };
        let band_spacing = 38.0_f32;
        let phase_px = (self.wave_phase * 14.0 * flow_dir).rem_euclid(band_spacing);
        let mut by = glass_rect.top() - band_spacing + phase_px;
        while by < glass_rect.bottom() + band_spacing {
            if animations_enabled {
                clipped.line_segment(
                    [
                        Pos2::new(glass_rect.left() + 2.0, by),
                        Pos2::new(glass_rect.right() - 2.0, by + 6.0 * flow_dir),
                    ],
                    Stroke::new(2.0_f32, Color32::from_rgba_unmultiplied(150, 250, 240, 55)),
                );
            }
            by += band_spacing;
        }

        // Active pipeline pressure pulses traveling through the quartz pipes (egui_cable-inspired flow)
        if steaming && animations_enabled {
            let pulse_spacing = 96.0_f32;
            let pulse_px = (self.wave_phase * 42.0 * flow_dir).rem_euclid(pulse_spacing);
            let mut py = glass_rect.top() - pulse_spacing + pulse_px;
            while py < glass_rect.bottom() + pulse_spacing {
                let pulse_rect = Rect::from_center_size(
                    Pos2::new(glass_rect.center().x, py),
                    Vec2::new(glass_rect.width() - 3.0, 10.0),
                );
                clipped.rect_filled(
                    pulse_rect,
                    CornerRadius::same(4),
                    Color32::from_rgba_unmultiplied(
                        water_accent.r().saturating_add(90),
                        water_accent.g().saturating_add(90),
                        water_accent.b().saturating_add(90),
                        95,
                    ),
                );
                py += pulse_spacing;
            }
        }

        // Clockwise circulating bubbles: side 0 flows UP (bottom->top), side 1 flows DOWN (top->bottom)
        for b in &self.bubbles[side_idx] {
            let bx = glass_rect.left()
                + glass_rect.width() * b.x_norm
                + (b.wobble_phase.sin() * 1.4);
            let by = if side_idx == 0 {
                glass_rect.bottom() - 4.0 - (h - 8.0) * b.y_norm
            } else {
                glass_rect.top() + 4.0 + (h - 8.0) * b.y_norm
            };
            let pos = Pos2::new(bx, by);
            let alpha = if steaming { 235 } else { 190 };
            clipped.circle_filled(pos, b.radius, Color32::from_rgba_unmultiplied(195, 252, 245, alpha));
            clipped.circle_filled(
                pos - Vec2::splat(b.radius * 0.35),
                (b.radius * 0.42).max(0.6),
                Color32::from_rgba_unmultiplied(255, 255, 255, alpha),
            );
        }

        // Subtle steam streaks near top of each vertical glass column
        for v in &self.vapors[side_idx] {
            let vx = glass_rect.left() + glass_rect.width() * v.x_norm;
            let vy = glass_rect.top() + 18.0 * (1.0 - v.y_norm);
            let fade = (1.0 - v.y_norm) * if steaming { 110.0 } else { 60.0 };
            clipped.circle_filled(
                Pos2::new(vx, vy),
                v.radius,
                Color32::from_rgba_unmultiplied(240, 232, 220, fade as u8),
            );
        }

        // Crisp vertical specular glass highlight on left edge
        painter.line_segment(
            [
                Pos2::new(glass_rect.left() + 3.0, glass_rect.top() + 3.0),
                Pos2::new(glass_rect.left() + 3.0, glass_rect.bottom() - 3.0),
            ],
            Stroke::new(1.6_f32, Color32::from_rgba_unmultiplied(230, 252, 255, 130)),
        );
        painter.rect_stroke(
            glass_rect,
            CornerRadius::same(2),
            Stroke::new(1.0_f32, C::BR_DARK),
            egui::StrokeKind::Inside,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn side_pipes_animate_clockwise_when_enabled() {
        let mut pipes = VerticalSightPipes::default();
        let initial_wave = pipes.wave_phase;
        let initial_bubble_y = pipes.bubbles[0][0].y_norm;

        // Disabled animations: must not advance
        pipes.step(false, false, 0.05);
        assert_eq!(pipes.wave_phase, initial_wave);
        assert_eq!(pipes.bubbles[0][0].y_norm, initial_bubble_y);

        // Enabled animations: advances clockwise water & bubbles
        pipes.step(true, true, 0.05);
        assert!(pipes.wave_phase > initial_wave);
        assert_ne!(pipes.bubbles[0][0].y_norm, initial_bubble_y);
    }
}
