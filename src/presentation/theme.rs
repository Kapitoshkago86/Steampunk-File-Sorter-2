use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Pos2, Rect, Stroke, Vec2};
use std::sync::Arc;

/// Exact Steampunk color palette ported 1:1 from Version 1 (`src/presentation/gui/theme.py`).
pub struct C;

/// Steampunk color constants matching `src/presentation/gui/theme.py` (`main_window.png`).
impl C {
    // Backgrounds
    pub const BG_ABYSS: Color32 = Color32::from_rgb(0x0d, 0x08, 0x04);
    pub const BG_DEEP: Color32 = Color32::from_rgb(0x15, 0x0c, 0x04);
    pub const BG_DARK: Color32 = Color32::from_rgb(0x1e, 0x10, 0x06);
    pub const BG_MID: Color32 = Color32::from_rgb(0x2c, 0x16, 0x08);
    pub const BG_PANEL: Color32 = Color32::from_rgb(0x38, 0x18, 0x0a);
    pub const BG_CARD: Color32 = Color32::from_rgb(0x42, 0x1c, 0x0c);
    pub const BG_HOVER: Color32 = Color32::from_rgb(0x50, 0x22, 0x0e);

    // Brass
    pub const BR_SHADOW: Color32 = Color32::from_rgb(0x2a, 0x1c, 0x06);
    pub const BR_DARK: Color32 = Color32::from_rgb(0x4a, 0x30, 0x08);
    pub const BR_MID: Color32 = Color32::from_rgb(0x7a, 0x50, 0x10);
    pub const BR_BASE: Color32 = Color32::from_rgb(0xc8, 0x90, 0x20);
    pub const BR_LIGHT: Color32 = Color32::from_rgb(0xe8, 0xc0, 0x30);
    pub const BR_SHINE: Color32 = Color32::from_rgb(0xf8, 0xe0, 0x40);
    pub const BR_GLOW: Color32 = Color32::from_rgb(0xff, 0xe8, 0x78);

    // Copper
    pub const CU_DARK: Color32 = Color32::from_rgb(0x7a, 0x3a, 0x10);
    pub const CU_MID: Color32 = Color32::from_rgb(0xb8, 0x58, 0x20);
    pub const CU_LIGHT: Color32 = Color32::from_rgb(0xe0, 0x78, 0x30);
    pub const CU_BRIGHT: Color32 = Color32::from_rgb(0xf0, 0x98, 0x40);

    // Locomotive Wood & Iron palette (from `locomotive/config.py`)
    pub const WD_LIGHT: Color32 = Color32::from_rgb(0x7a, 0x38, 0x20);
    pub const WD_BASE: Color32 = Color32::from_rgb(0x5a, 0x28, 0x10);
    pub const WD_MID: Color32 = Color32::from_rgb(0x3e, 0x1c, 0x08);
    pub const WD_DARK: Color32 = Color32::from_rgb(0x26, 0x10, 0x04);
    pub const FE_LIGHT: Color32 = Color32::from_rgb(0xc8, 0xc8, 0xc8);
    pub const FE_BASE: Color32 = Color32::from_rgb(0x78, 0x78, 0x78);
    pub const FE_DARK: Color32 = Color32::from_rgb(0x3a, 0x38, 0x34);

    // Text
    pub const TXT_GOLD: Color32 = Color32::from_rgb(0xf5, 0xe0, 0x60);
    pub const TXT_PARCH: Color32 = Color32::from_rgb(0xe8, 0xc8, 0x78);
    pub const TXT_CREAM: Color32 = Color32::from_rgb(0xd0, 0xa8, 0x58);
    pub const TXT_DIM: Color32 = Color32::from_rgb(0x90, 0x70, 0x40);
    pub const TXT_FADED: Color32 = Color32::from_rgb(0x60, 0x48, 0x28);

    // LEDs
    pub const LED_HOT: Color32 = Color32::from_rgb(0xff, 0x3a, 0x10);
    pub const LED_WARM: Color32 = Color32::from_rgb(0xff, 0x88, 0x20);
    pub const LED_AMBER: Color32 = Color32::from_rgb(0xff, 0xb8, 0x30);
    pub const LED_LIME: Color32 = Color32::from_rgb(0x80, 0xe8, 0x20);
    pub const LED_GREEN: Color32 = Color32::from_rgb(0x30, 0xd0, 0x60);
    pub const LED_TEAL: Color32 = Color32::from_rgb(0x20, 0xc8, 0xa0);
    pub const LED_BLUE: Color32 = Color32::from_rgb(0x40, 0x90, 0xe0);
    pub const LED_PURPLE: Color32 = Color32::from_rgb(0x90, 0x40, 0xd0);

    // Steam
    pub const STEAM1: Color32 = Color32::from_rgba_premultiplied(220, 200, 180, 80);
    pub const STEAM2: Color32 = Color32::from_rgba_premultiplied(200, 180, 160, 50);
    pub const STEAM3: Color32 = Color32::from_rgba_premultiplied(20, 18, 16, 25);
}

/// Applies steampunk dark espresso & brass visuals and loads Cyrillic fonts (Georgia / Courier New).
pub fn configure_steampunk_style(ctx: &egui::Context) {
    load_windows_fonts(ctx);

    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = C::BG_DEEP;
    visuals.panel_fill = C::BG_DEEP;
    visuals.faint_bg_color = C::BG_DARK;
    visuals.extreme_bg_color = C::BG_ABYSS;
    visuals.code_bg_color = C::BG_ABYSS;

    visuals.widgets.noninteractive.bg_fill = C::BG_PANEL;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, C::BR_DARK);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, C::TXT_PARCH);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(4);

    visuals.widgets.inactive.bg_fill = C::BG_CARD;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, C::BR_MID);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, C::TXT_GOLD);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(4);

    visuals.widgets.hovered.bg_fill = C::BG_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.2_f32, C::BR_BASE);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, C::BR_GLOW);

    visuals.widgets.active.bg_fill = C::BR_DARK;
    visuals.widgets.active.bg_stroke = Stroke::new(1.5_f32, C::BR_LIGHT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, C::TXT_GOLD);

    visuals.selection.bg_fill = C::CU_MID;
    visuals.selection.stroke = Stroke::new(1.0_f32, C::BR_LIGHT);
    visuals.window_stroke = Stroke::new(2.0_f32, C::BR_BASE);
    visuals.window_corner_radius = CornerRadius::same(6);

    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, visuals.clone());
    ctx.set_visuals_of(egui::Theme::Light, visuals);
}

/// Draws an always-dark recessed mahogany `TextEdit` matching Python's `QLineEdit` (`#110904`).
pub fn dark_text_edit(
    ui: &mut egui::Ui,
    text: &mut String,
    hint: &str,
    text_color: Color32,
    width: f32,
) -> egui::Response {
    egui::Frame::new()
        .fill(Color32::from_rgb(0x11, 0x09, 0x04))
        .stroke(Stroke::new(1.0_f32, C::BR_DARK))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(egui::Margin::symmetric(6, 3))
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::singleline(text)
                    .hint_text(egui::RichText::new(hint).color(C::TXT_DIM))
                    .text_color(text_color)
                    .background_color(Color32::from_rgb(0x11, 0x09, 0x04))
                    .frame(false)
                    .desired_width((width - 14.0).max(60.0)),
            )
        })
        .inner
}

/// Custom steampunk brass-framed checkbox replacing default egui checkbox visuals.
pub fn steampunk_checkbox(ui: &mut egui::Ui, checked: &mut bool, label: &str) -> egui::Response {
    ui.horizontal(|ui| {
        let (box_rect, resp) = ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::click());
        let p = ui.painter();
        p.rect_filled(box_rect, CornerRadius::same(3), C::BG_ABYSS);
        p.rect_stroke(
            box_rect,
            CornerRadius::same(3),
            Stroke::new(1.1_f32, if *checked { C::BR_LIGHT } else { C::BR_MID }),
            egui::StrokeKind::Inside,
        );
        if *checked {
            let inner = box_rect.shrink(3.2);
            p.rect_filled(inner, CornerRadius::same(1), C::BR_BASE);
            p.line_segment(
                [Pos2::new(inner.left() + 1.0, inner.center().y), Pos2::new(inner.center().x - 0.5, inner.bottom() - 1.0)],
                Stroke::new(1.8_f32, C::BG_ABYSS),
            );
            p.line_segment(
                [Pos2::new(inner.center().x - 0.5, inner.bottom() - 1.0), Pos2::new(inner.right() - 0.5, inner.top() + 1.0)],
                Stroke::new(1.8_f32, C::BG_ABYSS),
            );
        }
        let lbl_resp = ui.add(
            egui::Label::new(egui::RichText::new(label).size(10.0).color(C::TXT_PARCH))
                .sense(egui::Sense::click()),
        );
        if resp.clicked() || lbl_resp.clicked() {
            *checked = !*checked;
        }
        resp.union(lbl_resp)
    })
    .inner
}

fn load_windows_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let candidates = [
        ("georgia", r"C:\Windows\Fonts\georgia.ttf", FontFamily::Proportional),
        ("segoeui", r"C:\Windows\Fonts\segoeui.ttf", FontFamily::Proportional),
        ("cour", r"C:\Windows\Fonts\cour.ttf", FontFamily::Monospace),
        ("consolas", r"C:\Windows\Fonts\consola.ttf", FontFamily::Monospace),
    ];

    for (name, path, family) in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert(name.to_owned(), Arc::new(FontData::from_owned(bytes)));
            fonts
                .families
                .entry(family)
                .or_default()
                .insert(0, name.to_owned());
        }
    }
    ctx.set_fonts(fonts);
}

/// Draws a crisp vertical linear gradient mesh across `rect` (`top_col -> bottom_col`).
pub fn draw_vertical_gradient(
    painter: &egui::Painter,
    rect: Rect,
    top_col: Color32,
    bottom_col: Color32,
) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top_col);
    mesh.colored_vertex(rect.right_top(), top_col);
    mesh.colored_vertex(rect.right_bottom(), bottom_col);
    mesh.colored_vertex(rect.left_bottom(), bottom_col);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}

/// Draws a multi-stop vertical metallic gradient across `rect`.
pub fn draw_multi_gradient_v(painter: &egui::Painter, rect: Rect, stops: &[(f32, Color32)]) {
    if stops.len() < 2 {
        if let Some((_, c)) = stops.first() {
            painter.rect_filled(rect, 0.0, *c);
        }
        return;
    }
    for pair in stops.windows(2) {
        let (t0, c0) = pair[0];
        let (t1, c1) = pair[1];
        let band = Rect::from_min_max(
            Pos2::new(rect.left(), rect.top() + rect.height() * t0),
            Pos2::new(rect.right(), rect.top() + rect.height() * t1),
        );
        draw_vertical_gradient(painter, band, c0, c1);
    }
}

/// Draws a horizontal linear gradient across `rect`.
pub fn draw_horizontal_gradient(
    painter: &egui::Painter,
    rect: Rect,
    left_col: Color32,
    right_col: Color32,
) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), left_col);
    mesh.colored_vertex(rect.right_top(), right_col);
    mesh.colored_vertex(rect.right_bottom(), right_col);
    mesh.colored_vertex(rect.left_bottom(), left_col);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}

/// Draws a 5px vertical copper pipe along `x` matching Python's `CopperSidePipe`.
pub fn draw_vertical_copper_pipe(painter: &egui::Painter, x: f32, y_top: f32, y_bot: f32) {
    let pipe = Rect::from_min_max(Pos2::new(x - 2.5, y_top), Pos2::new(x + 2.5, y_bot));
    draw_horizontal_gradient(painter, pipe, C::CU_DARK, C::CU_MID);
    painter.line_segment(
        [Pos2::new(x - 0.8, y_top), Pos2::new(x - 0.8, y_bot)],
        Stroke::new(1.0_f32, C::CU_BRIGHT),
    );
    let mut cy = y_top + 48.0;
    while cy < y_bot - 28.0 {
        let joint = Rect::from_center_size(Pos2::new(x, cy), Vec2::new(8.0, 6.0));
        painter.rect_filled(joint, 1.0, C::BR_BASE);
        painter.rect_stroke(joint, 1.0, Stroke::new(0.8_f32, C::BR_DARK), egui::StrokeKind::Inside);
        cy += 96.0;
    }
}

/// Draws a riveted brass-bordered steampunk card container (`BrassPanelFrame`) matching Python v1.
pub fn brass_panel<R>(
    ui: &mut egui::Ui,
    title: Option<&str>,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let frame = egui::Frame::new()
        .fill(Color32::from_rgb(0x1b, 0x0e, 0x05))
        .stroke(Stroke::new(1.8_f32, C::BR_BASE))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(9, 7));

    let resp = frame.show(ui, |ui| {
        if let Some(title_text) = title {
            draw_section_header(ui, title_text);
            ui.add_space(4.0);
        }
        add_contents(ui)
    });

    let rect = resp.response.rect;
    let painter = ui.painter();
    // Inner top recessed shadow & outer bevel
    painter.line_segment(
        [rect.left_top() + Vec2::new(3.0, 2.0), rect.right_top() + Vec2::new(-3.0, 2.0)],
        Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(0, 0, 0, 125)),
    );
    painter.rect_stroke(
        rect.shrink(1.5),
        CornerRadius::same(3),
        Stroke::new(0.9_f32, Color32::from_rgba_unmultiplied(232, 192, 48, 95)),
        egui::StrokeKind::Inside,
    );
    draw_victorian_corners(painter, rect, C::BR_LIGHT);
    let offset = 6.0_f32;
    for pos in [
        Pos2::new(rect.left() + offset, rect.top() + offset),
        Pos2::new(rect.right() - offset, rect.top() + offset),
        Pos2::new(rect.left() + offset, rect.bottom() - offset),
        Pos2::new(rect.right() - offset, rect.bottom() - offset),
    ] {
        draw_slotted_screw(painter, pos, 2.3);
    }

    resp.inner
}

/// Draws a clean Victorian chassis backdrop (`ChassisBackground`) with warm mahogany/bronze
/// gradient, soft gas-lamp top glow, subtle horizontal grain, and riveted brass perimeter border.
pub fn draw_chassis_background(painter: &egui::Painter, rect: Rect) {
    draw_multi_gradient_v(
        painter,
        rect,
        &[
            (0.0, Color32::from_rgb(0x23, 0x13, 0x07)),
            (0.32, Color32::from_rgb(0x16, 0x0b, 0x04)),
            (0.75, Color32::from_rgb(0x11, 0x08, 0x03)),
            (1.0, Color32::from_rgb(0x0c, 0x05, 0x02)),
        ],
    );

    // Top warm gas-lamp glow band
    let glow_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width(), rect.height().min(140.0)));
    draw_vertical_gradient(
        painter,
        glow_rect,
        Color32::from_rgba_unmultiplied(255, 185, 80, 18),
        Color32::TRANSPARENT,
    );

    // Subtle horizontal mahogany / brushed-bronze grain (no grid, no circles)
    let grain_col = Color32::from_rgba_unmultiplied(200, 145, 55, 5);
    let mut by = rect.top() + 6.0;
    while by < rect.bottom() {
        painter.line_segment(
            [Pos2::new(rect.left(), by), Pos2::new(rect.right(), by)],
            Stroke::new(1.0_f32, grain_col),
        );
        by += 14.0;
    }

    // Soft bottom vignette for depth
    let bot_h = rect.height().min(90.0);
    let bot_rect = Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - bot_h), rect.max);
    draw_vertical_gradient(
        painter,
        bot_rect,
        Color32::TRANSPARENT,
        Color32::from_rgba_unmultiplied(0, 0, 0, 55),
    );

    // Outer double brass chassis border with subtle corner rivets
    painter.rect_stroke(
        rect.shrink(1.0),
        0.0,
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(138, 94, 24, 95)),
        egui::StrokeKind::Inside,
    );
    painter.rect_stroke(
        rect.shrink(4.0),
        0.0,
        Stroke::new(0.7_f32, Color32::from_rgba_unmultiplied(92, 60, 16, 60)),
        egui::StrokeKind::Inside,
    );
}

/// Draws ornate Victorian filigree corner brackets with curved arc & accent bead.
pub fn draw_victorian_corners(painter: &egui::Painter, rect: Rect, color: Color32) {
    let len = 11.0_f32;
    let stroke = Stroke::new(1.2_f32, color);
    let inner_stroke = Stroke::new(0.8_f32, Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 150));
    let corners = [
        (rect.left_top() + Vec2::new(2.5, 2.5), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0)),
        (rect.right_top() + Vec2::new(-2.5, 2.5), Vec2::new(-1.0, 0.0), Vec2::new(0.0, 1.0)),
        (rect.left_bottom() + Vec2::new(2.5, -2.5), Vec2::new(1.0, 0.0), Vec2::new(0.0, -1.0)),
        (rect.right_bottom() + Vec2::new(-2.5, -2.5), Vec2::new(-1.0, 0.0), Vec2::new(0.0, -1.0)),
    ];
    for (p, dx, dy) in corners {
        painter.line_segment([p, p + dx * len], stroke);
        painter.line_segment([p, p + dy * len], stroke);
        // Inner diagonal filigree curl
        painter.line_segment([p + dx * 6.0, p + dy * 6.0], inner_stroke);
        painter.circle_filled(p + dx * 2.5 + dy * 2.5, 1.2, color);
    }
}

/// Draws a slotted brass screw head with metallic highlight and diagonal slot.
pub fn draw_slotted_screw(painter: &egui::Painter, center: Pos2, radius: f32) {
    draw_rivet(painter, center, radius);
    let d = radius * 0.65;
    painter.line_segment(
        [center - Vec2::new(d, d), center + Vec2::new(d, d)],
        Stroke::new(0.8_f32, C::BG_ABYSS),
    );
}

/// Draws a single metallic brass rivet with drop shadow and specular highlight.
pub fn draw_rivet(painter: &egui::Painter, center: Pos2, radius: f32) {
    painter.circle_filled(center + Vec2::new(0.6, 0.8), radius, C::BG_ABYSS);
    painter.circle_filled(center, radius, C::BR_BASE);
    painter.circle_stroke(center, radius, Stroke::new(0.7_f32, C::BR_DARK));
    painter.circle_filled(center - Vec2::new(radius * 0.28, radius * 0.28), radius * 0.35, C::BR_GLOW);
}

/// Draws a riveted section header bar matching Python's `RivetedSectionHeader` (`• ◦ ⚙ TITLE ◦ •`).
pub fn draw_section_header(ui: &mut egui::Ui, title: &str) {
    let width = ui.available_width().max(60.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 22.0), egui::Sense::hover());
    let painter = ui.painter();

    draw_multi_gradient_v(
        painter,
        rect,
        &[
            (0.0, Color32::from_rgb(0x3a, 0x22, 0x08)),
            (0.5, Color32::from_rgb(0x26, 0x15, 0x05)),
            (1.0, Color32::from_rgb(0x14, 0x0b, 0x02)),
        ],
    );
    // Top specular brass line & bottom copper bar
    painter.line_segment(
        [rect.left_top() + Vec2::new(2.0, 0.5), rect.right_top() + Vec2::new(-2.0, 0.5)],
        Stroke::new(0.9_f32, Color32::from_rgba_unmultiplied(0xe8, 0xc0, 0x30, 95)),
    );
    painter.line_segment(
        [rect.left_bottom() + Vec2::new(1.0, -1.0), rect.right_bottom() + Vec2::new(-1.0, -1.0)],
        Stroke::new(1.8_f32, C::CU_MID),
    );

    let cy = rect.center().y;
    for rx in [rect.left() + 8.0, rect.right() - 8.0] {
        draw_rivet(painter, Pos2::new(rx, cy), 2.5);
    }
    if width > 140.0 {
        for rx in [rect.left() + 20.0, rect.right() - 20.0] {
            draw_rivet(painter, Pos2::new(rx, cy), 1.8);
        }
    }
    if width > 200.0 {
        for rx in [rect.left() + 31.0, rect.right() - 31.0] {
            painter.circle_filled(Pos2::new(rx, cy), 1.1, C::BR_MID);
        }
    }

    let formatted = format!("⚙ {title}");
    painter.text(
        rect.center() + Vec2::new(0.8, 0.9),
        egui::Align2::CENTER_CENTER,
        &formatted,
        egui::FontId::proportional(11.0),
        C::BG_ABYSS,
    );
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        formatted,
        egui::FontId::proportional(11.0),
        C::TXT_GOLD,
    );
}

/// Draws a shaded horizontal copper pipe divider with circular brass end-flanges.
pub fn draw_copper_divider(ui: &mut egui::Ui) {
    let width = ui.available_width().max(40.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 9.0), egui::Sense::hover());
    let painter = ui.painter();
    let y = rect.center().y;
    let pipe = Rect::from_min_max(Pos2::new(rect.left() + 8.0, y - 2.0), Pos2::new(rect.right() - 8.0, y + 2.0));
    draw_multi_gradient_v(
        painter,
        pipe,
        &[
            (0.0, C::CU_BRIGHT),
            (0.4, C::CU_MID),
            (0.8, C::CU_DARK),
            (1.0, Color32::from_rgb(0x40, 0x18, 0x06)),
        ],
    );
    // Center cast-brass coupling collar with rivet
    if width > 90.0 {
        let mid = Pos2::new(rect.center().x, y);
        let collar = Rect::from_center_size(mid, Vec2::new(10.0, 6.5));
        draw_vertical_gradient(painter, collar, C::BR_SHINE, C::BR_DARK);
        painter.rect_stroke(collar, 1.0, Stroke::new(0.8_f32, C::BG_ABYSS), egui::StrokeKind::Inside);
        draw_rivet(painter, mid, 1.3);
    }
    for fx in [rect.left() + 11.0, rect.right() - 11.0] {
        let pos = Pos2::new(fx, y);
        painter.circle_filled(pos, 3.8, C::BR_BASE);
        painter.circle_stroke(pos, 3.8, Stroke::new(0.8_f32, C::BR_DARK));
        painter.circle_filled(pos, 1.5, C::BG_ABYSS);
    }
}

/// Formats byte count into compact human-readable Russian string.
#[must_use]
pub fn format_bytes(bytes: u64) -> String {
    crate::domain::entities::format_bytes(bytes)
}

/// Paints a small glowing LED indicator dot.
pub fn draw_led_dot(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32, lit: bool) {
    if lit {
        painter.circle_filled(center, radius * 1.9, Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 45));
        painter.circle_filled(center, radius, color);
        painter.circle_filled(center - Vec2::new(radius * 0.28, radius * 0.28), radius * 0.35, Color32::WHITE);
    } else {
        painter.circle_filled(center, radius, C::BG_ABYSS);
        painter.circle_stroke(center, radius, Stroke::new(1.0_f32, C::BR_DARK));
    }
}

/// Helper to create a `Rect` safely without unused warnings.
#[must_use]
pub fn padded_rect(rect: Rect, pad: f32) -> Rect {
    rect.shrink(pad)
}
