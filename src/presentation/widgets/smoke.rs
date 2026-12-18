use crate::presentation::theme::{C, draw_multi_gradient_v, draw_rivet, draw_vertical_gradient};
use crate::presentation::widgets::cursor::sample_curl_noise;
use eframe::egui::{
    self, Color32, ColorImage, Pos2, Rect, Stroke, TextureHandle, TextureOptions, Vec2,
};

#[derive(Debug, Clone)]
pub struct SmokeParticle {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub radius: f32,
    pub life: f32,
    pub max_life: f32,
}

#[derive(Debug, Clone)]
struct GlassBubble {
    phase: f32,
    speed: f32,
    x_norm: f32,
    radius: f32,
    section: usize,
}

/// Recessed copper & glass steam manifold row (`SmokeRowPanel`) with 90° corner elbows,
/// twin sight-glass tubes with animated water waves, rising bubbles, internal steam drift,
/// riveted brass flange collars, central clickable valve wheel, and rising steam plumes.
pub struct SmokeManifold {
    pub particles: Vec<SmokeParticle>,
    bubbles: Vec<GlassBubble>,
    puff_texture: Option<TextureHandle>,
    spawn_accum: f32,
    valve_angle: f32,
    wave_phase: f32,
    burst_timer: f32,
    seed: u32,
}

impl Default for SmokeManifold {
    fn default() -> Self {
        let mut s = Self {
            particles: Vec::new(),
            bubbles: Vec::with_capacity(120),
            puff_texture: None,
            spawn_accum: 0.0,
            valve_angle: 0.0,
            wave_phase: 0.0,
            burst_timer: 0.0,
            seed: 0x9e37_79b9,
        };
        for i in 0..120_usize {
            let r1 = s.next_rand();
            let r2 = s.next_rand();
            let r3 = s.next_rand();
            s.bubbles.push(GlassBubble {
                phase: r1,
                speed: 0.22 + r2 * 0.36,
                x_norm: 0.04 + r3 * 0.92,
                radius: 0.9 + (i % 4) as f32 * 0.55,
                section: i % 2,
            });
        }
        s
    }
}

impl SmokeManifold {
    /// Returns `true` while a manual valve burst or steam particles are still active.
    #[must_use]
    pub fn has_active_burst(&self) -> bool {
        self.burst_timer > 0.0 || !self.particles.is_empty()
    }

    fn next_rand(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((self.seed >> 16) as f32) / 65535.0
    }

    fn ensure_puff_texture(&mut self, ctx: &egui::Context) -> &TextureHandle {
        self.puff_texture.get_or_insert_with(|| {
            const SIZE: usize = 64;
            let half = (SIZE as f32 - 1.0) * 0.5;
            let mut pixels = vec![Color32::TRANSPARENT; SIZE * SIZE];
            for y in 0..SIZE {
                let dy = (y as f32 - half) / half;
                for x in 0..SIZE {
                    let dx = (x as f32 - half) / half;
                    let r = (dx * dx + dy * dy).sqrt();
                    if r >= 1.0 {
                        continue;
                    }
                    let theta = dy.atan2(dx);
                    let lobe = 1.0 - 0.10 * (3.0 * theta + 0.5).sin() - 0.06 * (5.0 * theta).cos();
                    let rn = (r / lobe).clamp(0.0, 1.0);
                    let falloff = (1.0 - rn * rn).powi(2);
                    let alpha = (falloff * 255.0).round().clamp(0.0, 255.0) as u8;
                    pixels[y * SIZE + x] = Color32::from_rgba_premultiplied(alpha, alpha, alpha, alpha);
                }
            }
            ctx.load_texture(
                "smoke_manifold_puff",
                ColorImage {
                    size: [SIZE, SIZE],
                    pixels,
                },
                TextureOptions::LINEAR,
            )
        })
    }

    pub fn update(&mut self, dt: f32, steaming: bool, width: f32) {
        let dt = dt.min(0.1);
        let active_steam = steaming || self.burst_timer > 0.0;
        if self.burst_timer > 0.0 {
            self.burst_timer = (self.burst_timer - dt).max(0.0);
        }

        self.wave_phase += dt * if steaming { 2.6 } else { 1.15 };
        let bubble_mul = if steaming { 2.4 } else { 1.0 };
        for b in &mut self.bubbles {
            b.phase = (b.phase + dt * b.speed * bubble_mul) % 1.0;
        }

        let valve_speed = if self.burst_timer > 0.0 {
            4.2
        } else if steaming {
            1.6
        } else {
            0.18
        };
        self.valve_angle += dt * valve_speed;

        // Volumetric steam plumes from curved corner elbows + riveted brass flange joints
        let spawn_rate = if active_steam { 38.0 } else { 16.0 };
        self.spawn_accum += dt * spawn_rate;
        let left_nozzle = 16.0_f32;
        let right_nozzle = width - 16.0;
        let flange_1 = width * 0.16;
        let flange_2 = width * 0.44;
        let flange_3 = width * 0.56;
        let flange_4 = width * 0.84;
        let center_nozzle = width * 0.5;
        let max_particles = if active_steam { 180 } else { 96 };

        while self.spawn_accum >= 1.0 && self.particles.len() < max_particles {
            self.spawn_accum -= 1.0;
            // Corner elbows always emit; riveted flange joints emit subtle wisps periodically
            let mut emit_points: Vec<(f32, f32)> = vec![(left_nozzle, 1.0), (right_nozzle, 1.0)];
            if self.next_rand() < 0.35 {
                let fx = match (self.next_rand() * 4.0) as usize {
                    0 => flange_1,
                    1 => flange_2,
                    2 => flange_3,
                    _ => flange_4,
                };
                emit_points.push((fx, 0.55));
            }
            if self.burst_timer > 0.0 {
                emit_points.push((center_nozzle, 1.25));
            }

            for (nx, scale) in emit_points {
                let is_left = (nx - left_nozzle).abs() < 4.0;
                let is_right = (nx - right_nozzle).abs() < 4.0;
                let outward = if is_left { 12.0 } else if is_right { -12.0 } else { 0.0 };
                let jitter_x = (self.next_rand() - 0.5) * 6.0;
                let vx = outward + (self.next_rand() - 0.5) * if active_steam { 24.0 } else { 15.0 };
                let vy = (if active_steam { -28.0 - self.next_rand() * 18.0 } else { -19.0 - self.next_rand() * 12.0 })
                    * scale;
                let radius = (if active_steam { 6.5 + self.next_rand() * 5.0 } else { 5.0 + self.next_rand() * 4.0 })
                    * scale;
                let max_life = if active_steam {
                    1.05 + self.next_rand() * 0.65
                } else {
                    0.90 + self.next_rand() * 0.55
                };
                self.particles.push(SmokeParticle {
                    x: nx + jitter_x,
                    y: 10.0,
                    vx,
                    vy,
                    radius,
                    life: 0.0,
                    max_life,
                });
            }
        }

        let t_now = self.wave_phase;
        for p in &mut self.particles {
            p.life += dt;
            let curl = sample_curl_noise(Pos2::new(p.x, p.y), t_now);
            let drag = 1.0 - (1.8 * dt).min(0.35);
            p.vx = p.vx * drag + curl.x * (36.0 * dt);
            p.vy = p.vy * drag + (curl.y * 24.0 - 16.0) * dt;
            p.x += p.vx * dt;
            p.y += p.vy * dt;
            p.radius += dt * if active_steam { 10.0 } else { 7.0 };
        }
        self.particles.retain(|p| p.life < p.max_life);
    }

    /// Renders the recessed 40px copper & sight-glass steam manifold bar with corner elbows,
    /// animated water waves, rising bubbles, internal steam, flange collars & valve wheel.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        steaming: bool,
        animations_enabled: bool,
        water_accent: Color32,
        dt: f32,
    ) -> bool {
        let width = ui.available_width().max(240.0);
        if animations_enabled {
            self.update(dt, steaming, width);
        } else {
            self.particles.clear();
        }

        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 44.0), egui::Sense::hover());
        let painter = ui.painter();

        // Dark recessed mahogany trough
        draw_vertical_gradient(
            painter,
            rect,
            Color32::from_rgb(0x14, 0x0a, 0x04),
            Color32::from_rgb(0x0c, 0x06, 0x02),
        );
        painter.line_segment(
            [rect.left_top(), rect.right_top()],
            Stroke::new(1.2_f32, C::BR_DARK),
        );
        painter.line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            Stroke::new(1.4_f32, C::BR_MID),
        );

        let y = rect.center().y;
        let pipe_half_h = 8.0_f32;
        let glass_half_h = 10.5_f32;

        // 1. Copper base pipe segments (16px tall — identical thickness to left/right vertical pipes)
        // Inset by 16px from corner elbows so curved 90-degree bends meet cleanly
        let elbow_r = 16.0_f32;
        let copper_segments = [
            (rect.left() + 16.0 + elbow_r, rect.left() + width * 0.16),
            (rect.left() + width * 0.44, rect.left() + width * 0.56),
            (rect.left() + width * 0.84, rect.right() - 16.0 - elbow_r),
        ];
        for (x0, x1) in copper_segments {
            let seg = Rect::from_min_max(Pos2::new(x0, y - pipe_half_h), Pos2::new(x1, y + pipe_half_h));
            draw_multi_gradient_v(
                painter,
                seg,
                &[
                    (0.0, C::CU_DARK),
                    (0.28, C::CU_BRIGHT),
                    (0.55, C::CU_MID),
                    (1.0, Color32::from_rgb(0x4a, 0x1e, 0x08)),
                ],
            );
            painter.line_segment(
                [Pos2::new(x0, y - 3.0), Pos2::new(x1, y - 3.0)],
                Stroke::new(1.8_f32, C::CU_BRIGHT),
            );
            // Subtle aged verdigris patina near pipe ends
            for px in [x0 + 4.0, x1 - 4.0] {
                painter.circle_filled(
                    Pos2::new(px, y + 4.0),
                    3.0,
                    Color32::from_rgba_unmultiplied(48, 128, 102, 42),
                );
            }
            painter.rect_stroke(seg, 0.0, Stroke::new(1.0_f32, C::BG_ABYSS), egui::StrokeKind::Inside);
        }

        // 2. Twin 21px quartz sight-glass tubes matching left/right vertical bubble columns
        let glass_sections = [
            (0_usize, rect.left() + width * 0.16, rect.left() + width * 0.44),
            (1_usize, rect.left() + width * 0.56, rect.left() + width * 0.84),
        ];
        for (sec_idx, x0, x1) in glass_sections {
            let glass_rect = Rect::from_min_max(
                Pos2::new(x0, y - glass_half_h),
                Pos2::new(x1, y + glass_half_h),
            );
            self.draw_sight_glass_section(
                painter,
                glass_rect,
                sec_idx,
                steaming,
                animations_enabled,
                water_accent,
            );
        }

        // 3. Smooth curved 90-degree swept copper elbows (aligned dead-center with side pipes at screen ± 22px)
        for (ex, is_left) in [(rect.left() + 16.0, true), (rect.right() - 16.0, false)] {
            let bend_center = if is_left {
                Pos2::new(ex + elbow_r, y + elbow_r)
            } else {
                Pos2::new(ex - elbow_r, y + elbow_r)
            };
            let (a0, a1) = if is_left {
                (std::f32::consts::PI, std::f32::consts::PI * 1.5)
            } else {
                (std::f32::consts::PI * 1.5, std::f32::consts::TAU)
            };
            draw_curved_copper_elbow(painter, bend_center, elbow_r, a0, a1);

            // Vertical stub from elbow bottom (y + elbow_r) to panel bottom
            if rect.bottom() > y + elbow_r {
                let drop_rect = Rect::from_min_max(
                    Pos2::new(ex - pipe_half_h, y + elbow_r),
                    Pos2::new(ex + pipe_half_h, rect.bottom()),
                );
                crate::presentation::theme::draw_horizontal_gradient(painter, drop_rect, C::CU_DARK, C::CU_MID);
                painter.line_segment(
                    [Pos2::new(ex - 3.0, y + elbow_r), Pos2::new(ex - 3.0, rect.bottom())],
                    Stroke::new(1.8_f32, C::CU_BRIGHT),
                );
                painter.rect_stroke(drop_rect, 0.0, Stroke::new(1.0_f32, C::BG_ABYSS), egui::StrokeKind::Inside);
            }

            // Flanged brass socket collars on both ends of the curved 90-degree elbow
            let horiz_x = if is_left { ex + elbow_r } else { ex - elbow_r };
            let h_collar = Rect::from_center_size(Pos2::new(horiz_x, y), Vec2::new(8.0, 22.0));
            draw_vertical_gradient(painter, h_collar, C::BR_SHINE, C::BR_DARK);
            painter.rect_stroke(h_collar, 1.5, Stroke::new(0.9_f32, C::BG_ABYSS), egui::StrokeKind::Inside);

            let v_collar = Rect::from_center_size(Pos2::new(ex, y + elbow_r), Vec2::new(22.0, 8.0));
            crate::presentation::theme::draw_horizontal_gradient(painter, v_collar, C::BR_DARK, C::BR_LIGHT);
            painter.rect_stroke(v_collar, 1.5, Stroke::new(0.9_f32, C::BG_ABYSS), egui::StrokeKind::Inside);

            // Top brass T-handle relief petcock perched above the curved bend
            let pet_x = ex + if is_left { 6.0 } else { -6.0 };
            let pet_stem = Rect::from_center_size(Pos2::new(pet_x, rect.top() + 7.0), Vec2::new(6.0, 8.0));
            painter.rect_filled(pet_stem, 1.0, C::BR_BASE);
            painter.rect_stroke(pet_stem, 1.0, Stroke::new(0.8_f32, C::BG_ABYSS), egui::StrokeKind::Inside);
            painter.line_segment(
                [Pos2::new(pet_x - 6.0, rect.top() + 3.5), Pos2::new(pet_x + 6.0, rect.top() + 3.5)],
                Stroke::new(2.2_f32, C::BR_LIGHT),
            );
            draw_rivet(painter, Pos2::new(pet_x, y + 4.0), 1.6);
        }

        // 4. Riveted 24px cast-brass pipe flange collars framing the sight-glass tubes
        for frac in [0.16_f32, 0.44, 0.56, 0.84] {
            let cx = rect.left() + width * frac;
            let collar = Rect::from_center_size(Pos2::new(cx, y), Vec2::new(11.0, 24.0));
            draw_multi_gradient_v(
                painter,
                collar,
                &[
                    (0.0, C::BR_MID),
                    (0.35, C::BR_SHINE),
                    (0.75, C::BR_BASE),
                    (1.0, C::BR_DARK),
                ],
            );
            painter.rect_stroke(collar, 2.0, Stroke::new(1.0_f32, C::BG_ABYSS), egui::StrokeKind::Inside);
            draw_rivet(painter, Pos2::new(cx, y - 7.5), 1.4);
            draw_rivet(painter, Pos2::new(cx, y + 7.5), 1.4);
        }

        // 5. Volumetric GPU soft-puff steam plumes rising from corner elbows & riveted flange joints
        let tex_id = self.ensure_puff_texture(ui.ctx()).id();
        let plume_painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new("manifold_corner_steam"),
        ));
        let uv_full = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        for p in &self.particles {
            let t = (p.life / p.max_life).clamp(0.0, 1.0);
            let fade_in = (t / 0.14).min(1.0);
            let fade_out = (1.0 - t).powf(1.65);
            let alpha = (fade_in * fade_out * 130.0).round().clamp(0.0, 255.0) as u8;
            if alpha == 0 {
                continue;
            }
            let warm_mix = (1.0 - t * 2.2).clamp(0.0, 1.0);
            let r = (212.0 + warm_mix * 43.0) as u8;
            let g = (206.0 + warm_mix * 20.0) as u8;
            let b = (198.0 - warm_mix * 22.0) as u8;
            let a_f = alpha as f32 / 255.0;
            let tint = Color32::from_rgba_premultiplied(
                (r as f32 * a_f) as u8,
                (g as f32 * a_f) as u8,
                (b as f32 * a_f) as u8,
                alpha,
            );
            let pos = Pos2::new(rect.left() + p.x, rect.top() + p.y);
            let size = Vec2::splat(p.radius * 2.0);
            plume_painter.image(tex_id, Rect::from_center_size(pos, size), uv_full, tint);
        }

        // 6. Center clickable burgundy/brass 4-spoke steam valve wheel
        let valve_center = Pos2::new(rect.center().x, y);
        let valve_rect = Rect::from_center_size(valve_center, Vec2::splat(30.0));
        let valve_resp = ui.interact(valve_rect, ui.make_persistent_id("steam_valve"), egui::Sense::click());
        let wheel_color = if valve_resp.hovered() {
            C::LED_WARM
        } else {
            Color32::from_rgb(0xb8, 0x2a, 0x16)
        };
        painter.circle_filled(valve_center, 14.0, Color32::from_rgb(0x2a, 0x16, 0x08));
        painter.circle_stroke(valve_center, 12.0, Stroke::new(3.5_f32, wheel_color));
        painter.circle_stroke(valve_center, 13.8, Stroke::new(0.9_f32, C::BR_BASE));
        for i in 0..4 {
            let a = self.valve_angle + (i as f32) * std::f32::consts::FRAC_PI_2;
            painter.line_segment(
                [valve_center, valve_center + Vec2::angled(a) * 11.0],
                Stroke::new(2.0_f32, C::BR_BASE),
            );
        }
        draw_rivet(painter, valve_center, 3.6);

        let clicked = valve_resp.clicked();
        if clicked && animations_enabled {
            self.burst_timer = 0.85;
        }
        let _ = valve_resp.on_hover_text(
            "Паровой коллектор со смотровыми трубками — нажмите на вентиль для сброса пара и проверки давления",
        );
        clicked
    }

    fn draw_sight_glass_section(
        &self,
        painter: &egui::Painter,
        glass_rect: Rect,
        section_idx: usize,
        steaming: bool,
        animations_enabled: bool,
        water_accent: Color32,
    ) {
        // Dark quartz-glass interior
        draw_vertical_gradient(
            painter,
            glass_rect,
            Color32::from_rgb(0x09, 0x14, 0x16),
            Color32::from_rgb(0x06, 0x0d, 0x10),
        );

        // Full-height illuminated water column matching side bubble columns & reactive stage color
        let clipped = painter.with_clip_rect(glass_rect.shrink(0.8));
        let w = glass_rect.width().max(20.0);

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

        // Left & right internal end-cap illumination glow
        let glow_w = 48.0_f32.min(w * 0.25);
        let glow_col = Color32::from_rgba_unmultiplied(
            water_accent.r().saturating_add(70),
            water_accent.g().saturating_add(70),
            water_accent.b().saturating_add(70),
            95,
        );
        crate::presentation::theme::draw_horizontal_gradient(
            &clipped,
            Rect::from_min_max(glass_rect.left_top(), Pos2::new(glass_rect.left() + glow_w, glass_rect.bottom())),
            glow_col,
            Color32::TRANSPARENT,
        );
        crate::presentation::theme::draw_horizontal_gradient(
            &clipped,
            Rect::from_min_max(Pos2::new(glass_rect.right() - glow_w, glass_rect.top()), glass_rect.right_bottom()),
            Color32::TRANSPARENT,
            glow_col,
        );

        // Clockwise flow shimmer bands (left -> right)
        if animations_enabled {
            let spacing = 42.0_f32;
            let phase_px = (self.wave_phase * 18.0).rem_euclid(spacing);
            let mut sx = glass_rect.left() - spacing + phase_px;
            while sx < glass_rect.right() + spacing {
                clipped.line_segment(
                    [
                        Pos2::new(sx, glass_rect.top() + 2.0),
                        Pos2::new(sx + 7.0, glass_rect.bottom() - 2.0),
                    ],
                    Stroke::new(2.0_f32, Color32::from_rgba_unmultiplied(150, 250, 240, 55)),
                );
                sx += spacing;
            }
        }

        // Dense clockwise circulating bubbles (left -> right) matching side columns
        if animations_enabled {
            for b in &self.bubbles {
                if b.section != section_idx {
                    continue;
                }
                let flow_x = (b.x_norm + b.phase) % 1.0;
                let bx = glass_rect.left() + flow_x * w;
                let by = glass_rect.top()
                    + 3.0
                    + (glass_rect.height() - 6.0) * (0.18 + 0.64 * ((b.x_norm * 7.3) % 1.0))
                    + (self.wave_phase * 2.4 + b.phase * std::f32::consts::TAU).sin() * 2.2;
                let pos = Pos2::new(bx, by);
                let alpha = if steaming { 235 } else { 190 };
                clipped.circle_filled(
                    pos,
                    b.radius,
                    Color32::from_rgba_unmultiplied(195, 252, 245, alpha),
                );
                clipped.circle_filled(
                    pos - Vec2::splat(b.radius * 0.35),
                    (b.radius * 0.42).max(0.6),
                    Color32::from_rgba_unmultiplied(255, 255, 255, alpha),
                );
            }
        }

        // Cylindrical quartz-glass specular highlight & brass protective guard rings
        clipped.line_segment(
            [
                Pos2::new(glass_rect.left() + 2.0, glass_rect.top() + 3.0),
                Pos2::new(glass_rect.right() - 2.0, glass_rect.top() + 3.0),
            ],
            Stroke::new(1.6_f32, Color32::from_rgba_unmultiplied(230, 252, 255, 130)),
        );
        painter.rect_stroke(
            glass_rect,
            2.0,
            Stroke::new(1.1_f32, C::BR_MID),
            egui::StrokeKind::Inside,
        );
        // Brass protective cage tie-rods spanning across the glass tube
        for ry in [glass_rect.top() + 1.0, glass_rect.bottom() - 1.0] {
            painter.line_segment(
                [Pos2::new(glass_rect.left(), ry), Pos2::new(glass_rect.right(), ry)],
                Stroke::new(1.1_f32, C::BR_BASE),
            );
        }
        for frac in [0.33_f32, 0.67] {
            let gx = glass_rect.left() + w * frac;
            let ring = Rect::from_center_size(Pos2::new(gx, glass_rect.center().y), Vec2::new(5.0, 22.0));
            draw_vertical_gradient(painter, ring, C::BR_LIGHT, C::BR_MID);
            painter.rect_stroke(ring, 1.0, Stroke::new(0.8_f32, C::BG_ABYSS), egui::StrokeKind::Inside);
        }
    }
}

/// Renders a smooth curved 90-degree swept copper pipe elbow with layered metallic shading.
pub(crate) fn draw_curved_copper_elbow(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    start_angle: f32,
    end_angle: f32,
) {
    const SEGMENTS: usize = 12;
    let pts: Vec<Pos2> = (0..=SEGMENTS)
        .map(|i| {
            let t = i as f32 / SEGMENTS as f32;
            let a = start_angle + (end_angle - start_angle) * t;
            center + Vec2::new(a.cos(), a.sin()) * radius
        })
        .collect();

    painter.add(egui::Shape::line(pts.clone(), Stroke::new(18.0_f32, C::BG_ABYSS)));
    painter.add(egui::Shape::line(pts.clone(), Stroke::new(16.0_f32, C::CU_DARK)));
    painter.add(egui::Shape::line(pts.clone(), Stroke::new(10.5_f32, C::CU_MID)));
    painter.add(egui::Shape::line(pts.clone(), Stroke::new(4.2_f32, C::CU_BRIGHT)));
    painter.add(egui::Shape::line(pts, Stroke::new(1.2_f32, C::BR_SHINE)));
}
