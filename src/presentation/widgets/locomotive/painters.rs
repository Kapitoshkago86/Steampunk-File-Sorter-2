use crate::presentation::widgets::locomotive::config::{
    AnimationConfig, LightIntensity, LocoColors, TrainGeometry,
};
use crate::presentation::widgets::locomotive::kinematics::LocomotiveFrameState;
use eframe::egui::{
    self, Color32, CornerRadius, FontId, Mesh, Pos2, Rect, Shape, Stroke, Vec2,
    epaint::{PathShape, Vertex},
};
use std::f32::consts::PI;

struct Canvas<'a> {
    p: &'a egui::Painter,
    origin: Pos2,
    scale: f32,
}

impl<'a> Canvas<'a> {
    #[inline]
    fn pt(&self, x: f32, y: f32) -> Pos2 {
        Pos2::new(self.origin.x + x * self.scale, self.origin.y + y * self.scale)
    }

    #[inline]
    fn stroke(&self, color: Color32, width: f32) -> Stroke {
        Stroke::new((width * self.scale).max(0.6), color)
    }

    #[inline]
    fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.pt(x, y), Vec2::new(w * self.scale, h * self.scale))
    }

    #[inline]
    fn rrect_filled(&self, x: f32, y: f32, w: f32, h: f32, r: f32, fill: Color32) {
        self.p.rect_filled(
            self.rect(x, y, w, h),
            CornerRadius::same((r * self.scale).round().clamp(0.0, 255.0) as u8),
            fill,
        );
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn rrect_stroke(&self, x: f32, y: f32, w: f32, h: f32, r: f32, color: Color32, width: f32) {
        self.p.rect_stroke(
            self.rect(x, y, w, h),
            CornerRadius::same((r * self.scale).round().clamp(0.0, 255.0) as u8),
            self.stroke(color, width),
            egui::StrokeKind::Middle,
        );
    }

    #[inline]
    fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32, color: Color32, width: f32) {
        self.p.line_segment([self.pt(x1, y1), self.pt(x2, y2)], self.stroke(color, width));
    }

    #[inline]
    fn circle_filled(&self, cx: f32, cy: f32, r: f32, color: Color32) {
        self.p.circle_filled(self.pt(cx, cy), (r * self.scale).max(0.5), color);
    }

    #[inline]
    fn circle_stroke(&self, cx: f32, cy: f32, r: f32, color: Color32, width: f32) {
        self.p.circle_stroke(self.pt(cx, cy), (r * self.scale).max(0.5), self.stroke(color, width));
    }

    fn fill_linear_v(&self, x: f32, y: f32, w: f32, h: f32, stops: &[(f32, Color32)]) {
        self.fill_rrect_linear_v(x, y, w, h, 0.0, 0.0, stops);
    }

    fn fill_linear_h(&self, x: f32, y: f32, w: f32, h: f32, stops: &[(f32, Color32)]) {
        self.fill_rrect_linear_h(x, y, w, h, 0.0, 0.0, stops);
    }

    #[allow(clippy::too_many_arguments)]
    fn fill_rrect_linear_v(&self, x: f32, y: f32, w: f32, h: f32, rx: f32, ry: f32, stops: &[(f32, Color32)]) {
        if w <= 0.0 || h <= 0.0 || stops.len() < 2 {
            return;
        }
        let rx = rx.min(w * 0.5).max(0.0);
        let ry = ry.min(h * 0.5).max(0.0);
        let mut ts: Vec<f32> = stops.iter().map(|s| s.0.clamp(0.0, 1.0)).collect();
        if rx > 0.0 && ry > 0.0 {
            let steps = 7usize;
            for i in 0..=steps {
                let f = i as f32 / steps as f32;
                ts.push((f * ry / h).clamp(0.0, 1.0));
                ts.push((1.0 - f * ry / h).clamp(0.0, 1.0));
            }
        }
        ts.sort_by(|a, b| a.total_cmp(b));
        ts.dedup_by(|a, b| (*a - *b).abs() < 1e-4);

        let mut mesh = Mesh::default();
        for &t in &ts {
            let ly = t * h;
            let inset = if rx > 0.0 && ry > 0.0 {
                if ly < ry {
                    let dy = ry - ly;
                    rx * (1.0 - (1.0 - (dy / ry).powi(2)).max(0.0).sqrt())
                } else if ly > h - ry {
                    let dy = ly - (h - ry);
                    rx * (1.0 - (1.0 - (dy / ry).powi(2)).max(0.0).sqrt())
                } else {
                    0.0
                }
            } else {
                0.0
            };
            let col = sample_stops(stops, t);
            let py = self.origin.y + (y + ly) * self.scale;
            let px0 = self.origin.x + (x + inset) * self.scale;
            let px1 = self.origin.x + (x + w - inset) * self.scale;
            mesh.vertices.push(Vertex { pos: Pos2::new(px0, py), uv: Pos2::ZERO, color: col });
            mesh.vertices.push(Vertex { pos: Pos2::new(px1, py), uv: Pos2::ZERO, color: col });
        }
        for i in 0..ts.len().saturating_sub(1) {
            let base = (i * 2) as u32;
            mesh.indices.extend_from_slice(&[base, base + 1, base + 2, base + 1, base + 3, base + 2]);
        }
        self.p.add(Shape::mesh(mesh));
    }

    #[allow(clippy::too_many_arguments)]
    fn fill_rrect_linear_h(&self, x: f32, y: f32, w: f32, h: f32, rx: f32, ry: f32, stops: &[(f32, Color32)]) {
        if w <= 0.0 || h <= 0.0 || stops.len() < 2 {
            return;
        }
        let rx = rx.min(w * 0.5).max(0.0);
        let ry = ry.min(h * 0.5).max(0.0);
        let mut ts: Vec<f32> = stops.iter().map(|s| s.0.clamp(0.0, 1.0)).collect();
        if rx > 0.0 && ry > 0.0 {
            let steps = 7usize;
            for i in 0..=steps {
                let f = i as f32 / steps as f32;
                ts.push((f * rx / w).clamp(0.0, 1.0));
                ts.push((1.0 - f * rx / w).clamp(0.0, 1.0));
            }
        }
        ts.sort_by(|a, b| a.total_cmp(b));
        ts.dedup_by(|a, b| (*a - *b).abs() < 1e-4);

        let mut mesh = Mesh::default();
        for &t in &ts {
            let lx = t * w;
            let inset = if rx > 0.0 && ry > 0.0 {
                if lx < rx {
                    let dx = rx - lx;
                    ry * (1.0 - (1.0 - (dx / rx).powi(2)).max(0.0).sqrt())
                } else if lx > w - rx {
                    let dx = lx - (w - rx);
                    ry * (1.0 - (1.0 - (dx / rx).powi(2)).max(0.0).sqrt())
                } else {
                    0.0
                }
            } else {
                0.0
            };
            let col = sample_stops(stops, t);
            let px = self.origin.x + (x + lx) * self.scale;
            let py0 = self.origin.y + (y + inset) * self.scale;
            let py1 = self.origin.y + (y + h - inset) * self.scale;
            mesh.vertices.push(Vertex { pos: Pos2::new(px, py0), uv: Pos2::ZERO, color: col });
            mesh.vertices.push(Vertex { pos: Pos2::new(px, py1), uv: Pos2::ZERO, color: col });
        }
        for i in 0..ts.len().saturating_sub(1) {
            let base = (i * 2) as u32;
            mesh.indices.extend_from_slice(&[base, base + 1, base + 2, base + 1, base + 3, base + 2]);
        }
        self.p.add(Shape::mesh(mesh));
    }

    fn fill_radial_ellipse(&self, cx: f32, cy: f32, rx: f32, ry: f32, stops: &[(f32, Color32)], segs: usize) {
        if rx <= 0.05 || ry <= 0.05 || stops.is_empty() {
            return;
        }
        let mut mesh = Mesh::default();
        let center_pt = self.pt(cx, cy);
        mesh.vertices.push(Vertex { pos: center_pt, uv: Pos2::ZERO, color: stops[0].1 });

        let mut prev_ring_start: u32 = 0;
        let rings = &stops[1..];
        if rings.is_empty() {
            return;
        }
        for (ri, &(t, col)) in rings.iter().enumerate() {
            let ring_start = mesh.vertices.len() as u32;
            for s in 0..segs {
                let a = (s as f32 / segs as f32) * PI * 2.0;
                let px = center_pt.x + rx * t * self.scale * a.cos();
                let py = center_pt.y + ry * t * self.scale * a.sin();
                mesh.vertices.push(Vertex { pos: Pos2::new(px, py), uv: Pos2::ZERO, color: col });
            }
            if ri == 0 {
                for s in 0..segs {
                    let next = (s + 1) % segs;
                    mesh.indices.extend_from_slice(&[0, ring_start + s as u32, ring_start + next as u32]);
                }
            } else {
                for s in 0..segs {
                    let next = (s + 1) % segs;
                    let i0 = prev_ring_start + s as u32;
                    let i1 = prev_ring_start + next as u32;
                    let o0 = ring_start + s as u32;
                    let o1 = ring_start + next as u32;
                    mesh.indices.extend_from_slice(&[i0, o0, o1, i0, o1, i1]);
                }
            }
            prev_ring_start = ring_start;
        }
        self.p.add(Shape::mesh(mesh));
    }

    fn fill_polygon(&self, pts: &[(f32, f32)], fill: Color32, stroke: Option<(Color32, f32)>) {
        let mapped: Vec<Pos2> = pts.iter().map(|&(px, py)| self.pt(px, py)).collect();
        let st = stroke.map(|(c, w)| self.stroke(c, w)).unwrap_or(Stroke::NONE);
        self.p.add(Shape::convex_polygon(mapped, fill, st));
    }

    fn path_stroke(&self, pts: &[(f32, f32)], closed: bool, color: Color32, width: f32) {
        let mapped: Vec<Pos2> = pts.iter().map(|&(px, py)| self.pt(px, py)).collect();
        if closed {
            self.p.add(Shape::closed_line(mapped, self.stroke(color, width)));
        } else {
            self.p.add(Shape::line(mapped, self.stroke(color, width)));
        }
    }

    fn path_filled(&self, pts: &[(f32, f32)], fill: Color32, stroke: Option<(Color32, f32)>) {
        let mapped: Vec<Pos2> = pts.iter().map(|&(px, py)| self.pt(px, py)).collect();
        let st = stroke.map(|(c, w)| self.stroke(c, w)).unwrap_or(Stroke::NONE);
        let mut shape = PathShape::convex_polygon(mapped, fill, st);
        shape.closed = true;
        self.p.add(Shape::Path(shape));
    }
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

fn quad_bezier_pts(p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), steps: usize) -> Vec<(f32, f32)> {
    let mut out = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let mt = 1.0 - t;
        let x = mt * mt * p0.0 + 2.0 * mt * t * p1.0 + t * t * p2.0;
        let y = mt * mt * p0.1 + 2.0 * mt * t * p1.1 + t * t * p2.1;
        out.push((x, y));
    }
    out
}

fn arc_pts(cx: f32, cy: f32, rx: f32, ry: f32, start_deg: f32, span_deg: f32, steps: usize) -> Vec<(f32, f32)> {
    let mut out = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let deg = start_deg + span_deg * (i as f32 / steps as f32);
        let rad = deg.to_radians();
        // Screen Y points down; negate sin so 0..180 arches upward like Qt's counter-clockwise drawArc
        out.push((cx + rx * rad.cos(), cy - ry * rad.sin()));
    }
    out
}

#[inline]
fn wheel_center_y(base_y: f32, radius: f32) -> f32 {
    base_y + TrainGeometry::RAIL_TOUCH_Y_OFFSET - radius
}

/// Renders sleepers, bolts, rails, and ballast (`track_painter.py` 1:1).
pub fn draw_rails(painter: &egui::Painter, origin: Pos2, scale: f32, logical_width: f32, rail_y: f32) {
    if logical_width <= 20.0 {
        return;
    }
    let c = Canvas { p: painter, origin, scale };

    // Ballast embankment shadow
    c.fill_linear_v(
        8.0,
        rail_y - 12.0,
        logical_width - 16.0,
        34.0,
        &[
            (0.0, Color32::from_rgba_unmultiplied(12, 8, 5, 0)),
            (0.3, Color32::from_rgba_unmultiplied(18, 12, 8, 85)),
            (0.7, Color32::from_rgba_unmultiplied(18, 12, 8, 85)),
            (1.0, Color32::from_rgba_unmultiplied(12, 8, 5, 0)),
        ],
    );

    // Sleepers
    let mut sx = 25.0;
    while sx < logical_width {
        c.fill_rrect_linear_v(sx - 20.0, rail_y - 8.0, TrainGeometry::SLEEPER_WIDTH, TrainGeometry::SLEEPER_HEIGHT, 3.0, 3.0, &[
            (0.0, Color32::from_rgb(0x3a, 0x18, 0x08)),
            (0.3, Color32::from_rgb(0x5a, 0x34, 0x18)),
            (0.7, Color32::from_rgb(0x4a, 0x28, 0x10)),
            (1.0, Color32::from_rgb(0x2a, 0x10, 0x08)),
        ]);
        c.rrect_stroke(
            sx - 20.0,
            rail_y - 8.0,
            TrainGeometry::SLEEPER_WIDTH,
            TrainGeometry::SLEEPER_HEIGHT,
            3.0,
            Color32::from_rgb(0x1a, 0x08, 0x08),
            1.0,
        );
        for bx_off in [-12.0, 12.0] {
            c.circle_filled(sx + bx_off, rail_y, 2.6, LocoColors::BR_BASE);
            c.circle_filled(sx + bx_off - 0.5, rail_y - 0.5, 1.2, LocoColors::BR_LIGHT);
            c.line(sx + bx_off - 2.0, rail_y, sx + bx_off + 2.0, rail_y, LocoColors::BR_DARK, 1.2);
        }
        sx += TrainGeometry::SLEEPER_SPACING as f32;
    }

    // Dual steel rails + head highlights
    for offset in [-14.0, 14.0] {
        let ry = rail_y + offset;
        c.fill_linear_v(10.0, ry - 3.5, logical_width - 20.0, TrainGeometry::RAIL_THICKNESS, &[
            (0.0, LocoColors::FE_DARK),
            (0.15, LocoColors::FE_MID),
            (0.85, LocoColors::FE_MID),
            (1.0, LocoColors::FE_DARK),
        ]);
        c.line(10.0, ry - 3.0, logical_width - 10.0, ry - 3.0, LocoColors::FE_LIGHT, 1.8);
    }
}

pub fn draw_train_ground_effects(
    painter: &egui::Painter,
    origin: Pos2,
    scale: f32,
    state: &LocomotiveFrameState,
    rail_y: f32,
) {
    let c = Canvas { p: painter, origin, scale };
    let x = state.current_x;

    // Ground shadow under locomotive
    c.fill_linear_v(x + 12.0, rail_y + 2.0, TrainGeometry::TRAIN_LENGTH - 26.0, 22.0, &[
        (0.0, Color32::from_rgba_unmultiplied(0, 0, 0, 95)),
        (0.6, Color32::from_rgba_unmultiplied(0, 0, 0, 60)),
        (1.0, Color32::from_rgba_unmultiplied(0, 0, 0, 0)),
    ]);

    // Warm firebox glow cast onto sleepers below tender
    if state.fire_intensity > 0.02 {
        let fx = x + TrainGeometry::TENDER_X_OFFSET + TrainGeometry::TENDER_WIDTH * 0.5;
        let fy = rail_y + 10.0;
        let alpha = (72.0 * state.fire_intensity).clamp(0.0, 255.0) as u8;
        c.fill_radial_ellipse(
            fx,
            fy,
            40.0,
            18.0,
            &[
                (0.0, Color32::from_rgba_unmultiplied(255, 125, 30, alpha)),
                (0.5, Color32::from_rgba_unmultiplied(220, 65, 10, alpha / 2)),
                (1.0, Color32::from_rgba_unmultiplied(180, 30, 0, 0)),
            ],
            20,
        );
    }
}

pub fn draw_light_beam(
    painter: &egui::Painter,
    origin: Pos2,
    scale: f32,
    state: &LocomotiveFrameState,
    logical_width: f32,
    rail_y: f32,
) {
    let headlamp = &state.headlamp;
    if !headlamp.enabled || headlamp.intensity <= 0.01 {
        return;
    }
    let y = state.train_y + state.bounce_y;
    let lamp_x = state.current_x + TrainGeometry::HEADLAMP_LENS_X_OFFSET;
    let lamp_y = y + TrainGeometry::HEADLAMP_Y_OFFSET;
    let beam_length = headlamp.beam_length.min(logical_width - lamp_x - 10.0);
    if beam_length <= 0.0 {
        return;
    }

    let c = Canvas { p: painter, origin, scale };
    let intensity = headlamp.intensity;
    let lc = headlamp.color;

    // Multi-stop feathered volumetric light beam (vertical + horizontal soft falloff)
    let beam_stops: [(f32, u8); 5] = [
        (0.0, (128.0 * intensity).clamp(0.0, 255.0) as u8),
        (0.18, (70.0 * intensity).clamp(0.0, 255.0) as u8),
        (0.45, (30.0 * intensity).clamp(0.0, 255.0) as u8),
        (0.75, (9.0 * intensity).clamp(0.0, 255.0) as u8),
        (1.0, 0),
    ];
    let v_profile: [(f32, f32); 5] = [
        (-1.40, 0.0),
        (-0.48, 0.68),
        (0.0, 1.0),
        (0.48, 0.68),
        (1.40, 0.0),
    ];
    let mut mesh = Mesh::default();
    for &(t, a) in &beam_stops {
        let bx = lamp_x + beam_length * t;
        let half_w = 0.5 * (headlamp.beam_width_start + (headlamp.beam_width_end - headlamp.beam_width_start) * t);
        for &(vy_mul, va_mul) in &v_profile {
            let va = ((a as f32) * va_mul).clamp(0.0, 255.0) as u8;
            let col = Color32::from_rgba_unmultiplied(lc.r(), lc.g(), lc.b(), va);
            mesh.vertices.push(Vertex {
                pos: c.pt(bx, lamp_y + half_w * vy_mul),
                uv: Pos2::ZERO,
                color: col,
            });
        }
    }
    let cols_per_slice = v_profile.len() as u32;
    for i in 0..beam_stops.len() - 1 {
        let base = (i as u32) * cols_per_slice;
        let next = base + cols_per_slice;
        for j in 0..(cols_per_slice - 1) {
            mesh.indices.extend_from_slice(&[
                base + j,
                base + j + 1,
                next + j,
                base + j + 1,
                next + j + 1,
                next + j,
            ]);
        }
    }
    painter.add(Shape::mesh(mesh));

    // Soft spotlight ellipse on rails ahead
    let rail_spot_x = lamp_x + beam_length * 0.45;
    let rail_spot_rx = (beam_length * 0.48).max(28.0);
    c.fill_radial_ellipse(
        rail_spot_x,
        rail_y + 4.0,
        rail_spot_rx,
        18.0,
        &[
            (0.0, Color32::from_rgba_unmultiplied(lc.r(), lc.g(), lc.b(), (34.0 * intensity).clamp(0.0, 255.0) as u8)),
            (0.55, Color32::from_rgba_unmultiplied(lc.r(), lc.g(), lc.b(), (14.0 * intensity).clamp(0.0, 255.0) as u8)),
            (1.0, Color32::from_rgba_unmultiplied(lc.r(), lc.g(), lc.b(), 0)),
        ],
        20,
    );

    // Lens radial halo
    let glow_r = 34.0 * intensity;
    c.fill_radial_ellipse(
        lamp_x,
        lamp_y,
        glow_r,
        glow_r,
        &[
            (0.0, Color32::from_rgba_unmultiplied(lc.r(), lc.g(), lc.b(), (90.0 * intensity).clamp(0.0, 255.0) as u8)),
            (0.45, Color32::from_rgba_unmultiplied(lc.r(), lc.g(), lc.b(), (42.0 * intensity).clamp(0.0, 255.0) as u8)),
            (1.0, Color32::from_rgba_unmultiplied(lc.r(), lc.g(), lc.b(), 0)),
        ],
        18,
    );

    if state.light_intensity_level == LightIntensity::Maximum {
        let pulse = ((state.elapsed_time * 5.0).sin() + 1.0) * 0.5;
        let pr = 40.0 + pulse * 20.0;
        let pa = (50.0 * intensity * (1.0 - pulse * 0.5)).clamp(0.0, 255.0) as u8;
        c.fill_radial_ellipse(
            lamp_x,
            lamp_y,
            pr,
            pr,
            &[
                (0.0, Color32::from_rgba_unmultiplied(255, 255, 200, 0)),
                (0.5, Color32::from_rgba_unmultiplied(255, 255, 180, pa)),
                (1.0, Color32::from_rgba_unmultiplied(255, 255, 150, 0)),
            ],
            18,
        );
    }
}

pub fn draw_dust_particles(
    painter: &egui::Painter,
    origin: Pos2,
    scale: f32,
    state: &LocomotiveFrameState,
    logical_width: f32,
) {
    let headlamp = &state.headlamp;
    if !headlamp.enabled || !headlamp.dust_enabled || headlamp.intensity <= 0.1 {
        return;
    }
    let y = state.train_y + state.bounce_y;
    let lamp_x = state.current_x + TrainGeometry::HEADLAMP_LENS_X_OFFSET;
    let lamp_y = y + TrainGeometry::HEADLAMP_Y_OFFSET;
    let beam_length = headlamp.beam_length.min(logical_width - lamp_x - 10.0);
    if beam_length <= 0.0 {
        return;
    }
    let c = Canvas { p: painter, origin, scale };
    let lc = headlamp.color;
    for p in &state.dust_particles {
        let px = lamp_x + beam_length * p.beam_t;
        let local_w = headlamp.beam_width_start + (headlamp.beam_width_end - headlamp.beam_width_start) * p.beam_t;
        let py = lamp_y + p.lateral_ratio * local_w;
        let alpha = (130.0 * headlamp.intensity * p.life).clamp(0.0, 255.0) as u8;
        c.circle_filled(px, py, p.size, Color32::from_rgba_unmultiplied(lc.r(), lc.g(), lc.b(), alpha));
    }
}

pub fn draw_static_hull(painter: &egui::Painter, origin: Pos2, scale: f32, x: f32, y: f32) {
    let c = Canvas { p: painter, origin, scale };
    draw_running_board(&c, x, y);
    draw_cab(&c, x, y);
    draw_tender_hull(&c, x, y);
    draw_boiler(&c, x, y);
    draw_top_fittings_static(&c, x, y);
    draw_chimney(&c, x, y);
    draw_cowcatcher(&c, x, y);
}

fn draw_running_board(c: &Canvas<'_>, x: f32, y: f32) {
    let bx = x + TrainGeometry::BOILER_X_OFFSET;
    let fy = y + 88.0;
    let fw = TrainGeometry::BOILER_WIDTH + 30.0;
    c.fill_linear_v(bx - 10.0, fy, fw, 8.0, &[
        (0.0, LocoColors::WD_BASE),
        (0.5, LocoColors::WD_MID),
        (1.0, LocoColors::WD_DARK),
    ]);
    c.rrect_stroke(bx - 10.0, fy, fw, 8.0, 0.0, LocoColors::WD_DARK, 2.0);
    c.line(bx - 10.0, fy, bx - 10.0 + fw, fy, LocoColors::BR_BASE, 1.5);
    c.line(bx - 10.0, fy + 8.0, bx - 10.0 + fw, fy + 8.0, LocoColors::BR_BASE, 1.5);
}

fn draw_cab(c: &Canvas<'_>, x: f32, y: f32) {
    let (cx, cw, ch) = (x, TrainGeometry::CAB_WIDTH, TrainGeometry::CAB_HEIGHT);
    c.fill_linear_h(cx, y, cw, ch, &[
        (0.00, LocoColors::WD_DARK),
        (0.12, LocoColors::WD_MID),
        (0.50, LocoColors::WD_BASE),
        (0.88, LocoColors::WD_MID),
        (1.00, LocoColors::WD_DARK),
    ]);
    c.rrect_stroke(cx, y, cw, ch, 0.0, LocoColors::WD_DEEP, 2.5);

    // Horizontal wood grain lines
    let grain = Color32::from_rgba_unmultiplied(30, 12, 4, 25);
    let mut gy = y + 3.0;
    while gy < y + ch {
        c.line(cx + 1.0, gy, cx + cw - 1.0, gy, grain, 0.7);
        gy += 5.0;
    }

    // Overhanging roof with triple cornice bevel
    let (ovh, roof_h) = (6.0, 11.0);
    c.fill_linear_v(cx - ovh, y - roof_h, cw + ovh * 2.0, roof_h, &[
        (0.0, LocoColors::BR_BASE),
        (0.5, LocoColors::BR_MID),
        (1.0, LocoColors::BR_DARK),
    ]);
    c.rrect_stroke(cx - ovh, y - roof_h, cw + ovh * 2.0, roof_h, 0.0, LocoColors::BR_DARK, 2.0);
    c.line(cx - ovh, y - roof_h, cx + cw + ovh, y - roof_h, LocoColors::BR_SHINE, 2.5);
    c.line(cx - ovh, y - roof_h + 1.0, cx + cw + ovh, y - roof_h + 1.0, LocoColors::BR_LIGHT, 1.2);
    c.line(cx - ovh, y, cx + cw + ovh, y, LocoColors::BR_BASE, 2.0);

    // Golden frame & mullions
    c.rrect_stroke(cx + 1.0, y + 1.0, cw - 2.0, ch - 2.0, 0.0, LocoColors::BR_BASE, 2.2);
    c.line(cx + cw * 0.5, y + 2.0, cx + cw * 0.5, y + ch - 2.0, LocoColors::BR_MID, 2.0);
    for off in [8.0, 36.0, 63.0] {
        c.line(cx + 2.0, y + off, cx + cw - 2.0, y + off, LocoColors::BR_BASE, 1.8);
    }

    // 2 Glass windows
    let (ww, wh) = (22.0, 24.0);
    for wx in [cx + 4.0, cx + 33.0] {
        let wy = y + 10.0;
        c.fill_linear_v(wx, wy, ww, wh, &[
            (0.0, Color32::from_rgba_unmultiplied(155, 200, 240, 165)),
            (0.5, Color32::from_rgba_unmultiplied(110, 155, 205, 175)),
            (1.0, Color32::from_rgba_unmultiplied(80, 125, 180, 185)),
        ]);
        c.rrect_filled(wx + 2.0, wy + 2.0, ww * 0.5 - 2.0, 5.0, 0.0, Color32::from_rgba_unmultiplied(255, 255, 255, 35));
        c.rrect_stroke(wx, wy, ww, wh, 0.0, LocoColors::BR_BASE, 2.5);
        c.line(wx + ww * 0.5, wy + 2.0, wx + ww * 0.5, wy + wh - 2.0, LocoColors::BR_MID, 1.5);
        c.line(wx + 2.0, wy + wh * 0.5, wx + ww - 2.0, wy + wh * 0.5, LocoColors::BR_MID, 1.5);
    }

    // 2 Decorative medallion rosette panels
    for px in [cx + 4.0, cx + 33.0] {
        c.fill_linear_v(px, y + 38.0, 22.0, 22.0, &[
            (0.0, Color32::from_rgb(0x3a, 0x1a, 0x08)),
            (1.0, Color32::from_rgb(0x21, 0x0f, 0x04)),
        ]);
        c.rrect_stroke(px, y + 38.0, 22.0, 22.0, 0.0, LocoColors::BR_BASE, 1.5);
        let (rcx, rcy) = (px + 11.0, y + 49.0);
        c.circle_stroke(rcx, rcy, 9.0, LocoColors::BR_BASE, 0.8);
        c.fill_radial_ellipse(rcx, rcy, 7.0, 7.0, &[
            (0.0, LocoColors::BR_SHINE),
            (0.5, LocoColors::BR_BASE),
            (1.0, LocoColors::BR_DARK),
        ], 14);
        c.circle_stroke(rcx, rcy, 7.0, LocoColors::BR_SHADOW, 1.0);
        for k in 0..8 {
            let rad = ((k * 45) as f32).to_radians();
            c.line(
                rcx + 2.5 * rad.cos(),
                rcy + 2.5 * rad.sin(),
                rcx + 6.0 * rad.cos(),
                rcy + 6.0 * rad.sin(),
                LocoColors::BR_MID,
                0.8,
            );
        }
        c.circle_filled(rcx, rcy, 2.0, LocoColors::BR_LIGHT);
    }

    // Lower door + handle
    c.fill_linear_v(cx + 2.0, y + 63.0, cw - 4.0, ch - 63.0, &[
        (0.0, Color32::from_rgb(0x3a, 0x1a, 0x08)),
        (0.5, Color32::from_rgb(0x26, 0x10, 0x08)),
        (1.0, Color32::from_rgb(0x18, 0x0a, 0x04)),
    ]);
    c.rrect_stroke(cx + 2.0, y + 63.0, cw - 4.0, ch - 63.0, 0.0, LocoColors::WD_DEEP, 2.0);
    c.rrect_stroke(cx + 4.0, y + 65.0, cw - 8.0, ch - 68.0, 0.0, LocoColors::BR_BASE, 1.5);
    c.circle_filled(cx + cw - 10.0, y + 74.0, 3.5, LocoColors::BR_BASE);
    c.circle_filled(cx + cw - 10.7, y + 73.3, 1.6, LocoColors::BR_SHINE);

    // 3 Cab iron steps
    for (i, sy) in [y + ch - 8.0, y + ch - 18.0, y + ch - 28.0].into_iter().enumerate() {
        let sw = 14.0 - (i as f32) * 2.0;
        c.fill_linear_v(cx - 3.0, sy - 1.5, sw, 3.0, &[
            (0.0, LocoColors::FE_MID),
            (1.0, LocoColors::FE_DARK),
        ]);
        c.rrect_stroke(cx - 3.0, sy - 1.5, sw, 3.0, 1.0, LocoColors::FE_DARK, 2.5);
    }

    // Numbered nameplate "427"
    let plaque = c.rect(cx + 8.0, y + ch - 14.0, 44.0, 12.0);
    c.fill_linear_v(cx + 8.0, y + ch - 14.0, 44.0, 12.0, &[
        (0.0, LocoColors::BR_MID),
        (1.0, LocoColors::BR_DARK),
    ]);
    c.rrect_stroke(cx + 8.0, y + ch - 14.0, 44.0, 12.0, 0.0, LocoColors::BR_BASE, 1.5);
    c.p.text(
        plaque.center(),
        egui::Align2::CENTER_CENTER,
        "427",
        FontId::proportional((8.2 * c.scale).max(5.5)),
        LocoColors::BR_SHINE,
    );
}

fn draw_tender_hull(c: &Canvas<'_>, x: f32, y: f32) {
    let cx = x + TrainGeometry::TENDER_X_OFFSET;
    let (tw, th) = (TrainGeometry::TENDER_WIDTH, TrainGeometry::CAB_HEIGHT);
    c.fill_rrect_linear_h(cx, y + 6.0, tw, th - 6.0, 8.0, 8.0, &[
        (0.0, LocoColors::WD_DARK),
        (0.2, LocoColors::WD_MID),
        (0.8, LocoColors::WD_MID),
        (1.0, LocoColors::WD_DARK),
    ]);
    c.rrect_stroke(cx, y + 6.0, tw, th - 6.0, 8.0, LocoColors::WD_DEEP, 2.8);
    for band_y in [6.0, 30.0, 58.0, 78.0] {
        c.line(cx + 3.0, y + band_y, cx + tw - 3.0, y + band_y, LocoColors::BR_BASE, 2.5);
    }
    c.rrect_stroke(cx + 2.0, y + 7.0, tw - 4.0, th - 9.0, 6.0, LocoColors::BR_MID, 1.8);

    // 3x6 golden rivets
    for ri in 0..3 {
        for rj in 0..6 {
            let rvx = cx + 9.0 + ri as f32 * 14.0;
            let rvy = y + 14.0 + rj as f32 * 11.0;
            c.circle_filled(rvx, rvy, 2.0, LocoColors::BR_BASE);
            c.circle_filled(rvx - 0.5, rvy - 0.5, 0.9, LocoColors::BR_SHINE);
        }
    }
}

fn draw_boiler(c: &Canvas<'_>, x: f32, y: f32) {
    let bx = x + TrainGeometry::BOILER_X_OFFSET;
    let (bw, bh) = (TrainGeometry::BOILER_WIDTH, TrainGeometry::BOILER_HEIGHT);

    c.fill_rrect_linear_v(bx, y + 24.0, bw, bh, 26.0, 26.0, &[
        (0.00, LocoColors::WD_BASE),
        (0.12, LocoColors::WD_MID),
        (0.50, LocoColors::WD_DARK),
        (0.88, LocoColors::WD_MID),
        (1.00, LocoColors::WD_DARK),
    ]);
    c.rrect_stroke(bx, y + 24.0, bw, bh, 26.0, LocoColors::WD_DEEP, 3.5);

    // Subtle vertical ribbing
    let rib_col = Color32::from_rgba_unmultiplied(120, 60, 20, 40);
    let mut lx = bx + 10.0;
    while lx < bx + bw - 10.0 {
        c.line(lx, y + 26.0, lx, y + 22.0 + bh, rib_col, 0.8);
        lx += 8.0;
    }

    // 6 Brass boiler bands
    let band_ratios = [0.06_f32, 0.20, 0.38, 0.58, 0.76, 0.92];
    for ratio in band_ratios {
        let band_x = bx + bw * ratio;
        c.line(band_x, y + 27.0, band_x, y + 22.0 + bh, LocoColors::BR_BASE, 5.0);
        c.line(band_x - 1.0, y + 27.0, band_x - 1.0, y + 22.0 + bh, LocoColors::BR_SHINE, 1.5);
        c.line(band_x + 2.5, y + 27.0, band_x + 2.5, y + 22.0 + bh, LocoColors::BR_DARK, 1.0);
    }

    // 3 Rows of rivets skipping bands
    for row in 0..3 {
        let rvy = y + 32.0 + row as f32 * 14.0;
        let cols = (bw / 9.0) as usize;
        for col in 0..cols {
            let rvx = bx + 9.0 + col as f32 * 9.0;
            if band_ratios.iter().any(|r| (rvx - (bx + bw * r)).abs() < 7.0) {
                continue;
            }
            c.circle_filled(rvx, rvy, 2.2, LocoColors::BR_BASE);
            c.circle_filled(rvx - 0.6, rvy - 0.6, 1.0, LocoColors::BR_LIGHT);
        }
    }

    // Rear boiler cap
    c.rrect_filled(bx - 6.0, y + 26.0, 8.0, bh - 2.0, 3.0, LocoColors::WD_MID);
    c.rrect_stroke(bx - 6.0, y + 26.0, 8.0, bh - 2.0, 3.0, LocoColors::BR_BASE, 2.5);

    // Front smokebox
    let smoke_box_w = 18.0;
    c.fill_rrect_linear_h(bx + bw - smoke_box_w, y + 25.0, smoke_box_w + 4.0, bh - 2.0, 12.0, 26.0, &[
        (0.0, LocoColors::WD_DARK),
        (0.5, LocoColors::WD_DEEP),
        (1.0, LocoColors::WD_DARK),
    ]);
    c.rrect_stroke(bx + bw - smoke_box_w, y + 25.0, smoke_box_w + 4.0, bh - 2.0, 12.0, LocoColors::BR_BASE, 3.0);

    // Front cone nose
    c.fill_polygon(
        &[
            (bx + bw, y + 28.0),
            (bx + bw + 12.0, y + 36.0),
            (bx + bw + 12.0, y + 71.0),
            (bx + bw, y + 77.0),
        ],
        LocoColors::WD_MID,
        Some((LocoColors::BR_BASE, 2.5)),
    );
}

fn draw_top_fittings_static(c: &Canvas<'_>, x: f32, y: f32) {
    let bx = x + TrainGeometry::BOILER_X_OFFSET;

    // Steam dome (two quadratic Beziers)
    let (dome_cx, dome_cy) = (bx + 55.0, y + 22.0);
    let (dome_w, dome_h) = (36.0, 30.0);
    let mut dome_pts = quad_bezier_pts(
        (dome_cx - dome_w * 0.5, y + 24.0),
        (dome_cx - dome_w * 0.5 - 4.0, dome_cy - dome_h * 0.5),
        (dome_cx, dome_cy - dome_h * 0.5),
        8,
    );
    dome_pts.extend(quad_bezier_pts(
        (dome_cx, dome_cy - dome_h * 0.5),
        (dome_cx + dome_w * 0.5 + 4.0, dome_cy - dome_h * 0.5),
        (dome_cx + dome_w * 0.5, y + 24.0),
        8,
    ));
    c.path_filled(&dome_pts, LocoColors::BR_BASE, Some((LocoColors::BR_DARK, 2.5)));
    c.fill_radial_ellipse(dome_cx - 4.0, dome_cy - 6.0, dome_w * 0.35, dome_h * 0.32, &[
        (0.0, LocoColors::BR_SHINE),
        (0.6, LocoColors::BR_BASE),
        (1.0, Color32::from_rgba_unmultiplied(0xc8, 0x90, 0x20, 0)),
    ], 14);
    for ry_off in [4.0, 10.0, 16.0] {
        let arc = arc_pts(
            dome_cx,
            dome_cy - dome_h * 0.5 + ry_off + dome_h * 0.25,
            (dome_w - 4.0) * 0.5,
            dome_h * 0.25,
            0.0,
            180.0,
            12,
        );
        c.path_stroke(&arc, false, LocoColors::BR_MID, 2.0);
    }
    // Steam dome finial
    c.circle_filled(dome_cx, dome_cy - dome_h * 0.5 - 1.0, 5.0, LocoColors::BR_SHINE);
    c.circle_stroke(dome_cx, dome_cy - dome_h * 0.5 - 1.0, 5.0, LocoColors::BR_DARK, 1.5);
    c.line(dome_cx, dome_cy - dome_h * 0.5 - 6.0, dome_cx, dome_cy - dome_h * 0.5 - 2.0, LocoColors::BR_BASE, 2.0);

    // Sandbox dome
    let (sb_cx, sb_cy) = (bx + 90.0, y + 20.0);
    let (sb_w, sb_h) = (26.0, 22.0);
    let mut sb_pts = quad_bezier_pts(
        (sb_cx - sb_w * 0.5, y + 24.0),
        (sb_cx - sb_w * 0.5 - 3.0, sb_cy - sb_h * 0.5),
        (sb_cx, sb_cy - sb_h * 0.5),
        7,
    );
    sb_pts.extend(quad_bezier_pts(
        (sb_cx, sb_cy - sb_h * 0.5),
        (sb_cx + sb_w * 0.5 + 3.0, sb_cy - sb_h * 0.5),
        (sb_cx + sb_w * 0.5, y + 24.0),
        7,
    ));
    c.path_filled(&sb_pts, LocoColors::BR_BASE, Some((LocoColors::BR_DARK, 2.0)));
    for ry_off in [4.0, 10.0] {
        let arc = arc_pts(
            sb_cx,
            sb_cy - sb_h * 0.5 + ry_off + sb_h * 0.25,
            (sb_w - 4.0) * 0.5,
            sb_h * 0.25,
            0.0,
            180.0,
            10,
        );
        c.path_stroke(&arc, false, LocoColors::BR_MID, 1.8);
    }

    // Bell yoke arch
    let (bell_bx, bell_by) = (bx + 30.0, y + 22.0);
    let mut yoke = quad_bezier_pts((bell_bx - 6.0, y + 22.0), (bell_bx - 10.0, bell_by - 16.0), (bell_bx, bell_by - 18.0), 6);
    yoke.extend(quad_bezier_pts((bell_bx, bell_by - 18.0), (bell_bx + 10.0, bell_by - 16.0), (bell_bx + 6.0, y + 22.0), 6));
    c.path_stroke(&yoke, false, LocoColors::BR_BASE, 3.0);

    // Brass whistle
    let (wh_x, wh_y) = (dome_cx + dome_w * 0.5 + 4.0, y + 12.0);
    c.rrect_filled(wh_x - 3.0, wh_y, 6.0, 14.0, 0.0, LocoColors::BR_MID);
    c.rrect_stroke(wh_x - 3.0, wh_y, 6.0, 14.0, 0.0, LocoColors::BR_DARK, 1.8);
    c.circle_filled(wh_x, wh_y, 4.0, LocoColors::BR_SHINE);
    c.circle_stroke(wh_x, wh_y, 4.0, LocoColors::BR_BASE, 1.0);

    // Safety relief valve
    let (prv_x, prv_y) = (x + TrainGeometry::VALVE_X_OFFSET, y + 14.0);
    c.line(prv_x, y + 24.0, prv_x, prv_y + 8.0, LocoColors::BR_BASE, 2.0);
    c.circle_filled(prv_x, prv_y + 4.0, 5.0, LocoColors::BR_SHINE);
    c.circle_stroke(prv_x, prv_y + 4.0, 5.0, LocoColors::BR_DARK, 1.5);
    c.circle_filled(prv_x, prv_y - 1.0, 3.0, LocoColors::BR_BASE);
    c.circle_stroke(prv_x, prv_y - 1.0, 3.0, LocoColors::BR_DARK, 1.0);

    // Vertical copper drip pipes
    for pipe_x in [bx + 20.0, bx + 75.0] {
        c.line(pipe_x, y + 78.0, pipe_x, y + 90.0, LocoColors::CU_BASE, 3.5);
        c.circle_filled(pipe_x, y + 90.0, 3.0, LocoColors::CU_LIGHT);
    }

    // Two cream boiler gauge housings
    for gauge_x in [bx + 43.0, bx + 97.0] {
        c.fill_radial_ellipse(gauge_x, y + 38.0, 9.5, 9.5, &[
            (0.0, LocoColors::BR_SHINE),
            (0.5, LocoColors::BR_BASE),
            (1.0, LocoColors::BR_DARK),
        ], 14);
        c.circle_stroke(gauge_x, y + 38.0, 9.0, LocoColors::BR_DARK, 1.8);
        c.circle_filled(gauge_x, y + 38.0, 7.0, Color32::from_rgb(0xf5, 0xee, 0xdd));
    }
}

fn draw_chimney(c: &Canvas<'_>, x: f32, y: f32) {
    let chx = x + TrainGeometry::CHIMNEY_X_OFFSET;
    let (base_w, neck_w, top_w) = (14.0_f32, 10.0_f32, 28.0_f32);
    let (base_y, neck_y, top_y) = (y + 24.0, y + 4.0, y - 20.0);

    // Concave-safe balloon-stack mesh rows with horizontal brass/mahogany gradient
    let flare_left = quad_bezier_pts(
        (chx - top_w * 0.5, top_y + 2.0),
        (chx - neck_w * 0.5 - 4.0, top_y + 8.0),
        (chx - neck_w * 0.5, neck_y),
        8,
    );
    let flare_right = quad_bezier_pts(
        (chx + top_w * 0.5, top_y + 2.0),
        (chx + neck_w * 0.5 + 4.0, top_y + 8.0),
        (chx + neck_w * 0.5, neck_y),
        8,
    );
    let mut rows: Vec<(f32, f32, f32)> = Vec::with_capacity(14);
    rows.push((chx - top_w * 0.5, chx + top_w * 0.5, top_y));
    for (i, &(lx, ly)) in flare_left.iter().enumerate() {
        rows.push((lx, flare_right[i].0, ly));
    }
    rows.push((chx - base_w * 0.5, chx + base_w * 0.5, base_y));

    let ch_stops = [
        (0.00_f32, LocoColors::WD_DARK),
        (0.18, LocoColors::BR_BASE),
        (0.50, LocoColors::WD_MID),
        (0.82, LocoColors::BR_BASE),
        (1.00, LocoColors::WD_DARK),
    ];
    let mut mesh = Mesh::default();
    let cols_per_row = ch_stops.len();
    for &(lx, rx, ry) in &rows {
        let rw = rx - lx;
        for &(t, col) in &ch_stops {
            mesh.vertices.push(Vertex {
                pos: c.pt(lx + rw * t, ry),
                uv: Pos2::ZERO,
                color: col,
            });
        }
    }
    for r in 0..rows.len().saturating_sub(1) {
        let a = (r * cols_per_row) as u32;
        let b = ((r + 1) * cols_per_row) as u32;
        for s in 0..(cols_per_row - 1) as u32 {
            mesh.indices.extend_from_slice(&[a + s, a + s + 1, b + s, a + s + 1, b + s + 1, b + s]);
        }
    }
    c.p.add(Shape::mesh(mesh));

    // Crisp outer silhouette stroke matching pipe_path
    let mut outline: Vec<(f32, f32)> = Vec::new();
    outline.push((chx - base_w * 0.5, base_y));
    for &(lx, ly) in flare_left.iter().rev() {
        outline.push((lx, ly));
    }
    outline.push((chx - top_w * 0.5, top_y));
    outline.push((chx + top_w * 0.5, top_y));
    for &(rx, ry) in &flare_right {
        outline.push((rx, ry));
    }
    outline.push((chx + base_w * 0.5, base_y));
    c.path_stroke(&outline, true, LocoColors::WD_DEEP, 2.5);

    for (ring_y, ring_w) in [(neck_y + 2.0, neck_w * 0.5 + 1.0), (top_y + 6.0, top_w * 0.5 - 2.0)] {
        c.line(chx - ring_w, ring_y, chx + ring_w, ring_y, LocoColors::BR_BASE, 3.0);
        c.line(chx - ring_w, ring_y - 1.0, chx + ring_w, ring_y - 1.0, LocoColors::BR_SHINE, 1.0);
    }

    // Spark arrester cap + wire screen + finial
    let (cap_x, cap_y, cap_w, cap_h) = (chx - top_w * 0.5 - 3.0, top_y - 6.0, top_w + 6.0, 8.0);
    c.fill_rrect_linear_h(cap_x, cap_y, cap_w, cap_h, 3.0, 3.0, &[
        (0.0, LocoColors::BR_DARK),
        (0.5, LocoColors::BR_BASE),
        (1.0, LocoColors::BR_DARK),
    ]);
    c.rrect_stroke(cap_x, cap_y, cap_w, cap_h, 3.0, LocoColors::BR_DARK, 2.0);
    c.line(cap_x, cap_y, cap_x + cap_w, cap_y, LocoColors::BR_LIGHT, 2.0);
    c.line(cap_x, cap_y + cap_h, cap_x + cap_w, cap_y + cap_h, LocoColors::BR_LIGHT, 2.0);

    for gi in 0..7 {
        let gx = chx - top_w * 0.5 + 2.0 + gi as f32 * 4.0;
        c.line(gx, top_y - 5.0, gx, top_y + 1.0, LocoColors::WD_DEEP, 0.8);
    }
    for gy in [top_y - 4.0, top_y - 2.0] {
        c.line(chx - top_w * 0.5 + 2.0, gy, chx + top_w * 0.5 - 2.0, gy, LocoColors::WD_DEEP, 0.8);
    }

    c.line(chx, top_y - 6.0, chx, top_y - 14.0, LocoColors::BR_BASE, 1.5);
    c.circle_filled(chx, top_y - 14.0, 2.0, LocoColors::BR_LIGHT);
}

fn draw_cowcatcher(c: &Canvas<'_>, x: f32, y: f32) {
    let front_x = x + TrainGeometry::FRONT_X_OFFSET;
    let (base_y, tip_y) = (y + 86.0, y + 95.0);

    c.fill_polygon(
        &[
            (front_x - 6.0, base_y),
            (front_x + 26.0, tip_y),
            (front_x + 26.0, tip_y - 3.0),
            (front_x - 4.0, base_y - 6.0),
        ],
        LocoColors::FE_BASE,
        Some((LocoColors::FE_DARK, 2.5)),
    );

    let n_bars = 6;
    for i in 0..n_bars {
        let t = (i + 1) as f32 / (n_bars + 1) as f32;
        let bx1 = front_x - 4.0 + t * 30.0;
        let by1 = base_y - 6.0 + t * (tip_y - 3.0 - base_y + 6.0);
        let bx2 = front_x - 6.0 + t * 32.0;
        let by2 = base_y + t * (tip_y - base_y);
        c.line(bx1, by1, bx2, by2, LocoColors::FE_MID, 1.8);
    }

    // 2 Front buffers
    let buff_y = y + 54.0;
    for offset in [0.0, 18.0] {
        let by = buff_y + offset;
        c.line(front_x + 24.0, by, front_x + 32.0, by, LocoColors::FE_MID, 4.0);
        c.fill_radial_ellipse(front_x + 34.0, by, 9.0, 9.0, &[
            (0.0, LocoColors::FE_LIGHT),
            (0.5, LocoColors::FE_BASE),
            (1.0, LocoColors::FE_DARK),
        ], 14);
        c.circle_stroke(front_x + 34.0, by, 9.0, LocoColors::FE_DARK, 2.5);
    }

    // Front coupler jaw
    let (coup_x, coup_y) = (front_x + 32.0, y + 76.0);
    c.fill_polygon(
        &[
            (coup_x, coup_y - 4.0),
            (coup_x + 8.0, coup_y - 4.0),
            (coup_x + 12.0, coup_y),
            (coup_x + 8.0, coup_y + 4.0),
            (coup_x, coup_y + 4.0),
        ],
        LocoColors::FE_DARK,
        Some((LocoColors::FE_SHADOW, 2.5)),
    );
    c.circle_filled(coup_x + 7.0, coup_y, 2.5, LocoColors::WD_DEEP);
}

pub fn draw_dynamic_body_details(
    painter: &egui::Painter,
    origin: Pos2,
    scale: f32,
    state: &LocomotiveFrameState,
    x: f32,
    y: f32,
) {
    let c = Canvas { p: painter, origin, scale };

    // 1. Cab interior ember glow
    if state.fire_intensity > 0.02 {
        let f = state.fire_intensity.clamp(0.0, 1.0);
        for (wx, mult) in [(x + 33.0, 1.0_f32), (x + 4.0, 0.45)] {
            let (wy, ww, wh) = (y + 10.0, 22.0, 24.0);
            let alpha = (95.0 * f * mult).clamp(0.0, 255.0) as u8;
            c.fill_radial_ellipse(wx + ww * 0.72, wy + wh * 0.85, 10.0, 10.0, &[
                (0.0, Color32::from_rgba_unmultiplied(255, 195, 95, alpha)),
                (0.55, Color32::from_rgba_unmultiplied(255, 125, 35, (alpha as f32 * 0.55) as u8)),
                (1.0, Color32::from_rgba_unmultiplied(220, 70, 15, 0)),
            ], 12);
            let _ = wy;
        }
    }

    // 2. Firebox embers, dancing Bezier flames, iron grate
    let cx = x + TrainGeometry::TENDER_X_OFFSET;
    let (fx, fy, fw, fh) = (cx + 10.0, y + 34.0, 28.0, 26.0);
    let f = state.fire_intensity.clamp(0.0, 1.0);
    c.fill_rrect_linear_v(fx, fy, fw, fh, 6.0, 6.0, &[
        (0.0, Color32::from_rgb(0x18, 0x0c, 0x06)),
        (1.0, Color32::from_rgb(0x0d, 0x06, 0x03)),
    ]);
    c.rrect_stroke(fx, fy, fw, fh, 6.0, LocoColors::WD_DEEP, 2.0);
    if f > 0.02 {
        let halo_a = (68.0 * f).clamp(0.0, 255.0) as u8;
        c.fill_radial_ellipse(fx + fw * 0.5, fy + fh * 0.5, 24.0, 20.0, &[
            (0.0, Color32::from_rgba_unmultiplied(255, 145, 40, halo_a)),
            (1.0, Color32::from_rgba_unmultiplied(255, 80, 10, 0)),
        ], 16);
        c.fill_radial_ellipse(fx + fw * 0.5, fy + fh - 7.0, 13.0, 12.0, &[
            (0.0, Color32::from_rgba_unmultiplied(255, (245.0 * f) as u8, (170.0 * f).min(255.0) as u8, (245.0 * f) as u8)),
            (0.45, Color32::from_rgba_unmultiplied(255, (155.0 * f) as u8, 35, (220.0 * f) as u8)),
            (1.0, Color32::from_rgba_unmultiplied(195, 45, 10, (190.0 * f) as u8)),
        ], 14);
        if f > 0.25 {
            let t = state.elapsed_time;
            let fcol = Color32::from_rgba_unmultiplied(255, 235, 130, (165.0 * f) as u8);
            for i in 0..3 {
                let lx = fx + 7.0 + i as f32 * 7.0;
                let sway = (t * (9.0 + i as f32 * 2.3) + i as f32).sin() * 2.2;
                let h_fl = (8.0 + 5.0 * (t * (11.5 + i as f32 * 1.7) + i as f32 * 2.0).sin()) * f;
                let flame = quad_bezier_pts((lx - 3.2, fy + fh - 2.0), (lx + sway, fy + fh - 2.0 - h_fl), (lx + 3.2, fy + fh - 2.0), 6);
                c.path_filled(&flame, fcol, None);
            }
        }
    }
    for gi in 0..5 {
        let gx_line = fx + 5.0 + gi as f32 * 5.0;
        c.line(gx_line, fy + 3.0, gx_line, fy + fh - 3.0, Color32::from_rgba_unmultiplied(48, 22, 8, 210), 1.6);
    }
    c.rrect_stroke(fx, fy, fw, fh, 6.0, LocoColors::BR_MID, 1.4);
    c.circle_filled(fx + fw - 6.0, fy + fh * 0.5, 3.0, LocoColors::BR_SHINE);

    // 3. Swinging brass bell + clapper
    let bx = x + TrainGeometry::BOILER_X_OFFSET;
    let pivot = (bx + 30.0, y + 6.0);
    let ang = state.bell_swing_deg.to_radians();
    let (ca, sa) = (ang.cos(), ang.sin());
    let rot = |lx: f32, ly: f32| -> (f32, f32) {
        (pivot.0 + lx * ca - ly * sa, pivot.1 + lx * sa + ly * ca)
    };
    let bell_r = 9.0;
    let bc_y = 6.0;
    let mut bell_pts = quad_bezier_pts(rot(-bell_r, bc_y + bell_r), rot(-bell_r - 3.0, bc_y), rot(0.0, bc_y - bell_r), 6);
    bell_pts.extend(quad_bezier_pts(rot(0.0, bc_y - bell_r), rot(bell_r + 3.0, bc_y), rot(bell_r, bc_y + bell_r), 6));
    c.path_filled(&bell_pts, LocoColors::BR_LIGHT, Some((LocoColors::BR_DARK, 1.8)));
    let clapper_local_x = -state.bell_swing_deg * 0.15;
    let (c0x, c0y) = rot(0.0, bc_y);
    let (c1x, c1y) = rot(clapper_local_x, bc_y + bell_r - 2.0);
    c.line(c0x, c0y, c1x, c1y, LocoColors::BR_DARK, 2.0);
    c.circle_filled(c1x, c1y, 2.0, LocoColors::BR_MID);

    // 4. Gauge needles + warm dial glow
    let effective_pressure = state.pressure_ratio.max(state.boiler_heat * 0.28);
    let jitter = (state.elapsed_time * 14.0).sin() * 0.015 * state.boiler_heat;
    let p_val = (effective_pressure + jitter).clamp(0.0, 1.0);
    let needle_rad = (-135.0 + p_val * 270.0).to_radians();
    let dx = 5.5 * needle_rad.cos();
    let dy = 5.5 * needle_rad.sin();
    let glow_a = (75.0 * state.boiler_heat).clamp(0.0, 255.0) as u8;
    for gauge_x in [bx + 43.0, bx + 97.0] {
        let gcy = y + 38.0;
        if glow_a > 4 {
            c.fill_radial_ellipse(gauge_x, gcy, 7.0, 7.0, &[
                (0.0, Color32::from_rgba_unmultiplied(255, 225, 130, glow_a)),
                (1.0, Color32::from_rgba_unmultiplied(255, 180, 60, 0)),
            ], 12);
        }
        c.line(gauge_x, gcy, gauge_x + dx, gcy + dy, Color32::from_rgb(0xc0, 0x20, 0x10), 1.5);
        c.circle_filled(gauge_x, gcy, 1.5, LocoColors::BR_BASE);
    }
}

pub fn draw_headlamp(
    painter: &egui::Painter,
    origin: Pos2,
    scale: f32,
    state: &LocomotiveFrameState,
    x: f32,
    y: f32,
) {
    let c = Canvas { p: painter, origin, scale };
    let chx = x + TrainGeometry::CHIMNEY_X_OFFSET;
    let lx = x + TrainGeometry::HEADLAMP_X_OFFSET;
    let ly = y + TrainGeometry::HEADLAMP_Y_OFFSET;

    c.line(chx + 10.0, ly - 4.0, lx - 8.0, ly - 2.0, LocoColors::BR_MID, 2.5);
    c.fill_polygon(
        &[(lx - 9.0, ly + 8.0), (lx - 6.0, ly - 8.0), (lx + 6.0, ly - 8.0), (lx + 9.0, ly + 8.0)],
        LocoColors::BR_BASE,
        Some((LocoColors::WD_DEEP, 2.5)),
    );
    c.rrect_filled(lx - 8.0, ly - 11.0, 16.0, 4.0, 0.0, LocoColors::BR_MID);
    c.rrect_stroke(lx - 8.0, ly - 11.0, 16.0, 4.0, 0.0, LocoColors::BR_BASE, 2.0);

    let headlamp = &state.headlamp;
    if headlamp.enabled && headlamp.intensity > 0.01 {
        let i = headlamp.intensity;
        let lc = headlamp.color;
        c.fill_radial_ellipse(lx, ly, 7.0, 7.0, &[
            (0.0, Color32::from_rgba_unmultiplied(255, 255, 255, (255.0 * i).clamp(0.0, 255.0) as u8)),
            (0.4, Color32::from_rgba_unmultiplied(lc.r(), lc.g(), lc.b(), (210.0 * i).clamp(0.0, 255.0) as u8)),
            (1.0, Color32::from_rgba_unmultiplied(lc.r(), lc.g(), lc.b(), (100.0 * i).clamp(0.0, 255.0) as u8)),
        ], 14);
        c.fill_radial_ellipse(lx, ly, 14.0, 14.0, &[
            (0.0, Color32::from_rgba_unmultiplied(lc.r(), lc.g(), lc.b(), (100.0 * i).clamp(0.0, 255.0) as u8)),
            (1.0, Color32::from_rgba_unmultiplied(lc.r(), lc.g(), lc.b(), 0)),
        ], 14);
        c.circle_stroke(lx, ly, 6.5, LocoColors::BR_MID, 1.8);
        if i > 0.3 {
            c.circle_filled(lx - 2.0, ly - 3.0, 2.0, Color32::from_rgba_unmultiplied(255, 255, 255, (180.0 * i).clamp(0.0, 255.0) as u8));
        }
    } else {
        c.circle_filled(lx, ly, 6.5, Color32::from_rgba_unmultiplied(60, 50, 40, 200));
        c.circle_stroke(lx, ly, 6.5, LocoColors::BR_MID, 1.8);
    }

    // Lens crosshairs & pendant
    let ch_col = Color32::from_rgba_unmultiplied(180, 160, 120, 100);
    c.line(lx - 5.0, ly, lx + 5.0, ly, ch_col, 1.0);
    c.line(lx, ly - 6.0, lx, ly + 6.0, ch_col, 1.0);
    c.line(lx, ly + 8.0, lx, ly + 14.0, LocoColors::BR_MID, 2.0);
    c.circle_filled(lx, ly + 14.0, 2.0, LocoColors::BR_BASE);
}

pub fn draw_wheel_assembly(
    painter: &egui::Painter,
    origin: Pos2,
    scale: f32,
    state: &LocomotiveFrameState,
    x: f32,
    y: f32,
) {
    let c = Canvas { p: painter, origin, scale };
    for (idx, (&wx_off, &radius)) in TrainGeometry::WHEEL_POSITIONS.iter().zip(TrainGeometry::WHEEL_RADII.iter()).enumerate() {
        let wy = wheel_center_y(y, radius);
        draw_wheel(&c, x + wx_off, wy, radius, idx, state.wheel_angle);
    }
    draw_coupling_rods(&c, state, x, y);
    draw_brake_shoes(&c, state, x, y);
}

fn draw_wheel(c: &Canvas<'_>, x: f32, y: f32, radius: f32, index: usize, wheel_angle: f32) {
    // Flange
    c.circle_stroke(x, y, radius + 1.2, LocoColors::FE_SHADOW, 1.5);

    // Outer tire rim
    c.fill_radial_ellipse(x - radius * 0.2, y - radius * 0.2, radius, radius, &[
        (0.0, LocoColors::FE_MID),
        (0.7, LocoColors::FE_DARK),
        (1.0, LocoColors::FE_SHADOW),
    ], 22);
    c.circle_stroke(x, y, radius, LocoColors::FE_SHADOW, 3.8);

    // Rim gleam arc (225°..315°)
    let gleam = arc_pts(x, y, radius, radius, 225.0, 90.0, 10);
    c.path_stroke(&gleam, false, LocoColors::FE_LIGHT, 1.5);

    // Inner wheel web
    let inner_r = radius * 0.88;
    c.fill_radial_ellipse(x, y, inner_r, inner_r, &[
        (0.0, LocoColors::FE_MID),
        (0.7, LocoColors::FE_DARK),
        (1.0, LocoColors::FE_SHADOW),
    ], 18);
    c.circle_stroke(x, y, inner_r, LocoColors::FE_DARK, 2.0);

    // 12 Brass spokes + outer tips
    let n_spokes = AnimationConfig::WHEEL_SPOKES;
    let r_in = (inner_r * 0.45).min(9.0);
    let r_out = inner_r - 3.5;
    let sp_w = if radius >= 22.0 { 3.2 } else { 2.6 };
    for sp in 0..n_spokes {
        let angle = (wheel_angle + sp as f32 * (360.0 / n_spokes as f32)).to_radians();
        let (ca, sa) = (angle.cos(), angle.sin());
        let (x1, y1) = (x + r_in * ca, y + r_in * sa);
        let (x2, y2) = (x + r_out * ca, y + r_out * sa);
        c.line(x1, y1, x2, y2, LocoColors::BR_BASE, sp_w);
        c.circle_filled(x2, y2, 2.0, LocoColors::BR_SHINE);
    }

    // Counterweights on drivers 1 & 2
    if index == 1 || index == 2 {
        let cw_ang = (wheel_angle + 180.0).to_radians();
        let cw_dist = inner_r * 0.66;
        let cwx = x + cw_dist * cw_ang.cos();
        let cwy = y + cw_dist * cw_ang.sin();
        c.fill_radial_ellipse(cwx, cwy, 8.0, 8.0, &[
            (0.0, LocoColors::FE_MID),
            (0.6, LocoColors::FE_DARK),
            (1.0, LocoColors::FE_SHADOW),
        ], 14);
        c.circle_stroke(cwx, cwy, 8.0, LocoColors::FE_DARK, 1.8);
    }

    // Center brass hub & bolt cross
    let hub_r = if radius >= 22.0 { 9.5 } else { 7.5 };
    c.fill_radial_ellipse(x - 1.5, y - 1.5, hub_r, hub_r, &[
        (0.0, LocoColors::BR_GLOW),
        (0.4, LocoColors::BR_SHINE),
        (0.75, LocoColors::BR_BASE),
        (1.0, LocoColors::BR_DARK),
    ], 16);
    c.circle_stroke(x, y, hub_r, LocoColors::BR_LIGHT, 1.4);

    let bolt_r = if radius >= 22.0 { 4.5 } else { 3.5 };
    c.circle_filled(x, y, bolt_r, LocoColors::BR_SHINE);
    for ang in [0.0_f32, 90.0] {
        let rad = (ang + wheel_angle).to_radians();
        c.line(
            x + 2.5 * rad.cos(),
            y + 2.5 * rad.sin(),
            x - 2.5 * rad.cos(),
            y - 2.5 * rad.sin(),
            LocoColors::BR_DARK,
            1.2,
        );
    }
}

fn driving_crank_pins(state: &LocomotiveFrameState, x: f32, y: f32) -> ((f32, f32), (f32, f32)) {
    let wy = wheel_center_y(y, TrainGeometry::WHEEL_RADII[1]);
    (
        (x + TrainGeometry::WHEEL_POSITIONS[1] + state.crank_dx, wy + state.crank_dy),
        (x + TrainGeometry::WHEEL_POSITIONS[2] + state.crank_dx, wy + state.crank_dy),
    )
}

fn draw_coupling_rods(c: &Canvas<'_>, state: &LocomotiveFrameState, x: f32, y: f32) {
    let (pin1, pin2) = driving_crank_pins(state, x, y);
    c.line(pin1.0, pin1.1 + 1.2, pin2.0, pin2.1 + 1.2, LocoColors::FE_SHADOW, 7.0);
    c.line(pin1.0, pin1.1, pin2.0, pin2.1, LocoColors::FE_BASE, 5.2);
    c.line(pin1.0, pin1.1, pin2.0, pin2.1, LocoColors::BR_BASE, 1.4);
    for (px, py) in [pin1, pin2] {
        c.circle_filled(px, py, 5.2, LocoColors::BR_BASE);
        c.circle_filled(px - 0.8, py - 0.8, 2.6, LocoColors::BR_SHINE);
        c.circle_stroke(px, py, 5.2, LocoColors::FE_DARK, 1.8);
    }
}

fn draw_brake_shoes(c: &Canvas<'_>, state: &LocomotiveFrameState, x: f32, y: f32) {
    let gap = (1.0 - state.braking.clamp(0.0, 1.0)) * 3.5;
    let radius = TrainGeometry::WHEEL_RADII[1];
    let wy = wheel_center_y(y, radius);
    for idx in [1usize, 2usize] {
        let wx = x + TrainGeometry::WHEEL_POSITIONS[idx];
        let shoe_x = wx - radius - 3.5 - gap;
        c.rrect_filled(shoe_x, wy - 7.0, 4.2, 14.0, 1.5, LocoColors::FE_DARK);
        c.rrect_stroke(shoe_x, wy - 7.0, 4.2, 14.0, 1.5, LocoColors::FE_SHADOW, 1.4);
    }
}

pub fn draw_motion_gear(
    painter: &egui::Painter,
    origin: Pos2,
    scale: f32,
    state: &LocomotiveFrameState,
    x: f32,
    y: f32,
) {
    let c = Canvas { p: painter, origin, scale };
    let bx = x + TrainGeometry::BOILER_X_OFFSET;
    let cyl_x = x + TrainGeometry::CYLINDER_X_OFFSET;
    let cyl_y = y + TrainGeometry::CYLINDER_Y_OFFSET;
    let (cyl_w, cyl_h) = (TrainGeometry::CYLINDER_WIDTH, TrainGeometry::CYLINDER_HEIGHT);

    // Crosshead guide bars
    let guide_y_top = cyl_y + 4.0;
    let guide_y_bot = cyl_y + cyl_h - 4.0;
    let guide_left = x + TrainGeometry::WHEEL_POSITIONS[2] + 10.0;
    let guide_right = cyl_x + 2.0;
    c.line(guide_left, guide_y_top, guide_right, guide_y_top, LocoColors::FE_MID, 2.0);
    c.line(guide_left, guide_y_bot, guide_right, guide_y_bot, LocoColors::FE_MID, 2.0);

    // Crosshead & brass piston rod
    let crosshead_x = cyl_x - 16.0 + state.piston_offset;
    let crosshead_y = cyl_y + cyl_h * 0.5;
    c.line(crosshead_x, crosshead_y, cyl_x + 4.0, crosshead_y, LocoColors::BR_BASE, 3.4);

    // Main connecting rod to driver 2 crank pin
    let (_, crank_pin2) = driving_crank_pins(state, x, y);
    c.line(crosshead_x, crosshead_y + 1.0, crank_pin2.0, crank_pin2.1 + 1.0, LocoColors::FE_SHADOW, 6.2);
    c.line(crosshead_x, crosshead_y, crank_pin2.0, crank_pin2.1, LocoColors::FE_LIGHT, 4.0);

    // Crosshead block + wrist pin
    c.fill_linear_v(crosshead_x - 5.0, crosshead_y - 5.0, 10.0, 10.0, &[
        (0.0, LocoColors::FE_LIGHT),
        (0.5, LocoColors::FE_BASE),
        (1.0, LocoColors::FE_DARK),
    ]);
    c.rrect_stroke(crosshead_x - 5.0, crosshead_y - 5.0, 10.0, 10.0, 2.0, LocoColors::FE_SHADOW, 1.8);
    c.circle_filled(crosshead_x, crosshead_y, 2.3, LocoColors::BR_SHINE);

    // Steam cylinder
    c.fill_rrect_linear_v(cyl_x, cyl_y, cyl_w, cyl_h, 6.0, 6.0, &[
        (0.0, LocoColors::FE_LIGHT),
        (0.35, LocoColors::FE_BASE),
        (1.0, LocoColors::FE_DARK),
    ]);
    c.rrect_stroke(cyl_x, cyl_y, cyl_w, cyl_h, 6.0, LocoColors::FE_DARK, 2.2);
    c.line(cyl_x + 5.0, cyl_y + 1.0, cyl_x + 5.0, cyl_y + cyl_h - 1.0, LocoColors::BR_BASE, 2.0);
    c.line(cyl_x + cyl_w - 5.0, cyl_y + 1.0, cyl_x + cyl_w - 5.0, cyl_y + cyl_h - 1.0, LocoColors::BR_BASE, 2.0);

    for (bxc, byc) in [
        (cyl_x + 11.0, cyl_y + 4.0),
        (cyl_x + 11.0, cyl_y + cyl_h - 4.0),
        (cyl_x + cyl_w - 11.0, cyl_y + 4.0),
        (cyl_x + cyl_w - 11.0, cyl_y + cyl_h - 4.0),
    ] {
        c.circle_filled(bxc, byc, 2.0, LocoColors::FE_LIGHT);
    }

    // Brass valve chest + 90-deg valve stem + copper steam pipes
    c.fill_rrect_linear_v(cyl_x + 8.0, cyl_y - 11.0, 20.0, 11.0, 3.0, 3.0, &[
        (0.0, LocoColors::BR_BASE),
        (1.0, LocoColors::BR_DARK),
    ]);
    c.rrect_stroke(cyl_x + 8.0, cyl_y - 11.0, 20.0, 11.0, 3.0, LocoColors::BR_DARK, 1.6);
    let valve_x = cyl_x + 18.0 + state.valve_offset;
    c.line(valve_x, cyl_y - 10.0, valve_x, cyl_y - 17.0, LocoColors::BR_LIGHT, 2.2);
    c.line(bx + 92.0, y + 66.0, cyl_x + 15.0, cyl_y - 9.0, LocoColors::CU_BASE, 3.0);
    c.line(bx + 104.0, y + 66.0, cyl_x + 22.0, cyl_y - 9.0, LocoColors::CU_BASE, 3.0);
}

pub fn draw_steam(painter: &egui::Painter, origin: Pos2, scale: f32, state: &LocomotiveFrameState) {
    let c = Canvas { p: painter, origin, scale };
    let core = LocoColors::STEAM_CORE;
    let edge = LocoColors::STEAM_EDGE;
    for sp in &state.steam_particles {
        let alpha = (sp.life * 175.0).min(200.0).clamp(0.0, 255.0) as u8;
        c.fill_radial_ellipse(sp.x, sp.y, sp.size, sp.size, &[
            (0.0, Color32::from_rgba_unmultiplied(core.r(), core.g(), core.b(), alpha)),
            (0.55, Color32::from_rgba_unmultiplied(edge.r(), edge.g(), edge.b(), (alpha as f32 * 0.55) as u8)),
            (1.0, Color32::from_rgba_unmultiplied(edge.r(), edge.g(), edge.b(), 0)),
        ], 14);
    }
}

pub fn draw_smoke(painter: &egui::Painter, origin: Pos2, scale: f32, state: &LocomotiveFrameState) {
    if state.smoke_particles.is_empty() {
        return;
    }
    let c = Canvas { p: painter, origin, scale };
    let mut sorted = state.smoke_particles.clone();
    sorted.sort_by(|a, b| b.y.total_cmp(&a.y));
    for p in &sorted {
        let age = 1.0 - p.life;
        let warm = p.ember_glow * 14.0;
        let r = (246.0 - age * 18.0 + warm).min(255.0) as u8;
        let g = (246.0 - age * 14.0 + warm * 0.35).min(255.0) as u8;
        let b = (250.0 - age * 10.0).min(255.0) as u8;
        let alpha = (p.life * 175.0).clamp(0.0, 255.0) as u8;
        c.fill_radial_ellipse(p.x, p.y, p.size, p.size, &[
            (0.0, Color32::from_rgba_unmultiplied(r, g, b, alpha)),
            (0.5, Color32::from_rgba_unmultiplied(r.saturating_sub(8), g.saturating_sub(6), b.saturating_sub(4), (alpha as f32 * 0.55) as u8)),
            (1.0, Color32::from_rgba_unmultiplied(r.saturating_sub(14), g.saturating_sub(10), b.saturating_sub(8), 0)),
        ], 14);
    }
}

pub fn draw_sparks(painter: &egui::Painter, origin: Pos2, scale: f32, state: &LocomotiveFrameState) {
    let c = Canvas { p: painter, origin, scale };
    for sk in &state.spark_particles {
        let alpha = (sk.life * 245.0).clamp(0.0, 255.0) as u8;
        let tail_x = sk.x - sk.vx * 2.2;
        let tail_y = sk.y - sk.vy * 2.2;
        c.line(
            tail_x,
            tail_y,
            sk.x,
            sk.y,
            Color32::from_rgba_unmultiplied(255, 165, 45, (alpha as f32 * 0.75) as u8),
            (sk.size * 0.75).max(1.0),
        );
        c.circle_filled(sk.x, sk.y, sk.size, Color32::from_rgba_unmultiplied(255, 240, 175, alpha));
    }
}

pub fn draw_lens_flare(
    painter: &egui::Painter,
    origin: Pos2,
    scale: f32,
    state: &LocomotiveFrameState,
    logical_width: f32,
) {
    let headlamp = &state.headlamp;
    if !headlamp.enabled || !headlamp.lens_flare_enabled || headlamp.intensity <= 0.3 {
        return;
    }
    let y = state.train_y + state.bounce_y;
    let lamp_x = state.current_x + TrainGeometry::HEADLAMP_LENS_X_OFFSET;
    let lamp_y = y + TrainGeometry::HEADLAMP_Y_OFFSET;
    let beam_length = headlamp.beam_length.min(logical_width - lamp_x - 10.0);
    if beam_length <= 0.0 {
        return;
    }
    let c = Canvas { p: painter, origin, scale };
    let lc = headlamp.color;
    for &(pos, size_mult, alpha_mult) in &headlamp.flare_positions {
        let fx = lamp_x + beam_length * pos;
        let fs = TrainGeometry::LIGHT_BEAM_WIDTH_END * size_mult * 0.3;
        let fa = (32.0 * headlamp.intensity * alpha_mult).min(255.0).clamp(0.0, 255.0) as u8;
        c.fill_radial_ellipse(fx, lamp_y, fs, fs, &[
            (0.0, Color32::from_rgba_unmultiplied(lc.r(), lc.g(), lc.b(), fa)),
            (0.5, Color32::from_rgba_unmultiplied(lc.r(), lc.g(), lc.b(), fa / 2)),
            (1.0, Color32::from_rgba_unmultiplied(lc.r(), lc.g(), lc.b(), 0)),
        ], 14);
    }
}
