pub mod config;
pub mod instruments;
pub mod kinematics;
pub mod painters;
pub mod particles;

use crate::domain::entities::LocomotiveState;
use crate::presentation::theme::{draw_multi_gradient_v, draw_rivet};
use crate::presentation::widgets::cursor::load_or_get_puff_texture;
use chrono::Local;
use config::{AnimationConfig, LightIntensity, TrainGeometry};
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Stroke, Vec2};
use instruments::{
    draw_chronometer_instrument, draw_eta_instrument, draw_progress_instrument,
};
use kinematics::{LocomotiveSimulation, advance_smooth_progress, apply_easing};
use painters::{
    draw_dust_particles, draw_dynamic_body_details, draw_headlamp, draw_lens_flare,
    draw_light_beam, draw_motion_gear, draw_rails, draw_smoke, draw_sparks, draw_static_hull,
    draw_steam, draw_train_ground_effects, draw_wheel_assembly,
};

/// Screen rectangles captured during the latest frame for Spotlight / hover-tips.
#[derive(Debug, Clone, Copy)]
pub struct LocomotiveRects {
    pub track: Rect,
    pub percent_display: Rect,
    pub eta_display: Rect,
    pub datetime_display: Rect,
}

impl Default for LocomotiveRects {
    fn default() -> Self {
        Self {
            track: Rect::NOTHING,
            percent_display: Rect::NOTHING,
            eta_display: Rect::NOTHING,
            datetime_display: Rect::NOTHING,
        }
    }
}

/// Detailed Victorian steam locomotive `"427"` (`locomotive/*.py` 1:1) +
/// 3 skewed 7-segment bottom-right instruments (`ХОД РЕЙСА`, `ДО СТАНЦИИ`, `ХРОНОМЕТР`).
pub struct LocomotiveBar {
    sim: LocomotiveSimulation,
    prev_state: LocomotiveState,
    display_progress: f32,
    target_progress: f32,
    creep_progress: f32,
    smooth_speed: f32,
    time_since_update: f32,
    current_x: f32,
    wheel_angle: f32,
    puff_texture: Option<egui::TextureHandle>,
    pub last_rects: LocomotiveRects,
}

impl Default for LocomotiveBar {
    fn default() -> Self {
        Self {
            sim: LocomotiveSimulation::default(),
            prev_state: LocomotiveState::Cold,
            display_progress: 0.0,
            target_progress: 0.0,
            creep_progress: 0.0,
            smooth_speed: 0.0,
            time_since_update: 0.0,
            current_x: TrainGeometry::START_X,
            wheel_angle: 0.0,
            puff_texture: None,
            last_rects: LocomotiveRects::default(),
        }
    }
}

impl LocomotiveBar {
    pub fn trigger_start(&mut self) {
        self.sim.trigger_start();
    }

    pub fn trigger_pause(&mut self) {
        self.sim.trigger_pause();
    }

    pub fn trigger_resume(&mut self) {
        self.sim.trigger_resume();
    }

    pub fn trigger_stop(&mut self) {
        self.sim.trigger_stop();
    }

    pub fn trigger_complete(&mut self) {
        self.sim.start_complete_cooldown();
    }

    /// Resets the locomotive immediately to the start of the track (`0%`).
    pub fn reset(&mut self) {
        self.display_progress = 0.0;
        self.target_progress = 0.0;
        self.creep_progress = 0.0;
        self.smooth_speed = 0.0;
        self.time_since_update = 0.0;
        self.current_x = TrainGeometry::START_X;
        self.sim.reset();
    }

    pub fn has_active_effects(&self) -> bool {
        self.sim.has_active_effects() || self.smooth_speed.abs() > 0.001
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        progress_01: f32,
        state: LocomotiveState,
        eta_seconds: Option<u64>,
        animations_enabled: bool,
        dt: f32,
    ) {
        let clamped_target = progress_01.clamp(0.0, 1.0);
        let dt = dt.clamp(0.001, 0.1);

        // Automatic 1:1 locomotive state triggers
        if state != self.prev_state {
            match (self.prev_state, state) {
                (LocomotiveState::Cold | LocomotiveState::Stopping | LocomotiveState::Complete, LocomotiveState::Running) => {
                    self.sim.trigger_start();
                    self.display_progress = 0.0;
                    self.target_progress = clamped_target;
                    self.creep_progress = 0.0;
                    self.smooth_speed = 0.0;
                    self.current_x = TrainGeometry::START_X;
                }
                (LocomotiveState::Running, LocomotiveState::Paused) => self.sim.trigger_pause(),
                (LocomotiveState::Paused, LocomotiveState::Running) => self.sim.trigger_resume(),
                (_, LocomotiveState::Stopping) => self.sim.trigger_stop(),
                (_, LocomotiveState::Complete) => self.sim.start_complete_cooldown(),
                (_, LocomotiveState::Cold) => {
                    self.display_progress = 0.0;
                    self.creep_progress = 0.0;
                    self.smooth_speed = 0.0;
                    self.sim.reset();
                }
                _ => {}
            }
            self.prev_state = state;
        }

        if (clamped_target - self.target_progress).abs() > 0.0005 {
            self.target_progress = clamped_target;
            self.time_since_update = 0.0;
            if clamped_target > self.creep_progress {
                self.creep_progress = clamped_target;
            }
        } else {
            self.time_since_update += dt;
        }

        let total_w = ui.available_width().max(520.0);
        // Python BottomBar proportions: minWidths 186 + 220 + 226 (+ gaps 12 = 644px on wide screens)
        let gauges_w = (total_w * 0.44).clamp(440.0, 648.0);
        let track_w = (total_w - gauges_w - 10.0).max(200.0);
        let bar_h = 80.0_f32;
        let scale = bar_h / TrainGeometry::BASE_HEIGHT;
        let logical_w = track_w / scale;
        let rail_y = TrainGeometry::BASE_HEIGHT - TrainGeometry::RAIL_Y_FROM_BOTTOM;
        let train_y = rail_y + TrainGeometry::TRAIN_Y_FROM_RAILS;
        let avail = (logical_w - TrainGeometry::TRAIN_LENGTH - TrainGeometry::START_X).max(0.0);

        let (new_disp, new_creep, new_speed) = if animations_enabled {
            advance_smooth_progress(
                dt,
                state,
                self.display_progress,
                self.target_progress,
                self.creep_progress,
                self.smooth_speed,
                self.time_since_update,
                0.003,
            )
        } else {
            (self.target_progress, self.target_progress, 0.0)
        };
        self.display_progress = new_disp;
        self.creep_progress = new_creep;
        self.smooth_speed = new_speed;

        let eased = apply_easing(self.display_progress, AnimationConfig::EASING_TYPE);
        let prev_x = self.current_x;
        self.current_x = (TrainGeometry::START_X + eased * avail).clamp(
            TrainGeometry::START_X,
            TrainGeometry::START_X + avail,
        );

        let is_braking = matches!(state, LocomotiveState::Paused | LocomotiveState::Stopping)
            && self.smooth_speed.abs() > 0.004;
        let intensity = if state == LocomotiveState::Cold || state == LocomotiveState::Stopping {
            LightIntensity::Medium
        } else {
            LightIntensity::from_progress(self.display_progress, state == LocomotiveState::Complete)
        };

        let frame = self.sim.step(
            dt,
            state,
            prev_x,
            self.current_x,
            train_y,
            self.wheel_angle,
            self.display_progress,
            intensity,
            is_braking,
            animations_enabled,
        );
        self.wheel_angle = frame.wheel_angle;

        let mut next_rects = LocomotiveRects::default();
        ui.horizontal(|ui| {
            let (track_rect, _) = ui.allocate_exact_size(Vec2::new(track_w, bar_h), egui::Sense::hover());
            next_rects.track = track_rect;

            let p = ui.painter_at(track_rect);
            let origin = track_rect.min;
            let body_x = frame.current_x;
            let body_y = frame.train_y + frame.bounce_y;

            // Warm boiler firebox ember glow along the rails whenever boiler is hot
            if frame.boiler_heat > 0.05 {
                let pulse = if animations_enabled {
                    0.65 + 0.35 * (ui.input(|i| i.time) as f32 * 5.2).sin()
                } else {
                    0.7
                };
                let glow_rect = Rect::from_min_max(
                    Pos2::new(track_rect.left(), track_rect.bottom() - 24.0),
                    track_rect.max,
                );
                crate::presentation::theme::draw_vertical_gradient(
                    &p,
                    glow_rect,
                    Color32::TRANSPARENT,
                    Color32::from_rgba_unmultiplied(
                        255,
                        110,
                        28,
                        (48.0 * pulse * frame.boiler_heat.clamp(0.0, 1.0)) as u8,
                    ),
                );
            }

            // Exact Python paint order (`locomotive/widget.py`)
            draw_rails(&p, origin, scale, logical_w, rail_y);
            draw_train_ground_effects(&p, origin, scale, &frame, rail_y);
            draw_light_beam(&p, origin, scale, &frame, logical_w, rail_y);
            draw_dust_particles(&p, origin, scale, &frame, logical_w);
            draw_static_hull(&p, origin, scale, body_x, body_y);
            draw_dynamic_body_details(&p, origin, scale, &frame, body_x, body_y);
            draw_headlamp(&p, origin, scale, &frame, body_x, body_y);
            draw_wheel_assembly(&p, origin, scale, &frame, body_x, body_y);
            draw_motion_gear(&p, origin, scale, &frame, body_x, body_y);
            draw_steam(&p, origin, scale, &frame);
            if !frame.smoke_particles.is_empty() {
                let tex_id = load_or_get_puff_texture(&mut self.puff_texture, ui.ctx(), "loco_smoke_puff").id();
                let mut smoke_painter = ui.ctx().layer_painter(egui::LayerId::new(
                    egui::Order::Middle,
                    egui::Id::new("loco_smoke_plume"),
                ));
                smoke_painter.set_clip_rect(ui.ctx().screen_rect());
                let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                let mut sorted = frame.smoke_particles.clone();
                sorted.sort_by(|a, b| b.y.total_cmp(&a.y));
                for sp in &sorted {
                    let age = 1.0 - sp.life;
                    let fade_in = (age / 0.14).clamp(0.0, 1.0);
                    let fade_out = sp.life.powf(0.85);
                    let alpha = (fade_in * fade_out * 180.0).clamp(0.0, 255.0) as u8;
                    if alpha == 0 {
                        continue;
                    }
                    let warm = sp.ember_glow * 14.0;
                    let r = (252.0 - age * 14.0).clamp(0.0, 255.0) as u8;
                    let g = (250.0 - age * 12.0 - warm * 0.25).clamp(0.0, 255.0) as u8;
                    let b = (255.0 - age * 8.0 - warm * 0.6).clamp(0.0, 255.0) as u8;
                    let tint = Color32::from_rgba_unmultiplied(r, g, b, alpha);
                    let center = Pos2::new(origin.x + sp.x * scale, origin.y + sp.y * scale);
                    let radius = (sp.size * scale * 1.25).max(3.0);
                    smoke_painter.image(tex_id, Rect::from_center_size(center, Vec2::splat(radius * 2.0)), uv, tint);
                }
            } else {
                draw_smoke(&p, origin, scale, &frame);
            }
            draw_sparks(&p, origin, scale, &frame);
            draw_lens_flare(&p, origin, scale, &frame, logical_w);

            // Right-side 3 digital steampunk instruments (`ХОД РЕЙСА`, `ДО СТАНЦИИ`, `ХРОНОМЕТР` 1:1)
            ui.add_space(4.0);
            let gap = 6.0_f32;
            let avail_g = (gauges_w - gap * 2.0).max(320.0);
            let w_pct = (avail_g * (186.0 / 632.0)).floor();
            let w_eta = (avail_g * (220.0 / 632.0)).floor();
            let w_clk = (avail_g - w_pct - w_eta).max(110.0);

            next_rects.percent_display =
                draw_progress_instrument(ui, self.display_progress, state == LocomotiveState::Complete, w_pct, bar_h);
            ui.add_space(gap);
            next_rects.eta_display = draw_eta_instrument(ui, eta_seconds, w_eta, bar_h);
            ui.add_space(gap);
            let now = Local::now();
            next_rects.datetime_display = draw_chronometer_instrument(ui, &now, w_clk, bar_h);
        });
        self.last_rects = next_rects;
    }
}

/// Renders the exact Python `BottomBar::paintEvent` chassis (5px top copper pipe + brass rings,
/// dark espresso gradient, side brass strips, and 4 corner rivets).
pub fn draw_bottom_bar_chrome(painter: &egui::Painter, rect: Rect) {
    draw_multi_gradient_v(
        painter,
        rect,
        &[
            (0.00, Color32::from_rgb(0x18, 0x0a, 0x02)),
            (0.40, Color32::from_rgb(0x22, 0x10, 0x04)),
            (1.00, Color32::from_rgb(0x12, 0x08, 0x02)),
        ],
    );

    let pipe_h = 5.0_f32;
    let pipe_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width(), pipe_h));
    draw_multi_gradient_v(
        painter,
        pipe_rect,
        &[
            (0.0, Color32::from_rgb(0xf0, 0xd0, 0x60)),
            (0.5, Color32::from_rgb(0xc8, 0x90, 0x28)),
            (1.0, Color32::from_rgb(0x5a, 0x38, 0x08)),
        ],
    );

    let mut rx = rect.left() + 60.0;
    while rx < rect.right() - 40.0 {
        let ring = Rect::from_min_size(Pos2::new(rx, rect.top()), Vec2::new(14.0, pipe_h));
        draw_multi_gradient_v(
            painter,
            ring,
            &[
                (0.0, Color32::from_rgb(0x0d, 0x06, 0x00)),
                (0.5, Color32::from_rgb(0xb0, 0x70, 0x20)),
                (1.0, Color32::from_rgb(0x0d, 0x06, 0x00)),
            ],
        );
        painter.rect_stroke(ring, CornerRadius::same(1), Stroke::new(0.6_f32, Color32::from_rgb(0x3a, 0x20, 0x00)), egui::StrokeKind::Inside);
        rx += 100.0;
    }

    // Side brass strips
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(rect.left(), rect.top() + pipe_h), Vec2::new(3.0, rect.height() - pipe_h)),
        0.0,
        Color32::from_rgb(0x9a, 0x6a, 0x18),
    );
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(rect.right() - 3.0, rect.top() + pipe_h), Vec2::new(3.0, rect.height() - pipe_h)),
        0.0,
        Color32::from_rgb(0x9a, 0x6a, 0x18),
    );

    // 4 Corner rivets
    for pos in [
        Pos2::new(rect.left() + 10.0, rect.top() + 12.0),
        Pos2::new(rect.right() - 10.0, rect.top() + 12.0),
        Pos2::new(rect.left() + 10.0, rect.bottom() - 8.0),
        Pos2::new(rect.right() - 10.0, rect.bottom() - 8.0),
    ] {
        draw_rivet(painter, pos, 4.5);
    }
}
