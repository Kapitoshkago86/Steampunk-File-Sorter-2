use crate::presentation::theme::{C, draw_slotted_screw};
use eframe::egui::{
    self, Color32, CornerRadius, FontId, Mesh, Pos2, Rect, Shape, Stroke, Vec2,
    epaint::{PathShape, Vertex},
};
use std::f32::consts::PI;

/// Button styles matching Python v1's `SteamButton` (`steam_button.py` 1:1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SteamStyle {
    Brass,
    Green,
    Red,
    Dark,
    Teal,
    Orange,
    Purple,
    Blue,
}

/// Vector steampunk icons matching Python v1's `steampunk_icons.py` 1:1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SteamIcon {
    None,
    Magnifier,
    Dedup,
    Gear,
    Wrench,
    Scroll,
    Folder,
    FolderOut,
    FolderOpen,
    Disk,
    Pause,
    Play,
    Stop,
    Undo,
    Eye,
    Refresh,
    Reset,
    Bolt,
    Check,
    Star,
    Gauge,
    Plus,
}

impl SteamIcon {
    /// Extracts an optional leading vector icon key and returns `(icon, clean_label)`.
    #[must_use]
    pub fn split_from_text(raw: &str) -> (Self, &str) {
        let trimmed = raw.trim();
        let prefixes: &[(&str, Self)] = &[
            ("🔍", Self::Magnifier),
            ("🔎", Self::Dedup),
            ("⚙", Self::Gear),
            ("🔧", Self::Wrench),
            ("📜", Self::Scroll),
            ("📋", Self::Scroll),
            ("⊞", Self::Folder),
            ("📁", Self::Folder),
            ("↗", Self::FolderOut),
            ("⛭", Self::FolderOut),
            ("📂", Self::FolderOpen),
            ("💿", Self::Disk),
            ("⏸", Self::Pause),
            ("▶", Self::Play),
            ("✕", Self::Stop),
            ("↩", Self::Undo),
            ("👁", Self::Eye),
            ("↻", Self::Refresh),
            ("🔄", Self::Refresh),
            ("↺", Self::Reset),
            ("⚡", Self::Bolt),
            ("✓", Self::Check),
            ("★", Self::Star),
            ("📊", Self::Gauge),
            ("🧭", Self::Gauge),
            ("📡", Self::Gauge),
            ("☀", Self::Gear),
            ("➕", Self::Plus),
            ("+", Self::Plus),
        ];
        for &(sym, ico) in prefixes {
            if let Some(rest) = trimmed.strip_prefix(sym) {
                return (ico, rest.trim());
            }
        }
        (Self::None, trimmed)
    }
}

impl SteamStyle {
    /// Returns `(stops[4], border_normal, border_hover, text_color)` matching `steam_button.py:133-146`.
    #[must_use]
    fn scheme(self) -> ([Color32; 4], Color32, Color32, Color32) {
        match self {
            Self::Brass => (
                [
                    Color32::from_rgb(0xff, 0xe8, 0x78), // BR_GLOW
                    Color32::from_rgb(0xe8, 0xc0, 0x30), // BR_LIGHT
                    Color32::from_rgb(0xc8, 0x90, 0x20), // BR_BASE
                    Color32::from_rgb(0x8a, 0x60, 0x10), // BR_MID
                ],
                Color32::from_rgb(0xc8, 0x90, 0x20),
                Color32::from_rgb(0xff, 0xe8, 0x78),
                Color32::from_rgb(0xff, 0xf2, 0xb8), // #fff2b8
            ),
            Self::Green => (
                [
                    Color32::from_rgb(0x4e, 0xc8, 0x38),
                    Color32::from_rgb(0x32, 0x94, 0x22),
                    Color32::from_rgb(0x1d, 0x64, 0x14),
                    Color32::from_rgb(0x10, 0x38, 0x0b),
                ],
                Color32::from_rgb(0x42, 0xa8, 0x2a),
                Color32::from_rgb(0x78, 0xe8, 0x48),
                Color32::from_rgb(0xdc, 0xff, 0xbe),
            ),
            Self::Red => (
                [
                    Color32::from_rgb(0xd8, 0x40, 0x20),
                    Color32::from_rgb(0x9e, 0x22, 0x10),
                    Color32::from_rgb(0x6b, 0x14, 0x0a),
                    Color32::from_rgb(0x3c, 0x0a, 0x06),
                ],
                Color32::from_rgb(0xb8, 0x30, 0x18),
                Color32::from_rgb(0xff, 0x68, 0x40),
                Color32::from_rgb(0xff, 0xd0, 0xb0),
            ),
            Self::Teal => (
                [
                    Color32::from_rgb(0x2a, 0xc4, 0xa0),
                    Color32::from_rgb(0x16, 0x86, 0x6e),
                    Color32::from_rgb(0x0d, 0x58, 0x48),
                    Color32::from_rgb(0x06, 0x33, 0x2a),
                ],
                Color32::from_rgb(0x22, 0x9c, 0x82),
                Color32::from_rgb(0x48, 0xe8, 0xc0),
                Color32::from_rgb(0xc0, 0xff, 0xf0),
            ),
            Self::Orange => (
                [
                    Color32::from_rgb(0xf4, 0x7c, 0x28),
                    Color32::from_rgb(0xbf, 0x4c, 0x18),
                    Color32::from_rgb(0x82, 0x2c, 0x0e),
                    Color32::from_rgb(0x46, 0x18, 0x08),
                ],
                Color32::from_rgb(0xd0, 0x60, 0x20),
                Color32::from_rgb(0xff, 0xa0, 0x48),
                Color32::from_rgb(0xff, 0xe2, 0xb8),
            ),
            Self::Dark => (
                [
                    Color32::from_rgb(0x4e, 0x2f, 0x16),
                    Color32::from_rgb(0x3a, 0x20, 0x0c),
                    Color32::from_rgb(0x26, 0x14, 0x08),
                    Color32::from_rgb(0x16, 0x0b, 0x04),
                ],
                Color32::from_rgb(0x8a, 0x60, 0x10),
                C::BR_LIGHT,
                C::TXT_CREAM,
            ),
            Self::Purple => (
                [
                    Color32::from_rgb(0xa8, 0x5c, 0xd8),
                    Color32::from_rgb(0x78, 0x36, 0xa8),
                    Color32::from_rgb(0x52, 0x20, 0x78),
                    Color32::from_rgb(0x32, 0x10, 0x4c),
                ],
                Color32::from_rgb(0x98, 0x4c, 0xc8),
                Color32::from_rgb(0xc8, 0x80, 0xf8),
                C::TXT_CREAM,
            ),
            Self::Blue => (
                [
                    Color32::from_rgb(0x3e, 0x8a, 0xd4),
                    Color32::from_rgb(0x24, 0x5e, 0x9c),
                    Color32::from_rgb(0x16, 0x3d, 0x6b),
                    Color32::from_rgb(0x0c, 0x24, 0x42),
                ],
                Color32::from_rgb(0x38, 0x7e, 0xc4),
                Color32::from_rgb(0x6c, 0xb4, 0xf8),
                C::TXT_CREAM,
            ),
        }
    }
}

/// Renders a richly beveled steampunk button (`SteamButton` 1:1) using automatic leading vector icon extraction.
pub fn steam_button(
    ui: &mut egui::Ui,
    text: &str,
    style: SteamStyle,
    min_size: Vec2,
    enabled: bool,
) -> egui::Response {
    let (icon, label) = SteamIcon::split_from_text(text);
    steam_button_with_icon(ui, label, icon, style, min_size, enabled)
}

/// Renders a richly beveled steampunk button with explicit `SteamIcon` (`steam_button.py` 1:1).
pub fn steam_button_with_icon(
    ui: &mut egui::Ui,
    label: &str,
    icon: SteamIcon,
    style: SteamStyle,
    min_size: Vec2,
    enabled: bool,
) -> egui::Response {
    let desired = Vec2::new(min_size.x.max(ui.available_width().min(min_size.x)), min_size.y);
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(desired, sense);
    let painter = ui.painter();

    let (w, h) = (rect.width(), rect.height());
    let r = (h * 0.34).min(8.0);
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let ofs = if pressed { 1.0_f32 } else { 0.0_f32 };

    // Drop shadow when not pressed
    if !pressed {
        let shadow_rect = Rect::from_min_size(
            rect.min + Vec2::new(1.0, 2.0),
            Vec2::new((w - 2.0).max(1.0), (h - 2.0).max(1.0)),
        );
        painter.rect_filled(
            shadow_rect,
            CornerRadius::same(r.round().clamp(1.0, 16.0) as u8),
            Color32::from_rgba_unmultiplied(0, 0, 0, 125),
        );
    }

    let body_rect = Rect::from_min_size(
        rect.min + Vec2::new(0.75, 0.75 + ofs),
        Vec2::new((w - 1.5).max(1.0), (h - 2.2).max(1.0)),
    );
    let corner = CornerRadius::same(r.round().clamp(1.0, 16.0) as u8);

    if !enabled {
        let (_, border_norm, _, _) = style.scheme();
        // Cast-iron disabled look with subtle style-tinted border so color roles remain legible
        fill_rrect_gradient_v(
            painter,
            body_rect,
            r,
            &[
                (0.0, Color32::from_rgb(0x28, 0x1c, 0x16)),
                (0.5, Color32::from_rgb(0x1e, 0x15, 0x10)),
                (1.0, Color32::from_rgb(0x15, 0x0e, 0x0b)),
            ],
        );
        let tinted_border = Color32::from_rgb(
            ((u16::from(border_norm.r()) * 4 + 0x3d * 6) / 10) as u8,
            ((u16::from(border_norm.g()) * 4 + 0x2a * 6) / 10) as u8,
            ((u16::from(border_norm.b()) * 4 + 0x18 * 6) / 10) as u8,
        );
        painter.rect_stroke(
            body_rect,
            corner,
            Stroke::new(1.2_f32, tinted_border),
            egui::StrokeKind::Middle,
        );
        let tc = Color32::from_rgb(0x88, 0x72, 0x5a);
        draw_button_content(painter, body_rect, h, icon, label, tc, false);
        return response;
    }

    let (stops, border_norm, border_hov, base_tc) = style.scheme();
    let border = if hovered { border_hov } else { border_norm };
    let tc = if pressed { base_tc.linear_multiply(0.86) } else { base_tc };

    if hovered && !pressed {
        fill_rrect_gradient_v(
            painter,
            body_rect,
            r,
            &[
                (0.00, stops[0]),
                (0.28, stops[1]),
                (0.72, stops[2]),
                (1.00, stops[3]),
            ],
        );
        // Warm central hover lamp glow
        fill_radial_ellipse_clipped(
            painter,
            body_rect,
            Pos2::new(body_rect.left() + w * 0.5, body_rect.top() + h * 0.45),
            w * 0.48,
            h * 0.46,
            Color32::from_rgba_unmultiplied(255, 232, 140, 42),
            Color32::from_rgba_unmultiplied(255, 210, 90, 0),
        );
    } else if pressed {
        fill_rrect_gradient_v(
            painter,
            body_rect,
            r,
            &[(0.00, stops[3]), (0.45, stops[2]), (1.00, stops[3])],
        );
    } else {
        fill_rrect_gradient_v(
            painter,
            body_rect,
            r,
            &[(0.00, stops[1]), (0.45, stops[2]), (1.00, stops[3])],
        );
    }

    // Top metallic bevel glare capsule
    let hl_rect = Rect::from_min_size(
        rect.min + Vec2::new(2.5, 2.2 + ofs),
        Vec2::new((w - 5.0).max(1.0), ((h - 4.0) * 0.42).max(2.0)),
    );
    let hl_a0 = if pressed { 12 } else { 62 };
    fill_rrect_gradient_v(
        painter,
        hl_rect,
        (r - 2.0).max(1.0),
        &[
            (0.0, Color32::from_rgba_unmultiplied(255, 248, 220, hl_a0)),
            (1.0, Color32::from_rgba_unmultiplied(255, 248, 220, 0)),
        ],
    );

    // Inner dark chamfer border & outer metallic border
    painter.rect_stroke(
        body_rect.shrink(1.5),
        CornerRadius::same((r - 1.5).max(1.0).round().clamp(1.0, 16.0) as u8),
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0, 0, 0, 90)),
        egui::StrokeKind::Middle,
    );
    painter.rect_stroke(
        body_rect,
        corner,
        Stroke::new(1.5_f32, border),
        egui::StrokeKind::Middle,
    );

    // Side knurling ticks (w >= 90)
    if w >= 90.0 {
        let knurl_col = Color32::from_rgba_unmultiplied(
            (border.r() as f32 * 0.74) as u8,
            (border.g() as f32 * 0.74) as u8,
            (border.b() as f32 * 0.74) as u8,
            220,
        );
        for frac in [0.30_f32, 0.50, 0.70] {
            let yy = rect.top() + h * frac + ofs;
            painter.line_segment(
                [Pos2::new(rect.left() + 4.5, yy), Pos2::new(rect.left() + 8.0, yy)],
                Stroke::new(0.9_f32, knurl_col),
            );
            painter.line_segment(
                [Pos2::new(rect.right() - 8.0, yy), Pos2::new(rect.right() - 4.5, yy)],
                Stroke::new(0.9_f32, knurl_col),
            );
        }
    }

    // 4 Corner slotted screws on tall wide console buttons (`w >= 150 && h >= 26`)
    if w >= 150.0 && h >= 26.0 {
        for pos in [
            Pos2::new(rect.left() + 11.0, rect.top() + 7.0 + ofs),
            Pos2::new(rect.right() - 11.0, rect.top() + 7.0 + ofs),
            Pos2::new(rect.left() + 11.0, rect.bottom() - 8.0 + ofs),
            Pos2::new(rect.right() - 11.0, rect.bottom() - 8.0 + ofs),
        ] {
            draw_slotted_screw(painter, pos, 2.0);
        }
    }

    draw_button_content(painter, body_rect, h, icon, label, tc, true);
    response
}

fn draw_button_content(
    painter: &egui::Painter,
    rect: Rect,
    h: f32,
    icon: SteamIcon,
    label: &str,
    tc: Color32,
    has_shadow: bool,
) {
    let font = FontId::proportional(if h <= 27.0 { 10.5 } else { 11.0 });
    let icon_sz = (h * 0.48).min(15.0);
    let cy = rect.center().y - 0.3;
    let shadow_col = Color32::from_rgba_unmultiplied(0, 0, 0, if has_shadow { 135 } else { 45 });

    if icon != SteamIcon::None && !label.is_empty() {
        let galley = painter.layout_no_wrap(label.to_owned(), font.clone(), tc);
        let text_w = galley.size().x;
        let gap = 8.0_f32;
        let total_w = icon_sz + gap + text_w;
        let start_x = rect.left() + ((rect.width() - total_w) * 0.5).max(12.0);
        let icon_cx = start_x + icon_sz * 0.5;
        draw_steampunk_icon(painter, icon, Pos2::new(icon_cx + 0.8, cy + 0.9), icon_sz, shadow_col);
        draw_steampunk_icon(painter, icon, Pos2::new(icon_cx, cy), icon_sz, tc);

        let text_x = start_x + icon_sz + gap;
        if has_shadow {
            painter.text(
                Pos2::new(text_x + 0.9, rect.center().y + 0.9),
                egui::Align2::LEFT_CENTER,
                label,
                font.clone(),
                shadow_col,
            );
        }
        painter.text(
            Pos2::new(text_x, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            font,
            tc,
        );
    } else if icon != SteamIcon::None {
        draw_steampunk_icon(painter, icon, Pos2::new(rect.center().x + 0.8, cy + 0.9), icon_sz + 1.0, shadow_col);
        draw_steampunk_icon(painter, icon, Pos2::new(rect.center().x, cy), icon_sz + 1.0, tc);
    } else {
        if has_shadow {
            painter.text(
                rect.center() + Vec2::new(0.9, 0.9),
                egui::Align2::CENTER_CENTER,
                label,
                font.clone(),
                shadow_col,
            );
        }
        painter.text(rect.center(), egui::Align2::CENTER_CENTER, label, font, tc);
    }
}

/// Vector Steampunk icon renderer 1:1 with `steampunk_icons.py`.
pub fn draw_steampunk_icon(
    p: &egui::Painter,
    icon: SteamIcon,
    center: Pos2,
    size: f32,
    color: Color32,
) {
    let r = size * 0.44;
    let sw = (size * 0.10).max(1.3);
    let stroke = Stroke::new(sw, color);
    let (cx, cy) = (center.x, center.y);

    match icon {
        SteamIcon::None => {}
        SteamIcon::Magnifier | SteamIcon::Dedup => {
            let lens_c = Pos2::new(cx - r * 0.18, cy - r * 0.18);
            let lens_r = r * 0.62;
            p.circle_stroke(lens_c, lens_r, stroke);
            let shine_pts = arc_pts(lens_c.x, lens_c.y, lens_r * 0.65, 120.0, 60.0, 7);
            p.add(Shape::line(shine_pts, Stroke::new((size * 0.06).max(0.8), color.linear_multiply(1.3))));
            p.line_segment(
                [
                    Pos2::new(lens_c.x + lens_r * 0.72, lens_c.y + lens_r * 0.72),
                    Pos2::new(cx + r * 0.92, cy + r * 0.92),
                ],
                Stroke::new((size * 0.14).max(1.8), color),
            );
            if icon == SteamIcon::Dedup {
                p.circle_filled(Pos2::new(lens_c.x - 1.6, lens_c.y), 1.4, color);
                p.circle_filled(Pos2::new(lens_c.x + 1.8, lens_c.y), 1.4, color);
            }
        }
        SteamIcon::Gear => {
            p.circle_stroke(center, r * 0.56, stroke);
            p.circle_stroke(center, r * 0.22, stroke);
            for i in 0..8 {
                let a = (i as f32 * 45.0).to_radians();
                p.line_segment(
                    [
                        Pos2::new(cx + a.cos() * r * 0.58, cy + a.sin() * r * 0.58),
                        Pos2::new(cx + a.cos() * r * 0.95, cy + a.sin() * r * 0.95),
                    ],
                    stroke,
                );
            }
        }
        SteamIcon::Wrench => {
            p.line_segment(
                [Pos2::new(cx - r * 0.72, cy + r * 0.72), Pos2::new(cx + r * 0.35, cy - r * 0.35)],
                stroke,
            );
            let jaw = arc_pts(cx + r * 0.54, cy - r * 0.50, r * 0.42, 40.0, 260.0, 12);
            p.add(Shape::line(jaw, stroke));
            p.circle_stroke(Pos2::new(cx - r * 0.72, cy + r * 0.72), r * 0.20, stroke);
        }
        SteamIcon::Scroll => {
            let sr = Rect::from_min_size(Pos2::new(cx - r * 0.65, cy - r * 0.78), Vec2::new(r * 1.3, r * 1.56));
            p.rect_stroke(sr, CornerRadius::same(2), stroke, egui::StrokeKind::Middle);
            p.line_segment([Pos2::new(cx - r * 0.38, cy - r * 0.30), Pos2::new(cx + r * 0.38, cy - r * 0.30)], stroke);
            p.line_segment([Pos2::new(cx - r * 0.38, cy + r * 0.05), Pos2::new(cx + r * 0.38, cy + r * 0.05)], stroke);
            p.line_segment([Pos2::new(cx - r * 0.38, cy + r * 0.40), Pos2::new(cx + r * 0.18, cy + r * 0.40)], stroke);
        }
        SteamIcon::Folder | SteamIcon::FolderOut | SteamIcon::FolderOpen => {
            let pts = vec![
                Pos2::new(cx - r * 0.85, cy - r * 0.55),
                Pos2::new(cx - r * 0.25, cy - r * 0.55),
                Pos2::new(cx - r * 0.05, cy - r * 0.32),
                Pos2::new(cx + r * 0.85, cy - r * 0.32),
                Pos2::new(cx + r * 0.85, cy + r * 0.65),
                Pos2::new(cx - r * 0.85, cy + r * 0.65),
            ];
            p.add(Shape::closed_line(pts, stroke));
            if icon == SteamIcon::FolderOut {
                p.line_segment(
                    [Pos2::new(cx - r * 0.15, cy + r * 0.32), Pos2::new(cx + r * 0.38, cy - r * 0.05)],
                    stroke,
                );
            }
        }
        SteamIcon::Disk => {
            p.circle_stroke(center, r * 0.85, stroke);
            p.circle_stroke(center, r * 0.26, stroke);
            let arc = arc_pts(cx, cy, r * 0.58, 30.0, 85.0, 8);
            p.add(Shape::line(arc, Stroke::new((size * 0.06).max(0.8), color.linear_multiply(1.25))));
        }
        SteamIcon::Pause => {
            p.rect_filled(Rect::from_min_size(Pos2::new(cx - r * 0.55, cy - r * 0.7), Vec2::new(r * 0.36, r * 1.4)), 1.0, color);
            p.rect_filled(Rect::from_min_size(Pos2::new(cx + r * 0.19, cy - r * 0.7), Vec2::new(r * 0.36, r * 1.4)), 1.0, color);
        }
        SteamIcon::Play => {
            p.add(Shape::convex_polygon(
                vec![
                    Pos2::new(cx - r * 0.45, cy - r * 0.72),
                    Pos2::new(cx + r * 0.72, cy),
                    Pos2::new(cx - r * 0.45, cy + r * 0.72),
                ],
                color,
                Stroke::NONE,
            ));
        }
        SteamIcon::Stop => {
            p.line_segment([Pos2::new(cx - r * 0.65, cy - r * 0.65), Pos2::new(cx + r * 0.65, cy + r * 0.65)], stroke);
            p.line_segment([Pos2::new(cx + r * 0.65, cy - r * 0.65), Pos2::new(cx - r * 0.65, cy + r * 0.65)], stroke);
        }
        SteamIcon::Undo => {
            let arc = arc_pts(cx, cy + r * 0.1, r * 0.62, -60.0, 210.0, 12);
            p.add(Shape::line(arc, stroke));
            p.line_segment([Pos2::new(cx - r * 0.68, cy - r * 0.15), Pos2::new(cx - r * 0.35, cy - r * 0.52)], stroke);
            p.line_segment([Pos2::new(cx - r * 0.68, cy - r * 0.15), Pos2::new(cx - r * 0.28, cy + r * 0.05)], stroke);
        }
        SteamIcon::Eye => {
            let mut top = quad_bezier(
                Pos2::new(cx - r * 0.9, cy),
                Pos2::new(cx, cy - r * 0.85),
                Pos2::new(cx + r * 0.9, cy),
                8,
            );
            let bot = quad_bezier(
                Pos2::new(cx + r * 0.9, cy),
                Pos2::new(cx, cy + r * 0.85),
                Pos2::new(cx - r * 0.9, cy),
                8,
            );
            top.extend(bot);
            p.add(Shape::closed_line(top, stroke));
            p.circle_stroke(center, r * 0.32, stroke);
        }
        SteamIcon::Refresh => {
            let arc_r = r * 0.78;
            p.add(Shape::line(arc_pts(cx, cy, arc_r, 25.0, 135.0, 10), stroke));
            p.add(Shape::line(arc_pts(cx, cy, arc_r, 205.0, 135.0, 10), stroke));
            let a1 = 25.0_f32.to_radians();
            let tip1 = Pos2::new(cx + a1.cos() * arc_r, cy - a1.sin() * arc_r);
            p.add(Shape::convex_polygon(
                vec![
                    Pos2::new(tip1.x + r * 0.22, tip1.y + r * 0.14),
                    Pos2::new(tip1.x - r * 0.08, tip1.y - r * 0.28),
                    Pos2::new(tip1.x - r * 0.34, tip1.y + r * 0.12),
                ],
                color,
                Stroke::NONE,
            ));
            let a2 = 205.0_f32.to_radians();
            let tip2 = Pos2::new(cx + a2.cos() * arc_r, cy - a2.sin() * arc_r);
            p.add(Shape::convex_polygon(
                vec![
                    Pos2::new(tip2.x - r * 0.22, tip2.y - r * 0.14),
                    Pos2::new(tip2.x + r * 0.08, tip2.y + r * 0.28),
                    Pos2::new(tip2.x + r * 0.34, tip2.y - r * 0.12),
                ],
                color,
                Stroke::NONE,
            ));
        }
        SteamIcon::Reset => {
            let arc_r = r * 0.78;
            p.add(Shape::line(arc_pts(cx, cy, arc_r, -35.0, 250.0, 14), stroke));
            let a = 215.0_f32.to_radians();
            let tip = Pos2::new(cx + a.cos() * arc_r, cy - a.sin() * arc_r);
            p.add(Shape::convex_polygon(
                vec![
                    Pos2::new(tip.x - r * 0.10, tip.y + r * 0.30),
                    Pos2::new(tip.x - r * 0.28, tip.y - r * 0.22),
                    Pos2::new(tip.x + r * 0.26, tip.y - r * 0.04),
                ],
                color,
                Stroke::NONE,
            ));
            p.circle_filled(center, r * 0.18, color);
        }
        SteamIcon::Bolt => {
            let mut shape = PathShape::convex_polygon(
                vec![
                    Pos2::new(cx + r * 0.15, cy - r * 0.92),
                    Pos2::new(cx - r * 0.62, cy + r * 0.06),
                    Pos2::new(cx - r * 0.04, cy + r * 0.06),
                    Pos2::new(cx - r * 0.18, cy + r * 0.92),
                    Pos2::new(cx + r * 0.62, cy - r * 0.08),
                    Pos2::new(cx + r * 0.04, cy - r * 0.08),
                ],
                color,
                Stroke::NONE,
            );
            shape.closed = true;
            p.add(Shape::Path(shape));
        }
        SteamIcon::Check => {
            let st = Stroke::new((size * 0.15).max(1.8), color);
            p.add(Shape::line(
                vec![
                    Pos2::new(cx - r * 0.68, cy + r * 0.04),
                    Pos2::new(cx - r * 0.16, cy + r * 0.58),
                    Pos2::new(cx + r * 0.74, cy - r * 0.52),
                ],
                st,
            ));
        }
        SteamIcon::Star => {
            let mut pts = Vec::with_capacity(10);
            for i in 0..10 {
                let ang = (-90.0 + i as f32 * 36.0).to_radians();
                let rad = r * if i % 2 == 0 { 0.92 } else { 0.40 };
                pts.push(Pos2::new(cx + ang.cos() * rad, cy + ang.sin() * rad));
            }
            p.add(Shape::closed_line(pts, stroke));
        }
        SteamIcon::Gauge => {
            p.add(Shape::line(arc_pts(cx, cy + r * 0.10, r * 0.85, 0.0, 180.0, 10), stroke));
            p.line_segment([Pos2::new(cx, cy + r * 0.25), Pos2::new(cx + r * 0.48, cy - r * 0.45)], stroke);
            p.circle_filled(Pos2::new(cx, cy + r * 0.25), r * 0.16, color);
        }
        SteamIcon::Plus => {
            p.line_segment([Pos2::new(cx - r * 0.68, cy), Pos2::new(cx + r * 0.68, cy)], stroke);
            p.line_segment([Pos2::new(cx, cy - r * 0.68), Pos2::new(cx, cy + r * 0.68)], stroke);
        }
    }
}

fn arc_pts(cx: f32, cy: f32, r: f32, start_deg: f32, span_deg: f32, steps: usize) -> Vec<Pos2> {
    (0..=steps)
        .map(|i| {
            let rad = (start_deg + span_deg * (i as f32 / steps as f32)).to_radians();
            Pos2::new(cx + r * rad.cos(), cy - r * rad.sin())
        })
        .collect()
}

fn quad_bezier(p0: Pos2, p1: Pos2, p2: Pos2, steps: usize) -> Vec<Pos2> {
    (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let mt = 1.0 - t;
            Pos2::new(
                mt * mt * p0.x + 2.0 * mt * t * p1.x + t * t * p2.x,
                mt * mt * p0.y + 2.0 * mt * t * p1.y + t * t * p2.y,
            )
        })
        .collect()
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
        for i in 0..=6 {
            let f = i as f32 / 6.0;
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

fn fill_radial_ellipse_clipped(
    p: &egui::Painter,
    clip_rect: Rect,
    center: Pos2,
    rx: f32,
    ry: f32,
    inner: Color32,
    outer: Color32,
) {
    if rx <= 0.5 || ry <= 0.5 {
        return;
    }
    let segs = 18;
    let mut mesh = Mesh::default();
    mesh.vertices.push(Vertex { pos: center, uv: Pos2::ZERO, color: inner });
    for i in 0..segs {
        let a = (i as f32 / segs as f32) * PI * 2.0;
        let px = (center.x + rx * a.cos()).clamp(clip_rect.left(), clip_rect.right());
        let py = (center.y + ry * a.sin()).clamp(clip_rect.top(), clip_rect.bottom());
        mesh.vertices.push(Vertex { pos: Pos2::new(px, py), uv: Pos2::ZERO, color: outer });
    }
    for i in 0..segs {
        let next = (i + 1) % segs;
        mesh.indices.extend_from_slice(&[0, 1 + i as u32, 1 + next as u32]);
    }
    p.add(Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_vector_icons_and_matches_python_brass_text_color() {
        assert_eq!(SteamIcon::split_from_text("🔍  СНЯТЬ ОПИСЬ"), (SteamIcon::Magnifier, "СНЯТЬ ОПИСЬ"));
        assert_eq!(SteamIcon::split_from_text("✕"), (SteamIcon::Stop, ""));
        assert_eq!(SteamIcon::split_from_text("ТОМ"), (SteamIcon::None, "ТОМ"));

        let (_, _, _, brass_tc) = SteamStyle::Brass.scheme();
        assert_eq!(brass_tc, Color32::from_rgb(0xff, 0xf2, 0xb8));
        let (_, _, _, green_tc) = SteamStyle::Green.scheme();
        assert_eq!(green_tc, Color32::from_rgb(0xdc, 0xff, 0xbe));
    }
}
