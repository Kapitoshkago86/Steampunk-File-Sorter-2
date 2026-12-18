use crate::presentation::theme::C;
use eframe::egui::{
    self, Color32, ColorImage, CursorIcon, LayerId, Order, Pos2, Rect, Shape, Stroke,
    TextureHandle, TextureOptions, Vec2,
};
use std::f32::consts::TAU;

const MAX_PARTICLES: usize = 150;
const PUFF_TEX_SIZE: usize = 64;

#[derive(Debug, Clone)]
struct CursorSteamParticle {
    pos: Pos2,
    vel: Vec2,
    base_radius: f32,
    life: f32,
    max_life: f32,
    phase: f32,
    angle: f32,
    spin: f32,
}

/// Lazily creates and caches a soft radial-lobe puff texture for volumetric steam/smoke sprites.
pub(crate) fn load_or_get_puff_texture<'a>(
    slot: &'a mut Option<TextureHandle>,
    ctx: &egui::Context,
    name: &str,
) -> &'a TextureHandle {
    slot.get_or_insert_with(|| {
        let size = PUFF_TEX_SIZE;
        let half = (size as f32 - 1.0) * 0.5;
        let mut pixels = vec![Color32::TRANSPARENT; size * size];

        for y in 0..size {
            let dy = (y as f32 - half) / half;
            for x in 0..size {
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
                pixels[y * size + x] = Color32::from_rgba_premultiplied(alpha, alpha, alpha, alpha);
            }
        }

        let image = ColorImage {
            size: [size, size],
            pixels,
        };
        ctx.load_texture(name, image, TextureOptions::LINEAR)
    })
}

/// Procedural Victorian brass & copper steampunk cursor with a rotating micro-gear,
/// copper exhaust nozzle, and volumetric curl-noise steam plume on movement.
pub struct SteampunkCursor {
    last_pos: Option<Pos2>,
    particles: Vec<CursorSteamParticle>,
    puff_texture: Option<TextureHandle>,
    spawn_accum: f32,
    gear_angle: f32,
    move_energy: f32,
    elapsed: f32,
    os_cursor_hidden: bool,
    seed: u32,
}

impl Default for SteampunkCursor {
    fn default() -> Self {
        Self {
            last_pos: None,
            particles: Vec::with_capacity(MAX_PARTICLES),
            puff_texture: None,
            spawn_accum: 0.0,
            gear_angle: 0.0,
            move_energy: 0.0,
            elapsed: 0.0,
            os_cursor_hidden: false,
            seed: 0x517c_c1b7,
        }
    }
}

impl SteampunkCursor {
    /// Returns `true` while steam particles or pointer motion cooldown are still active.
    #[must_use]
    pub fn has_active_particles(&self) -> bool {
        !self.particles.is_empty() || self.move_energy > 0.02
    }

    fn next_rand(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((self.seed >> 16) as f32) / 65535.0
    }

    pub(crate) fn ensure_puff_texture(&mut self, ctx: &egui::Context) -> &TextureHandle {
        load_or_get_puff_texture(&mut self.puff_texture, ctx, "steampunk_cursor_puff")
    }

    /// Advances cursor steam physics for a given pointer position, click state, and frame delta.
    pub fn step(
        &mut self,
        pos: Option<Pos2>,
        just_clicked: bool,
        animations_enabled: bool,
        dt: f32,
    ) {
        let dt = dt.clamp(0.001, 0.1);
        self.elapsed += dt;

        if !animations_enabled {
            self.particles.clear();
            self.move_energy = 0.0;
            self.last_pos = pos;
            return;
        }

        if let Some(curr) = pos {
            let delta = self.last_pos.map_or(Vec2::ZERO, |prev| curr - prev);
            let dist = delta.length();
            let prev_pos = self.last_pos.unwrap_or(curr);
            self.last_pos = Some(curr);

            let nozzle_offset = Vec2::new(14.0, 18.0);

            if dist > 0.4 {
                let speed_norm = (dist / (dt * 650.0)).clamp(0.18, 1.0);
                self.move_energy = (self.move_energy + speed_norm * 0.55).min(1.0);
                self.gear_angle = (self.gear_angle + dist * 0.10) % TAU;

                // Interpolate along movement segment so fast flicks produce a dense continuous ribbon
                let dir = delta / dist;
                self.spawn_accum += dist * 0.34 + 0.65;
                let count = self.spawn_accum.floor() as usize;
                self.spawn_accum -= count as f32;

                for i in 0..count {
                    let frac = if count > 1 {
                        i as f32 / (count - 1) as f32
                    } else {
                        1.0
                    };
                    let interp_nozzle = prev_pos + delta * frac + nozzle_offset;
                    self.spawn_particle(interp_nozzle, dir, speed_norm);
                }
            } else {
                self.move_energy = (self.move_energy - dt * 2.2).max(0.0);
            }

            if just_clicked {
                self.move_energy = (self.move_energy + 0.7).min(1.0);
                self.gear_angle = (self.gear_angle + 0.75) % TAU;
                let nozzle = curr + nozzle_offset;
                for i in 0..8 {
                    let a = (i as f32 / 8.0) * TAU;
                    self.spawn_particle(nozzle, Vec2::new(a.cos(), a.sin()), 0.85);
                }
            }
        } else {
            self.last_pos = None;
            self.move_energy = (self.move_energy - dt * 2.8).max(0.0);
        }

        let t_now = self.elapsed;
        for p in &mut self.particles {
            p.life += dt;
            let age = (p.life / p.max_life).clamp(0.0, 1.0);

            // Divergence-free 2D curl turbulence so steam swirls in smooth eddies
            let curl = sample_curl_noise(p.pos, t_now + p.phase);
            let drag = 1.0 - (2.4 * dt).min(0.4);
            p.vel = p.vel * drag + curl * (42.0 * dt);
            p.vel.y -= (22.0 + 14.0 * (1.0 - age)) * dt; // warm thermal buoyancy

            p.pos += p.vel * dt;
            p.angle += p.spin * dt;
        }
        self.particles.retain(|p| p.life < p.max_life);
    }

    fn spawn_particle(&mut self, nozzle: Pos2, move_dir: Vec2, energy: f32) {
        if self.particles.len() >= MAX_PARTICLES {
            self.particles.remove(0);
        }
        let r1 = self.next_rand();
        let r2 = self.next_rand();
        let r3 = self.next_rand();
        let r4 = self.next_rand();
        let r5 = self.next_rand();

        // Perpendicular spread for fuller volumetric plume width
        let perp = Vec2::new(-move_dir.y, move_dir.x);
        let spread = (r1 - 0.5) * 4.5;
        let off_x = (r2 - 0.5) * 3.0;
        let off_y = (r3 - 0.5) * 3.0;

        let jet_speed = 26.0 + 38.0 * energy;
        let vel = Vec2::new(
            -move_dir.x * jet_speed + perp.x * (r1 - 0.5) * 28.0 + 6.0,
            -move_dir.y * jet_speed + perp.y * (r1 - 0.5) * 28.0 - 20.0,
        );

        self.particles.push(CursorSteamParticle {
            pos: nozzle + perp * spread + Vec2::new(off_x, off_y),
            vel,
            base_radius: 5.5 + r4 * 4.5,
            life: 0.0,
            max_life: 0.58 + r5 * 0.48,
            phase: r3 * TAU,
            angle: r2 * TAU,
            spin: (r4 - 0.5) * 2.4,
        });
    }

    /// Updates steam physics, hides the OS cursor inside the window, and paints the
    /// steampunk brass pointer + volumetric steam plume on the top-most overlay layer.
    pub fn show(&mut self, ctx: &egui::Context, animations_enabled: bool, dt: f32) {
        let (hover_pos, primary_down, just_clicked) = ctx.input(|i| {
            (
                i.pointer.hover_pos(),
                i.pointer.primary_down(),
                i.pointer.primary_clicked(),
            )
        });

        self.step(hover_pos, just_clicked, animations_enabled, dt);

        let Some(pos) = hover_pos else {
            if self.os_cursor_hidden {
                ctx.send_viewport_cmd(egui::ViewportCommand::CursorVisible(true));
                self.os_cursor_hidden = false;
            }
            return;
        };

        if !self.os_cursor_hidden {
            ctx.send_viewport_cmd(egui::ViewportCommand::CursorVisible(false));
            self.os_cursor_hidden = true;
        }

        let requested_icon = ctx.output_mut(|o| {
            let prev = o.cursor_icon;
            if prev != CursorIcon::None {
                o.cursor_icon = CursorIcon::None;
            }
            prev
        });

        let tex_id = self.ensure_puff_texture(ctx).id();
        let painter = ctx.layer_painter(LayerId::new(
            Order::Tooltip,
            egui::Id::new("steampunk_cursor_overlay"),
        ));

        self.draw_steam_trail(&painter, tex_id);
        draw_steampunk_pointer(
            &painter,
            pos,
            self.gear_angle,
            self.move_energy,
            primary_down,
            requested_icon,
        );
    }

    fn draw_steam_trail(&self, painter: &egui::Painter, tex_id: egui::TextureId) {
        let uv_full = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        for p in &self.particles {
            let t = (p.life / p.max_life).clamp(0.0, 1.0);

            // Quick fade-in (no popping) + smooth billowing fade-out
            let fade_in = (t / 0.12).min(1.0);
            let fade_out = (1.0 - t).powf(1.65);
            let alpha = (fade_in * fade_out * 135.0).round().clamp(0.0, 255.0) as u8;
            if alpha == 0 {
                continue;
            }

            // Expansion curve: tight jet at nozzle -> 3.0x billowing cloud
            let scale = 0.65 + 2.35 * t.sqrt();
            let radius = p.base_radius * scale;

            // Color temperature: warm boiler-lit amber-ivory -> cool dispersing steam
            let warm_mix = (1.0 - t * 2.2).clamp(0.0, 1.0);
            let r = (212.0 + warm_mix * 43.0) as u8;
            let g = (206.0 + warm_mix * 20.0) as u8;
            let b = (198.0 - warm_mix * 22.0) as u8;

            // Premultiplied tint for soft radial sprite
            let a_f = alpha as f32 / 255.0;
            let tint = Color32::from_rgba_premultiplied(
                (r as f32 * a_f) as u8,
                (g as f32 * a_f) as u8,
                (b as f32 * a_f) as u8,
                alpha,
            );

            // Slight directional stretch based on spin angle
            let aspect = 1.0 + 0.14 * p.angle.sin();
            let rect = Rect::from_center_size(
                p.pos,
                Vec2::new(radius * 2.0 * aspect, radius * 2.0 / aspect),
            );
            painter.image(tex_id, rect, uv_full, tint);
        }
    }
}

/// Analytical curl of a smooth 2D potential field (divergence-free swirling eddies).
#[inline]
pub(crate) fn sample_curl_noise(pos: Pos2, t: f32) -> Vec2 {
    let x = pos.x * 0.024;
    let y = pos.y * 0.024;

    let f1_x = x + t * 1.4;
    let f1_y = y - t * 1.1;
    let dpsi_dy = -f1_x.sin() * f1_y.sin() + 0.45 * (x * 1.7 + y * 1.7 - t * 2.0).cos();
    let dpsi_dx = f1_x.cos() * f1_y.cos() + 0.45 * (x * 1.7 + y * 1.7 - t * 2.0).cos();

    Vec2::new(dpsi_dy, -dpsi_dx)
}

fn draw_steampunk_pointer(
    painter: &egui::Painter,
    pos: Pos2,
    gear_angle: f32,
    move_energy: f32,
    pressed: bool,
    icon_hint: CursorIcon,
) {
    let scale = if pressed { 0.92 } else { 1.0 };
    let pt = |dx: f32, dy: f32| -> Pos2 { pos + Vec2::new(dx * scale, dy * scale) };

    // 1. Soft drop shadow for contrast over bright or dark panels
    let shadow_offset = Vec2::new(2.0, 2.4);
    let body_pts = vec![
        pt(0.0, 0.0),   // Exact click hotspot
        pt(1.6, 19.0),  // Left wing
        pt(6.8, 14.5),  // Inner notch
        pt(12.2, 21.0), // Tail / nozzle stem
        pt(15.8, 18.4), // Right tail
        pt(10.5, 12.2), // Right shoulder
        pt(16.6, 10.4), // Right wing
    ];
    let shadow_pts: Vec<Pos2> = body_pts.iter().map(|&p| p + shadow_offset).collect();
    painter.add(Shape::convex_polygon(
        shadow_pts,
        Color32::from_rgba_unmultiplied(6, 3, 1, 145),
        Stroke::NONE,
    ));

    // 2. Flared copper exhaust nozzle at tail
    let nozzle_pts = vec![
        pt(11.0, 16.0),
        pt(14.8, 13.6),
        pt(17.6, 17.6),
        pt(13.2, 20.2),
    ];
    painter.add(Shape::convex_polygon(
        nozzle_pts,
        C::CU_MID,
        Stroke::new(1.0_f32, C::BG_ABYSS),
    ));

    // Boiler ember glow inside nozzle
    let ember_color = match icon_hint {
        CursorIcon::PointingHand => C::LED_TEAL,
        CursorIcon::Text => C::BR_GLOW,
        _ if move_energy > 0.12 || pressed => C::LED_WARM,
        _ => C::CU_BRIGHT,
    };
    if move_energy > 0.15 {
        painter.circle_filled(
            pt(15.6, 18.4),
            4.2 * scale,
            Color32::from_rgba_unmultiplied(255, 160, 48, (move_energy * 90.0) as u8),
        );
    }
    painter.circle_filled(pt(15.4, 18.2), 2.3 * scale, ember_color);

    // 3. Main pointer hull (dark burnished iron base + brass bevel)
    painter.add(Shape::convex_polygon(
        body_pts,
        C::BG_CARD,
        Stroke::new(1.4_f32, C::BR_LIGHT),
    ));

    // Inner brass highlight facet along leading edge
    let facet_pts = vec![pt(0.8, 1.6), pt(2.4, 15.6), pt(6.4, 12.2), pt(13.2, 10.0)];
    painter.add(Shape::convex_polygon(
        facet_pts,
        C::BR_BASE,
        Stroke::new(0.8_f32, C::BR_SHINE),
    ));

    // 4. Rotating 8-tooth brass micro-gear at the hilt
    let gear_center = pt(7.8, 12.0);
    let gear_r = 4.6 * scale;
    for i in 0..8 {
        let a = gear_angle + (i as f32) * (TAU / 8.0);
        let p_out = gear_center + Vec2::new(a.cos(), a.sin()) * (gear_r + 1.4 * scale);
        painter.line_segment(
            [gear_center, p_out],
            Stroke::new(1.5_f32, C::BR_LIGHT),
        );
    }
    painter.circle_filled(gear_center, gear_r * 0.72, C::CU_DARK);
    painter.circle_stroke(gear_center, gear_r * 0.72, Stroke::new(1.0_f32, C::BR_SHINE));
    painter.circle_filled(gear_center, 1.3 * scale, ember_color);

    // 5. Pinpoint glowing gold hotspot tip
    painter.circle_filled(pos, 1.7, C::TXT_GOLD);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn movement_spawns_dense_steam_and_settles_to_idle() {
        let mut cursor = SteampunkCursor::default();
        assert!(!cursor.has_active_particles());

        cursor.step(Some(Pos2::new(100.0, 100.0)), false, true, 0.016);
        cursor.step(Some(Pos2::new(180.0, 120.0)), false, true, 0.016);
        assert!(cursor.has_active_particles());
        assert!(cursor.particles.len() >= 10);
        assert!(cursor.gear_angle > 0.0);

        for _ in 0..60 {
            cursor.step(Some(Pos2::new(180.0, 120.0)), false, true, 0.05);
        }
        assert!(!cursor.has_active_particles());
    }

    #[test]
    fn disabled_animations_clears_steam() {
        let mut cursor = SteampunkCursor::default();
        cursor.step(Some(Pos2::new(10.0, 10.0)), false, true, 0.016);
        cursor.step(Some(Pos2::new(90.0, 40.0)), true, true, 0.016);
        assert!(!cursor.particles.is_empty());

        cursor.step(Some(Pos2::new(100.0, 50.0)), false, false, 0.016);
        assert!(!cursor.has_active_particles());
        assert!(cursor.particles.is_empty());
    }

    #[test]
    fn curl_noise_is_bounded_and_finite() {
        let v = sample_curl_noise(Pos2::new(250.0, 420.0), 1.5);
        assert!(v.x.is_finite() && v.y.is_finite());
        assert!(v.length() <= 3.0);
    }
}
