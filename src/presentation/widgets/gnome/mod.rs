pub mod ai_bridge;
pub mod guide;
pub mod spotlight;

use crate::domain::entities::{AppSettings, GnomeAiMode, HardwareInfo};
use crate::infrastructure::local_ai::{
    GnomeLiveSnapshot, build_offline_hardware_advice,
};
use crate::presentation::theme::{
    C, dark_text_edit, draw_slotted_screw, draw_victorian_corners,
};
use ai_bridge::GnomeAiBridge;
use eframe::egui::{
    self, Color32, CornerRadius, FontId, Mesh, Order, Pos2, Rect, Shape, Stroke, TextureHandle, Vec2,
    epaint::Vertex,
};
use guide::{
    CYCLE_TIPS, GnomeAdvice, GnomeContext, GnomeMood, TOUR_STEPS, answer_question,
    compute_contextual_advice, find_hover_tip, mood_color,
};
use spotlight::SpotlightOverlay;
use std::collections::HashMap;
use std::f32::consts::PI;
use std::time::Duration;

const GNOME_PNG_BYTES: &[u8] = include_bytes!("../../../../assets/gnome_assistant.png");
const GNOME_3D_IDLE_BYTES: &[u8] = include_bytes!("../../../../assets/gnome_3d_idle.png");
const GNOME_3D_WORK_BYTES: &[u8] = include_bytes!("../../../../assets/gnome_3d_working.png");
const SHEET_COLS: usize = 6;
const SHEET_ROWS: usize = 4;
const SHEET_FRAMES: usize = SHEET_COLS * SHEET_ROWS;
const FULL_SIZE: Vec2 = Vec2::new(116.0, 126.0);
const FULL_3D_SIZE: Vec2 = Vec2::new(158.0, 162.0);
const MINI_SIZE: Vec2 = Vec2::new(48.0, 48.0);
const BUBBLE_WIDTH: f32 = 580.0;

/// Interactive Steampunk Gnome Engineer (`gnome_assistant.py` + `gnome_bubble.py` + `gnome_spotlight.py` 1:1).
pub struct GnomeAssistant {
    pub hidden: bool,
    pub minimized: bool,
    pub hover_tips_enabled: bool,
    pub use_3d_animated: bool,
    pub bubble_visible: bool,
    pub was_hidden_bubble: bool,
    pub spotlight: SpotlightOverlay,

    mood: GnomeMood,
    title: String,
    text: String,
    tour_index: isize,
    cycle_index: isize,
    question_input: String,
    last_question: String,
    body_rev: u64,
    last_error: String,
    last_state_sig: String,

    active_hover_key: Option<&'static str>,
    restore_countdown: f32,
    bubble_height_est: f32,
    last_bubble_rect: Option<Rect>,

    phase: f32,
    click_bounce: f32,
    hover_anim: f32,
    excited_timer: f32,
    cursor_lean: f32,
    is_dragging: bool,
    texture: Option<TextureHandle>,
    sheet_idle_tex: Option<TextureHandle>,
    sheet_work_tex: Option<TextureHandle>,
    tex_size: Vec2,
    anim_time: f32,
    drag_offset: Vec2,
    ai: GnomeAiBridge,
}

impl Default for GnomeAssistant {
    fn default() -> Self {
        let initial = compute_contextual_advice(&GnomeContext {
            src_path: "",
            dest_path: "",
            dest_valid: true,
            has_scan: false,
            scan_count: 0,
            operation_active: false,
            paused: false,
            current_mode: None,
            sort_completed: false,
            last_error: "",
        });
        let mut spotlight = SpotlightOverlay::default();
        spotlight.set_targets(initial.targets, mood_color(initial.mood));

        Self {
            hidden: false,
            minimized: false,
            hover_tips_enabled: true,
            use_3d_animated: true,
            bubble_visible: true,
            was_hidden_bubble: false,
            spotlight,
            mood: initial.mood,
            title: initial.title,
            text: initial.text,
            tour_index: -1,
            cycle_index: -1,
            question_input: String::new(),
            last_question: String::new(),
            body_rev: 0,
            last_error: String::new(),
            last_state_sig: String::new(),
            active_hover_key: None,
            restore_countdown: 0.0,
            bubble_height_est: 170.0,
            last_bubble_rect: None,
            phase: 0.0,
            click_bounce: 0.0,
            hover_anim: 0.0,
            excited_timer: 0.0,
            cursor_lean: 0.0,
            is_dragging: false,
            texture: None,
            sheet_idle_tex: None,
            sheet_work_tex: None,
            tex_size: FULL_SIZE,
            anim_time: 0.0,
            drag_offset: Vec2::ZERO,
            ai: GnomeAiBridge::default(),
        }
    }
}

impl GnomeAssistant {
    fn ensure_texture(&mut self, ctx: &egui::Context) -> Option<&TextureHandle> {
        if self.texture.is_none()
            && let Ok(img) = image::load_from_memory(GNOME_PNG_BYTES)
        {
            let rgba = img.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            self.tex_size = Vec2::new(size[0] as f32, size[1] as f32);
            let color_img = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
            self.texture = Some(ctx.load_texture(
                "gnome_assistant_1to1",
                color_img,
                egui::TextureOptions::LINEAR,
            ));
        }
        self.texture.as_ref()
    }

    fn ensure_3d_sheets(&mut self, ctx: &egui::Context) {
        if self.sheet_idle_tex.is_none()
            && let Ok(img) = image::load_from_memory(GNOME_3D_IDLE_BYTES)
        {
            let rgba = img.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            let color_img = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
            self.sheet_idle_tex = Some(ctx.load_texture(
                "gnome_3d_idle_sheet",
                color_img,
                egui::TextureOptions::LINEAR,
            ));
        }
        if self.sheet_work_tex.is_none()
            && let Ok(img) = image::load_from_memory(GNOME_3D_WORK_BYTES)
        {
            let rgba = img.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            let color_img = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
            self.sheet_work_tex = Some(ctx.load_texture(
                "gnome_3d_work_sheet",
                color_img,
                egui::TextureOptions::LINEAR,
            ));
        }
    }

    /// Returns the loaded gnome portrait texture ID for toolbar/header icon buttons.
    pub fn icon_texture_id(&mut self, ctx: &egui::Context) -> Option<egui::TextureId> {
        self.ensure_texture(ctx).map(TextureHandle::id)
    }

    /// Shows the gnome if hidden, expands it from medallion mode, and resets it to its default position.
    pub fn restore_default(&mut self) {
        self.hidden = false;
        self.minimized = false;
        self.drag_offset = Vec2::ZERO;
        self.bubble_visible = true;
        self.was_hidden_bubble = false;
    }

    #[must_use]
    pub fn has_pending_timers(&self, animations_enabled: bool) -> bool {
        !self.hidden
            && (self.restore_countdown > 0.0
                || self.click_bounce > 0.01
                || self.excited_timer > 0.01
                || self.ai.is_busy()
                || animations_enabled)
    }

    pub fn notify_error(&mut self, msg: &str, gnome_ctx: &GnomeContext<'_>) {
        self.last_error = msg.to_owned();
        if self.tour_index < 0 {
            let mut next = gnome_ctx.clone();
            next.last_error = &self.last_error;
            let adv = compute_contextual_advice(&next);
            self.apply_advice(adv, false);
        }
    }

    pub fn sync_contextual(&mut self, gnome_ctx: &GnomeContext<'_>, force_show: bool) {
        if !gnome_ctx.last_error.is_empty() {
            self.last_error = gnome_ctx.last_error.to_owned();
        } else if gnome_ctx.operation_active || gnome_ctx.src_path.trim().is_empty() {
            self.last_error.clear();
        }

        if self.tour_index >= 0 && !force_show {
            return;
        }
        let mut resolved = gnome_ctx.clone();
        if resolved.last_error.is_empty() && !self.last_error.is_empty() {
            resolved.last_error = &self.last_error;
        }
        let adv = compute_contextual_advice(&resolved);
        self.apply_advice(adv, force_show);
    }

    fn apply_advice(&mut self, advice: GnomeAdvice, force_show: bool) {
        self.mood = advice.mood;
        let should_show = force_show || !self.was_hidden_bubble;
        if self.title != advice.title || self.text != advice.text {
            self.body_rev = self.body_rev.wrapping_add(1);
        }
        self.title = advice.title;
        self.text = advice.text;

        if should_show && !self.minimized {
            self.bubble_visible = true;
            self.was_hidden_bubble = false;
            self.spotlight.set_targets(advice.targets, mood_color(advice.mood));
        } else if !should_show {
            self.bubble_visible = false;
            self.spotlight.clear();
        } else {
            self.spotlight.clear();
        }
    }

    pub fn start_tour(&mut self) {
        self.restore_countdown = 0.0;
        self.active_hover_key = None;
        if self.minimized {
            self.minimized = false;
        }
        self.tour_index = 0;
        self.show_tour_step();
    }

    pub fn next_tour_step(&mut self, ctx_state: &GnomeContext<'_>) {
        if self.tour_index < 0 {
            self.start_tour();
            return;
        }
        if (self.tour_index as usize) + 1 >= TOUR_STEPS.len() {
            self.stop_tour(ctx_state);
            return;
        }
        self.tour_index += 1;
        self.show_tour_step();
    }

    pub fn prev_tour_step(&mut self) {
        if self.tour_index <= 0 {
            self.tour_index = 0;
        } else {
            self.tour_index -= 1;
        }
        self.show_tour_step();
    }

    fn stop_tour(&mut self, ctx_state: &GnomeContext<'_>) {
        self.tour_index = -1;
        self.sync_contextual(ctx_state, true);
    }

    fn show_tour_step(&mut self) {
        let idx = (self.tour_index.max(0) as usize).min(TOUR_STEPS.len() - 1);
        let step = &TOUR_STEPS[idx];
        self.apply_advice(
            GnomeAdvice {
                mood: GnomeMood::Guide,
                title: step.title.to_owned(),
                text: step.text.to_owned(),
                targets: step.targets,
            },
            true,
        );
    }

    fn on_gnome_clicked(&mut self, ctx_state: &GnomeContext<'_>) {
        self.click_bounce = 1.0;
        self.excited_timer = 1.6;
        self.restore_countdown = 0.0;
        if self.ai.thinking {
            return;
        }
        self.ai.pinned_reply = false;
        self.last_question.clear();
        if self.minimized {
            self.minimized = false;
        }
        if !self.bubble_visible {
            self.cycle_index = -1;
            self.sync_contextual(ctx_state, true);
            return;
        }
        if self.tour_index >= 0 {
            self.next_tour_step(ctx_state);
            return;
        }
        self.cycle_index = (self.cycle_index + 1) % ((CYCLE_TIPS.len() as isize) + 1);
        if (self.cycle_index as usize) < CYCLE_TIPS.len() {
            let (title, body) = CYCLE_TIPS[self.cycle_index as usize];
            self.apply_advice(
                GnomeAdvice {
                    mood: GnomeMood::Guide,
                    title: title.to_owned(),
                    text: body.to_owned(),
                    targets: &["btn_src", "btn_scan"],
                },
                true,
            );
        } else {
            self.sync_contextual(ctx_state, true);
        }
    }

    fn update_hover_tips(
        &mut self,
        ctx: &egui::Context,
        target_rects: &HashMap<&'static str, Rect>,
        ctx_state: &GnomeContext<'_>,
        dt: f32,
    ) {
        if !self.hover_tips_enabled
            || self.minimized
            || self.tour_index >= 0
            || self.was_hidden_bubble
            || self.ai.is_busy()
            || self.ai.pinned_reply
        {
            self.active_hover_key = None;
            self.restore_countdown = 0.0;
            return;
        }

        let pointer_pos = ctx.pointer_latest_pos();
        if self.bubble_visible
            && !self.minimized
            && let (Some(pos), Some(bubble_rect)) = (pointer_pos, self.last_bubble_rect)
            && bubble_rect.expand(12.0).contains(pos)
        {
            self.restore_countdown = 0.0;
            return;
        }
        let hovered_key = pointer_pos.and_then(|pos| {
            // Find smallest-area registered widget rect containing pointer so nested items win over containers
            target_rects
                .iter()
                .filter(|&(&k, rect)| rect.is_positive() && rect.contains(pos) && find_hover_tip(k).is_some())
                .min_by(|a, b| (a.1.area()).total_cmp(&b.1.area()))
                .map(|(&k, _)| k)
        });

        if let Some(key) = hovered_key {
            self.restore_countdown = 0.0;
            if self.active_hover_key != Some(key) {
                self.active_hover_key = Some(key);
                if let Some((title, body)) = find_hover_tip(key) {
                    // Match `find_hover_tip` slice key statically
                    let static_slice: &'static [&'static str] = guide::WIDGET_HOVER_TIPS
                        .iter()
                        .position(|&(k, _, _)| k == key)
                        .map(|idx| std::slice::from_ref(&guide::WIDGET_HOVER_TIPS[idx].0))
                        .unwrap_or(&[]);
                    self.apply_advice(
                        GnomeAdvice {
                            mood: GnomeMood::Guide,
                            title: title.to_owned(),
                            text: body.to_owned(),
                            targets: static_slice,
                        },
                        false,
                    );
                }
            }
        } else if self.active_hover_key.is_some() {
            if self.restore_countdown <= 0.0 {
                self.restore_countdown = 0.22; // 220ms restore delay (`gnome_assistant.py`)
            } else {
                self.restore_countdown -= dt;
                if self.restore_countdown <= 0.0 {
                    self.restore_countdown = 0.0;
                    self.active_hover_key = None;
                    self.sync_contextual(ctx_state, false);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        ctx_state: &GnomeContext<'_>,
        hw: &HardwareInfo,
        settings: &mut AppSettings,
        center_rect: Rect,
        bottom_rect: Rect,
        target_rects: &HashMap<&'static str, Rect>,
        animations_enabled: bool,
        dt: f32,
    ) -> bool {
        let dt = dt.clamp(0.002, 0.1);
        let mut settings_changed = false;

        // Poll background local-AI discovery / replies without blocking UI
        let (_disc_done, reply_opt) = self.ai.poll();
        if let Some(outcome) = reply_opt {
            self.click_bounce = 0.9;
            self.excited_timer = 2.0;
            if !outcome.user_prompt.trim().is_empty() {
                self.last_question = outcome.user_prompt.trim().to_owned();
            }
            match outcome.result {
                Ok(answer) => {
                    self.apply_advice(
                        GnomeAdvice {
                            mood: GnomeMood::Success,
                            title: outcome.title,
                            text: answer,
                            targets: &[],
                        },
                        true,
                    );
                }
                Err(err) => {
                    self.apply_advice(
                        GnomeAdvice {
                            mood: GnomeMood::Error,
                            title: "Локальная нейросеть не ответила".to_owned(),
                            text: format!(
                                "{err}\n\nПроверь, что сервер (например Ollama) запущен, или переключи гнома в режим «Советы»."
                            ),
                            targets: &[],
                        },
                        true,
                    );
                }
            }
        }

        if settings.gnome_ai_mode == GnomeAiMode::LocalAi
            && !self.ai.discovery_done
            && !self.ai.discovering
        {
            self.ai.trigger_discovery(settings.gnome_ai_endpoint.clone());
        }

        if self.ai.is_busy() {
            ctx.request_repaint_after(Duration::from_millis(33));
            if self.ai.thinking {
                self.mood = GnomeMood::Working;
            }
        } else if animations_enabled && self.use_3d_animated && !self.hidden && !self.minimized {
            ctx.request_repaint_after(Duration::from_millis(33));
        }

        // Auto-sync when window contextual signature changes
        let sig = format!(
            "{}|{}|{}|{}|{}|{}|{}|{:?}|{}|{}",
            ctx_state.src_path,
            ctx_state.dest_path,
            ctx_state.dest_valid,
            ctx_state.has_scan,
            ctx_state.scan_count,
            ctx_state.operation_active,
            ctx_state.paused,
            ctx_state.current_mode,
            ctx_state.sort_completed,
            ctx_state.last_error,
        );
        if sig != self.last_state_sig {
            self.last_state_sig = sig;
            if self.active_hover_key.is_none() && !self.ai.is_busy() && !self.ai.pinned_reply {
                self.sync_contextual(ctx_state, false);
            }
        }

        // Hover tips across all registered UI elements
        self.update_hover_tips(ctx, target_rects, ctx_state, dt);

        if self.hidden {
            self.last_bubble_rect = None;
            return settings_changed;
        }

        // Update smooth calm idle / working animation (zero competing 2D jitter or yellow circle dots)
        if animations_enabled {
            self.excited_timer = (self.excited_timer - dt).max(0.0);
            let working = self.ai.thinking
                || self.excited_timer > 0.0
                || matches!(self.mood, GnomeMood::Working | GnomeMood::Success);
            let speed = if working { 1.6 } else { 1.0 };
            self.phase = (self.phase + dt * speed).rem_euclid(PI * 20.0);
            // 24 smooth frames per loop: 9.0 FPS = 2.67s calm breathing, 12.0 FPS = 2.0s confident work
            let anim_fps = if working { 12.0 } else { 9.0 };
            self.anim_time = (self.anim_time + dt * anim_fps).rem_euclid(SHEET_FRAMES as f32);
            self.click_bounce = (self.click_bounce - dt * 2.6).max(0.0);
        } else {
            self.click_bounce = 0.0;
            self.hover_anim = 0.0;
            self.excited_timer = 0.0;
            self.cursor_lean = 0.0;
        }

        // 1. Spotlight layer (click-through beneath bubble & gnome)
        self.spotlight.show(ctx, target_rects, animations_enabled, dt);

        // Compute Gnome position (`center.bottomRight - gw - 6`, `bottom.top - gh + 4`)
        let screen = ctx.screen_rect();
        if screen.width() < 200.0 || screen.height() < 150.0 {
            return settings_changed;
        }
        let g_size = if self.minimized {
            MINI_SIZE
        } else if self.use_3d_animated {
            FULL_3D_SIZE
        } else {
            FULL_SIZE
        };
        let mut gx = if center_rect.is_positive() {
            center_rect.right() - g_size.x - 6.0
        } else {
            screen.right() - g_size.x - 24.0
        };
        let mut gy = if bottom_rect.is_positive() {
            bottom_rect.top() - g_size.y + 4.0
        } else {
            screen.bottom() - g_size.y - 104.0
        };
        let base_gx = gx;
        let base_gy = gy;
        gx = (base_gx + self.drag_offset.x).clamp(8.0, (screen.width() - g_size.x - 8.0).max(8.0));
        gy = (base_gy + self.drag_offset.y).clamp(8.0, (screen.height() - g_size.y - 8.0).max(8.0));
        let gnome_rect = Rect::from_min_size(Pos2::new(gx, gy), g_size);

        // Subtle, calm lean toward nearby mouse cursor (max ±2.2 deg, slow damped easing)
        if animations_enabled && !self.minimized {
            let target_lean = ctx
                .pointer_latest_pos()
                .map(|p| {
                    let dx = p.x - gnome_rect.center().x;
                    let dy = p.y - gnome_rect.center().y;
                    let dist = dx.hypot(dy);
                    if dist < 380.0 {
                        let proximity = 1.0 - (dist / 380.0);
                        (dx / 260.0).clamp(-1.0, 1.0) * 0.038 * (0.30 + 0.70 * proximity)
                    } else {
                        0.0
                    }
                })
                .unwrap_or(0.0);
            let alpha = (dt * 4.5).min(1.0);
            self.cursor_lean += (target_lean - self.cursor_lean) * alpha;
        }
        self.draw_gnome_avatar(ctx, gnome_rect, ctx_state, settings, &mut settings_changed, animations_enabled, dt);

        // 3. Parchment speech bubble positioned strictly above the Gnome avatar hitbox
        if self.bubble_visible && !self.minimized {
            let bw = BUBBLE_WIDTH;
            let bh = self.bubble_height_est;
            let bx = (gnome_rect.left() - bw + g_size.x * 0.45)
                .clamp(10.0, (screen.width() - bw - 10.0).max(10.0));
            let by = (gnome_rect.top() - bh - 4.0)
                .clamp(10.0, (screen.height() - bh - 12.0).max(10.0));
            self.draw_speech_bubble(ctx, Pos2::new(bx, by), ctx_state, hw, settings, &mut settings_changed);
        } else {
            self.last_bubble_rect = None;
        }
        settings_changed
    }

    fn snapshot_context(ctx_state: &GnomeContext<'_>) -> GnomeLiveSnapshot {
        GnomeLiveSnapshot {
            src_path: ctx_state.src_path.to_owned(),
            dest_path: ctx_state.dest_path.to_owned(),
            dest_valid: ctx_state.dest_valid,
            has_scan: ctx_state.has_scan,
            scan_count: ctx_state.scan_count,
            operation_active: ctx_state.operation_active,
            paused: ctx_state.paused,
            current_mode: ctx_state.current_mode.map(str::to_owned),
            sort_completed: ctx_state.sort_completed,
            last_error: ctx_state.last_error.to_owned(),
        }
    }

    fn draw_speech_bubble(
        &mut self,
        ctx: &egui::Context,
        pos: Pos2,
        ctx_state: &GnomeContext<'_>,
        hw: &HardwareInfo,
        settings: &mut AppSettings,
        settings_changed: &mut bool,
    ) {
        let accent = mood_color(self.mood);
        let tail_h = 9.0_f32;
        let mut close_clicked = false;
        let mut ask_submitted = false;
        let mut next_tip_clicked = false;
        let mut analyze_pc_clicked = false;
        let mut reset_chat_clicked = false;
        let mut mode_switch_to: Option<GnomeAiMode> = None;
        let mut refresh_models_clicked = false;

        let border_col = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 210);
        let resp = egui::Area::new(egui::Id::new("gnome_speech_bubble_area"))
            .order(Order::Middle)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                ui.set_width(BUBBLE_WIDTH);
                let frame_resp = egui::Frame::new()
                    .fill(Color32::from_rgb(0x1b, 0x0e, 0x04))
                    .stroke(Stroke::new(1.6_f32, border_col))
                    .corner_radius(CornerRadius::same(8))
                    .shadow(egui::Shadow {
                        offset: [2, 3],
                        blur: 10,
                        spread: 1,
                        color: Color32::from_rgba_unmultiplied(0, 0, 0, 145),
                    })
                    .inner_margin(egui::Margin {
                        left: 14,
                        right: 14,
                        top: 10,
                        bottom: 12,
                    })
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;

                        // Top header row: Title + circular `×` close button
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&self.title)
                                        .size(15.5)
                                        .strong()
                                        .color(accent),
                                )
                                .wrap(),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                                let (btn_r, btn_resp) =
                                    ui.allocate_exact_size(Vec2::splat(22.0), egui::Sense::click());
                                let p = ui.painter();
                                let hov = btn_resp.hovered();
                                p.circle_filled(
                                    btn_r.center(),
                                    11.0,
                                    if hov {
                                        Color32::from_rgb(0x5a, 0x2e, 0x0e)
                                    } else {
                                        Color32::from_rgb(0x2c, 0x17, 0x08)
                                    },
                                );
                                p.circle_stroke(
                                    btn_r.center(),
                                    11.0,
                                    Stroke::new(
                                        1.2_f32,
                                        if hov {
                                            C::BR_SHINE
                                        } else {
                                            Color32::from_rgb(0x8a, 0x60, 0x18)
                                        },
                                    ),
                                );
                                let cross_col = if hov {
                                    Color32::from_rgb(0xff, 0xf2, 0xa8)
                                } else {
                                    Color32::from_rgb(0xd8, 0xb4, 0x60)
                                };
                                let c = btn_r.center();
                                let d = 4.2_f32;
                                p.line_segment(
                                    [Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)],
                                    Stroke::new(1.7_f32, cross_col),
                                );
                                p.line_segment(
                                    [Pos2::new(c.x - d, c.y + d), Pos2::new(c.x + d, c.y - d)],
                                    Stroke::new(1.7_f32, cross_col),
                                );
                                if btn_resp.clicked() {
                                    close_clicked = true;
                                }
                                let _ = btn_resp.on_hover_text("Скрыть подсказку");
                            });
                        });

                        // Mode bar: Offline tips vs Local AI model selector
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 5.0;
                            let is_ai = settings.gnome_ai_mode == GnomeAiMode::LocalAi;
                            if draw_mode_pill_btn(ui, "Советы", !is_ai, 66.0)
                                .on_hover_text("Встроенные быстрые подсказки и оффлайн-анализ ПК (без нейросети)")
                                .clicked()
                                && is_ai
                            {
                                mode_switch_to = Some(GnomeAiMode::Offline);
                            }
                            if draw_mode_pill_btn(ui, "ИИ", is_ai, 44.0)
                                .on_hover_text("Подключить гнома к локальной нейросети на ПК (Ollama / LM Studio / llama-server)")
                                .clicked()
                                && !is_ai
                            {
                                mode_switch_to = Some(GnomeAiMode::LocalAi);
                            }

                            if is_ai {
                                let active_key = self
                                    .ai
                                    .active_model(&settings.gnome_ai_model, &settings.gnome_ai_endpoint)
                                    .map(|m| (m.endpoint.clone(), m.model_id.clone()));
                                let selected_label = self
                                    .ai
                                    .active_model(&settings.gnome_ai_model, &settings.gnome_ai_endpoint)
                                    .map(|m| m.display_label())
                                    .unwrap_or_else(|| {
                                        if self.ai.discovering {
                                            "Поиск моделей...".to_owned()
                                        } else {
                                            "Модели не найдены".to_owned()
                                        }
                                    });

                                egui::ComboBox::from_id_salt("gnome_ai_model_combo")
                                    .width(265.0)
                                    .selected_text(selected_label)
                                    .show_ui(ui, |ui| {
                                        if self.ai.discovered.is_empty() {
                                            ui.label("Запусти Ollama или LM Studio и нажми ↻");
                                        }
                                        for m in &self.ai.discovered {
                                            let is_sel = active_key
                                                .as_ref()
                                                .is_some_and(|(ep, id)| ep == &m.endpoint && id == &m.model_id);
                                            if ui.selectable_label(is_sel, m.display_label()).clicked() {
                                                settings.gnome_ai_model = m.model_id.clone();
                                                settings.gnome_ai_endpoint = m.endpoint.clone();
                                                *settings_changed = true;
                                            }
                                        }
                                    });

                                if draw_mini_brass_btn(ui, "↻", Some(24.0), Some(20.0))
                                    .on_hover_text("Пересканировать локальные нейросети (Ollama, LM Studio, llama-server)")
                                    .clicked()
                                {
                                    refresh_models_clicked = true;
                                }

                                let (dot_col, status_txt) = if self.ai.thinking {
                                    (C::CU_BRIGHT, "Думает...")
                                } else if self.ai.discovering {
                                    (C::LED_AMBER, "Поиск...")
                                } else if !self.ai.discovered.is_empty() {
                                    (C::LED_GREEN, "Готов")
                                } else {
                                    (C::LED_HOT, "Оффлайн")
                                };
                                ui.colored_label(dot_col, egui::RichText::new(format!("● {status_txt}")).size(11.0));
                            } else {
                                ui.label(
                                    egui::RichText::new("встроенный режим · без нейросети")
                                        .size(10.5)
                                        .color(Color32::from_rgb(0xb8, 0x9b, 0x62)),
                                );
                            }
                        });

                        // Body text: clean Question -> Answer view with auto-reset scroll per new reply
                        egui::ScrollArea::vertical()
                            .id_salt(("gnome_bubble_body_scroll", self.body_rev))
                            .max_height(300.0)
                            .show(ui, |ui| {
                                if !self.last_question.is_empty() {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(format!("Вы: {}", self.last_question))
                                                .size(12.5)
                                                .strong()
                                                .color(Color32::from_rgb(0xff, 0xd9, 0x70)),
                                        )
                                        .wrap(),
                                    );
                                    ui.separator();
                                }
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&self.text)
                                            .size(13.5)
                                            .color(Color32::from_rgb(0xf4, 0xe8, 0xca)),
                                    )
                                    .wrap(),
                                );
                            });

                        // Ask Gnome row (`Спроси гнома` + `→`)
                        // Read Enter BEFORE TextEdit::singleline because egui 0.31 consumes Key::Enter internally.
                        let enter_pressed = ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift);
                        let mut edit_refocus = false;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let edit_resp = dark_text_edit(
                                ui,
                                &mut self.question_input,
                                "Спроси гнома (Enter — отправить)...",
                                Color32::from_rgb(0xef, 0xe0, 0xbc),
                                (ui.available_width() - 38.0).max(120.0),
                            );
                            if enter_pressed && (edit_resp.has_focus() || edit_resp.lost_focus()) {
                                ask_submitted = true;
                                edit_refocus = true;
                            }
                            if draw_mini_brass_btn(ui, "→", Some(32.0), Some(22.0))
                                .on_hover_text("Задать вопрос гномику (Enter)")
                                .clicked()
                            {
                                ask_submitted = true;
                                edit_refocus = true;
                            }
                            if edit_refocus {
                                edit_resp.request_focus();
                            }
                        });

                        // Control row
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let avail = ui.available_width();
                            if settings.gnome_ai_mode == GnomeAiMode::LocalAi {
                                let main_w = (avail - 126.0).max(140.0);
                                if draw_mini_brass_btn(ui, "ИИ-Анализ ПК и советы", Some(main_w), Some(24.0))
                                    .on_hover_text("Передать реальный Паспорт ПК и текущие настройки выбранной нейросети")
                                    .clicked()
                                {
                                    analyze_pc_clicked = true;
                                }
                                if draw_mini_brass_btn(ui, "Сбросить чат", Some(120.0), Some(24.0))
                                    .on_hover_text("Очистить историю разговора с нейросетью и вернуться к подсказкам")
                                    .clicked()
                                {
                                    reset_chat_clicked = true;
                                }
                            } else {
                                let main_w = (avail - 136.0).max(140.0);
                                if draw_mini_brass_btn(ui, "Совет · Следующая подсказка", Some(main_w), Some(24.0))
                                    .on_hover_text("Листать полезные советы и приёмы работы с машиной")
                                    .clicked()
                                {
                                    next_tip_clicked = true;
                                }
                                if draw_mini_brass_btn(ui, "Анализ ПК", Some(130.0), Some(24.0))
                                    .on_hover_text("Мгновенный оффлайн-разбор железа и дисков без нейросети")
                                    .clicked()
                                {
                                    analyze_pc_clicked = true;
                                }
                            }
                        });
                    });

                let box_rect = frame_resp.response.rect;
                let deco_painter = ui.painter().with_clip_rect(ctx.screen_rect());

                // Speech tail pointing toward Gnome
                let tx = (box_rect.right() - 28.0).max(box_rect.left() + 30.0);
                let tail_pts = vec![
                    Pos2::new(tx - 8.0, box_rect.bottom() - 1.0),
                    Pos2::new(tx + 8.0, box_rect.bottom() + tail_h),
                    Pos2::new(tx + 12.0, box_rect.bottom() - 1.0),
                ];
                deco_painter.add(Shape::convex_polygon(
                    tail_pts,
                    Color32::from_rgb(0x1b, 0x0e, 0x04),
                    Stroke::NONE,
                ));
                deco_painter.line_segment(
                    [
                        Pos2::new(tx - 8.0, box_rect.bottom()),
                        Pos2::new(tx + 8.0, box_rect.bottom() + tail_h),
                    ],
                    Stroke::new(1.6_f32, border_col),
                );
                deco_painter.line_segment(
                    [
                        Pos2::new(tx + 8.0, box_rect.bottom() + tail_h),
                        Pos2::new(tx + 12.0, box_rect.bottom()),
                    ],
                    Stroke::new(1.6_f32, border_col),
                );

                // Inner frame + 4 Victorian corners + 3 slotted screws
                let inner = box_rect.shrink(3.5);
                deco_painter.rect_stroke(
                    inner,
                    CornerRadius::same(5),
                    Stroke::new(0.9_f32, Color32::from_rgba_unmultiplied(138, 94, 24, 130)),
                    egui::StrokeKind::Middle,
                );
                draw_victorian_corners(&deco_painter, inner, accent);
                draw_slotted_screw(
                    &deco_painter,
                    Pos2::new(box_rect.left() + 7.5, box_rect.top() + 7.5),
                    2.2,
                );
                draw_slotted_screw(
                    &deco_painter,
                    Pos2::new(box_rect.left() + 7.5, box_rect.bottom() - 7.5),
                    2.2,
                );
                draw_slotted_screw(
                    &deco_painter,
                    Pos2::new(box_rect.right() - 7.5, box_rect.bottom() - 7.5),
                    2.2,
                );
            });

        let full_rect = resp.response.rect;
        self.bubble_height_est = full_rect.height() + tail_h;
        self.last_bubble_rect = Some(full_rect);

        // Handle bubble actions after UI pass
        if let Some(new_mode) = mode_switch_to {
            settings.gnome_ai_mode = new_mode;
            *settings_changed = true;
            if new_mode == GnomeAiMode::LocalAi {
                self.ai.trigger_discovery(settings.gnome_ai_endpoint.clone());
                self.ai.pinned_reply = true;
                self.apply_advice(
                    GnomeAdvice {
                        mood: GnomeMood::Guide,
                        title: "Режим локальной нейросети".to_owned(),
                        text: "Ищу запущенные нейросети на ПК (Ollama, LM Studio, llama-server).\nВыбери модель в списке выше и задай любой вопрос или нажми «ИИ-Анализ ПК и советы» — я передам ей реальный Паспорт ПК и твои настройки.".to_owned(),
                        targets: &[],
                    },
                    true,
                );
            } else {
                self.ai.clear_chat();
                self.last_question.clear();
                self.sync_contextual(ctx_state, true);
            }
        } else if refresh_models_clicked {
            self.ai.trigger_discovery(settings.gnome_ai_endpoint.clone());
        } else if close_clicked {
            self.bubble_visible = false;
            self.was_hidden_bubble = true;
            self.last_bubble_rect = None;
            self.ai.pinned_reply = false;
            self.spotlight.clear();
        } else if reset_chat_clicked {
            self.ai.clear_chat();
            self.last_question.clear();
            self.sync_contextual(ctx_state, true);
        } else if analyze_pc_clicked && !self.ai.thinking {
            self.tour_index = -1;
            let snap = Self::snapshot_context(ctx_state);
            if settings.gnome_ai_mode == GnomeAiMode::LocalAi {
                if let Some(target) = self
                    .ai
                    .active_model(&settings.gnome_ai_model, &settings.gnome_ai_endpoint)
                    .cloned()
                {
                    let prompt = "Изучи мой ПК (процессор, память, видеокарта, диски и свободное место) и текущие настройки программы. Дай 3–5 конкретных, коротких советов по настройке Steampunk File Sorter 2 под мой компьютер.";
                    let title = format!("{} · Анализ ПК", target.model_id);
                    self.last_question = "Анализ моего ПК и советы по настройке".to_owned();
                    self.apply_advice(
                        GnomeAdvice {
                            mood: GnomeMood::Working,
                            title: format!("{} изучает твой ПК...", target.model_id),
                            text: "Собираю Паспорт ПК, диски и текущие настройки и отправляю запрос локальной нейросети...".to_owned(),
                            targets: &[],
                        },
                        true,
                    );
                    self.ai.ask(target, hw.clone(), settings.clone(), snap, prompt.to_owned(), title);
                } else {
                    let (t, b) = build_offline_hardware_advice(hw, settings, &snap);
                    self.last_question.clear();
                    self.ai.pinned_reply = true;
                    self.apply_advice(
                        GnomeAdvice {
                            mood: GnomeMood::Guide,
                            title: format!("{t} (нейросеть не найдена)"),
                            text: format!("{b}\n\nЧтобы включить ИИ-ответы, запусти Ollama или LM Studio и нажми ↻."),
                            targets: &[],
                        },
                        true,
                    );
                }
            } else {
                let (t, b) = build_offline_hardware_advice(hw, settings, &snap);
                self.last_question.clear();
                self.ai.pinned_reply = true;
                self.apply_advice(
                    GnomeAdvice {
                        mood: GnomeMood::Guide,
                        title: t,
                        text: b,
                        targets: &[],
                    },
                    true,
                );
            }
        } else if ask_submitted && !self.ai.thinking {
            let q = self.question_input.trim().to_owned();
            if !q.is_empty() {
                self.question_input.clear();
                self.last_question = q.clone();
                self.tour_index = -1;
                if settings.gnome_ai_mode == GnomeAiMode::LocalAi {
                    if let Some(target) = self
                        .ai
                        .active_model(&settings.gnome_ai_model, &settings.gnome_ai_endpoint)
                        .cloned()
                    {
                        let snap = Self::snapshot_context(ctx_state);
                        let title = format!("{} · Ответ", target.model_id);
                        self.apply_advice(
                            GnomeAdvice {
                                mood: GnomeMood::Working,
                                title: format!("{} думает...", target.model_id),
                                text: "Готовлю ответ с учётом справочника программы, твоего ПК и текущих настроек...".to_owned(),
                                targets: &[],
                            },
                            true,
                        );
                        self.ai.ask(target, hw.clone(), settings.clone(), snap, q, title);
                    } else {
                        let adv = answer_question(&q, ctx_state);
                        self.ai.pinned_reply = true;
                        self.apply_advice(
                            GnomeAdvice {
                                mood: GnomeMood::Guide,
                                title: format!("{} (оффлайн-ответ)", adv.title),
                                text: format!(
                                    "{}\n\n(Локальная нейросеть не найдена — запусти Ollama или LM Studio и нажми ↻.)",
                                    adv.text
                                ),
                                targets: adv.targets,
                            },
                            true,
                        );
                    }
                } else {
                    self.ai.pinned_reply = true;
                    let adv = answer_question(&q, ctx_state);
                    self.apply_advice(adv, true);
                }
            }
        } else if next_tip_clicked {
            self.tour_index = -1;
            self.ai.pinned_reply = false;
            self.last_question.clear();
            self.on_gnome_clicked(ctx_state);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_gnome_avatar(
        &mut self,
        ctx: &egui::Context,
        gnome_rect: Rect,
        ctx_state: &GnomeContext<'_>,
        settings: &mut AppSettings,
        settings_changed: &mut bool,
        animations_enabled: bool,
        dt: f32,
    ) {
        let tex_info = self.ensure_texture(ctx).map(|t| t.id());
        if self.use_3d_animated && !self.minimized {
            self.ensure_3d_sheets(ctx);
        }
        let tex_size = self.tex_size;

        let mut clicked = false;
        let mut menu_tour = false;
        let mut menu_toggle_bubble = false;
        let mut menu_toggle_min = false;
        let mut menu_reset_pos = false;
        let mut menu_hide_gnome = false;
        let mut menu_rescan_ai = false;

        egui::Area::new(egui::Id::new("gnome_avatar_area"))
            .order(Order::Middle)
            .fixed_pos(gnome_rect.min)
            .show(ctx, |ui| {
                let (rect, resp) =
                    ui.allocate_exact_size(gnome_rect.size(), egui::Sense::click_and_drag());
                let hover = resp.hovered();
                if animations_enabled {
                    let target_h = if hover || resp.dragged() { 1.0 } else { 0.0 };
                    self.hover_anim += (target_h - self.hover_anim) * (dt * 6.5).min(1.0);
                }
                let p = ui.painter();

                if self.minimized {
                    self.paint_medallion(p, rect, tex_info, hover);
                } else {
                    self.paint_full_gnome(p, rect, tex_info, tex_size, hover, animations_enabled);
                }

                if resp.dragged() {
                    self.drag_offset += resp.drag_delta();
                    self.is_dragging = true;
                } else {
                    if self.is_dragging {
                        self.is_dragging = false;
                        self.click_bounce = 0.60;
                    }
                    if resp.clicked() {
                        clicked = true;
                    }
                }

                // Exact 5-item right-click context menu (`gnome_assistant.py`)
                resp.context_menu(|ui| {
                    ui.set_min_width(210.0);
                    if ui.button("Тур по программе").clicked() {
                        menu_tour = true;
                        ui.close_menu();
                    }
                    let mut ai_enabled = settings.gnome_ai_mode == GnomeAiMode::LocalAi;
                    if ui
                        .checkbox(&mut ai_enabled, "Режим ИИ (локальная нейросеть)")
                        .changed()
                    {
                        settings.gnome_ai_mode = if ai_enabled {
                            GnomeAiMode::LocalAi
                        } else {
                            GnomeAiMode::Offline
                        };
                        *settings_changed = true;
                        if ai_enabled {
                            menu_rescan_ai = true;
                        } else {
                            self.ai.clear_chat();
                        }
                        ui.close_menu();
                    }
                    if ui.button("Найти локальные нейросети").clicked() {
                        settings.gnome_ai_mode = GnomeAiMode::LocalAi;
                        *settings_changed = true;
                        menu_rescan_ai = true;
                        ui.close_menu();
                    }
                    if ui
                        .checkbox(&mut self.spotlight.enabled, "Подсвечивать кнопки")
                        .changed()
                    {
                        ui.close_menu();
                    }
                    if ui
                        .checkbox(&mut self.use_3d_animated, "3D-анимация Гнома")
                        .changed()
                    {
                        ui.close_menu();
                    }
                    if ui
                        .checkbox(&mut self.hover_tips_enabled, "Подсказки при наведении")
                        .changed()
                    {
                        ui.close_menu();
                    }
                    let bub_lbl = if self.bubble_visible {
                        "Скрыть подсказку"
                    } else {
                        "Показать подсказку"
                    };
                    if ui.button(bub_lbl).clicked() {
                        menu_toggle_bubble = true;
                        ui.close_menu();
                    }
                    let mini_lbl = if self.minimized {
                        "Развернуть гнома"
                    } else {
                        "Свернуть в медальон"
                    };
                    if ui.button(mini_lbl).clicked() {
                        menu_toggle_min = true;
                        ui.close_menu();
                    }
                    if self.drag_offset.length_sq() > 1.0
                        && ui.button("Вернуть гнома на место").clicked()
                    {
                        menu_reset_pos = true;
                        ui.close_menu();
                    }
                    if ui.button("Закрыть гнома (убрать с экрана)").clicked() {
                        menu_hide_gnome = true;
                        ui.close_menu();
                    }
                });

                let _ = resp.on_hover_text(
                    "Гном-техник: клик — подсказка/вопросы, перетаскивание — переместить, правый клик — меню",
                );
            });

        if menu_hide_gnome {
            self.hidden = true;
            self.bubble_visible = false;
            self.last_bubble_rect = None;
            self.spotlight.clear();
            return;
        }
        if menu_reset_pos {
            self.drag_offset = Vec2::ZERO;
        }

        if menu_rescan_ai {
            self.ai.trigger_discovery(settings.gnome_ai_endpoint.clone());
            self.bubble_visible = true;
            self.was_hidden_bubble = false;
            self.minimized = false;
        }
        if clicked {
            self.on_gnome_clicked(ctx_state);
        }
        if menu_tour {
            self.start_tour();
        }
        if menu_toggle_bubble {
            if self.bubble_visible {
                self.bubble_visible = false;
                self.was_hidden_bubble = true;
                self.last_bubble_rect = None;
                self.spotlight.clear();
            } else {
                if self.minimized {
                    self.minimized = false;
                }
                self.sync_contextual(ctx_state, true);
            }
        }
        if menu_toggle_min {
            self.minimized = !self.minimized;
            if self.minimized {
                self.bubble_visible = false;
                self.last_bubble_rect = None;
                self.spotlight.clear();
            } else {
                self.sync_contextual(ctx_state, true);
            }
        }
    }

    fn paint_medallion(
        &self,
        p: &egui::Painter,
        rect: Rect,
        tex_id: Option<egui::TextureId>,
        hover: bool,
    ) {
        let c = rect.center();
        let r = rect.width().min(rect.height()) * 0.44;
        let accent = mood_color(self.mood);

        // Radial brass disc background
        let hi = if hover { accent } else { C::BR_SHINE };
        paint_radial_circle(p, c, r, &[
            (0.0, hi),
            (0.55, C::BR_BASE),
            (1.0, C::BR_DARK),
        ]);
        p.circle_stroke(c, r, Stroke::new(2.0_f32, accent));

        // Clipped circular face crop (`[0.22..0.80, 0.0..0.55]`)
        if let Some(id) = tex_id {
            let face_r = (r - 4.0).max(4.0);
            let segs = 28;
            let mut mesh = Mesh::with_texture(id);
            let (u_min, u_max) = (0.22_f32, 0.80_f32);
            let (v_min, v_max) = (0.00_f32, 0.55_f32);
            mesh.vertices.push(Vertex {
                pos: c,
                uv: Pos2::new((u_min + u_max) * 0.5, (v_min + v_max) * 0.5),
                color: Color32::WHITE,
            });
            for i in 0..segs {
                let a = (i as f32 / segs as f32) * PI * 2.0;
                let (ca, sa) = (a.cos(), a.sin());
                mesh.vertices.push(Vertex {
                    pos: Pos2::new(c.x + face_r * ca, c.y + face_r * sa),
                    uv: Pos2::new(
                        u_min + (u_max - u_min) * (0.5 + 0.5 * ca),
                        v_min + (v_max - v_min) * (0.5 + 0.5 * sa),
                    ),
                    color: Color32::WHITE,
                });
            }
            for i in 0..segs {
                let next = (i + 1) % segs;
                mesh.indices.extend_from_slice(&[0, 1 + i as u32, 1 + next as u32]);
            }
            p.add(Shape::mesh(mesh));
        }
    }

    fn paint_full_gnome(
        &self,
        p: &egui::Painter,
        rect: Rect,
        tex_id: Option<egui::TextureId>,
        tex_size: Vec2,
        hover: bool,
        animations_enabled: bool,
    ) {
        let (w, h) = (rect.width(), rect.height());
        let accent = mood_color(self.mood);
        let halo_r = w.min(h) * 0.48;
        let pulse = if animations_enabled {
            0.85 + 0.15 * (self.phase * 1.8).sin()
        } else {
            1.0
        };
        let a0 = ((if hover { 78.0 } else { 48.0 }) * pulse).clamp(0.0, 255.0) as u8;
        paint_radial_circle(
            p,
            Pos2::new(rect.left() + w * 0.5, rect.top() + h * 0.54),
            halo_r,
            &[
                (0.0, Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), a0)),
                (1.0, Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 0)),
            ],
        );

        let working = self.ai.thinking
            || self.excited_timer > 0.0
            || matches!(self.mood, GnomeMood::Working | GnomeMood::Success);
        let bounce_arc = (self.click_bounce * PI).sin();
        // Keep boots calmly grounded in 3D mode (avoid competing 2D bob/wobble on top of 3D animation)
        let bob_y = if self.use_3d_animated {
            -bounce_arc * 6.0 - if self.is_dragging { 4.0 } else { 0.0 }
        } else if animations_enabled {
            (self.phase * 1.8).sin() * 1.8 - bounce_arc * 6.0
        } else {
            0.0
        };
        let tilt = if animations_enabled {
            self.cursor_lean + if self.is_dragging { (self.phase * 3.0).sin() * 0.04 } else { 0.0 }
        } else {
            0.0
        };
        let scale = 1.0 + 0.045 * self.hover_anim;
        let stretch_y = if animations_enabled { 1.0 + 0.045 * bounce_arc } else { 1.0 };
        let stretch_x = 1.0 / stretch_y.sqrt();
        let pivot = Pos2::new(rect.left() + w * 0.5, rect.bottom() - 8.0 + bob_y);

        // Soft grounded 3D contact shadow under boots (shrinks softly on click hop)
        let lift_factor = (1.0 - ((-bob_y).max(0.0) / 28.0)).clamp(0.65, 1.0);
        let shadow_y = rect.bottom() - 10.0;
        let shadow_rx = w * 0.28 * lift_factor;
        let shadow_ry = 6.0 * lift_factor;
        let shadow_a = (84.0 * lift_factor) as u8;
        let mut sh_mesh = Mesh::default();
        let sh_c = Pos2::new(rect.left() + w * 0.52, shadow_y);
        sh_mesh.vertices.push(Vertex {
            pos: sh_c,
            uv: Pos2::ZERO,
            color: Color32::from_rgba_unmultiplied(10, 6, 2, shadow_a),
        });
        let sh_segs = 18;
        for s in 0..sh_segs {
            let a = (s as f32 / sh_segs as f32) * PI * 2.0;
            sh_mesh.vertices.push(Vertex {
                pos: Pos2::new(sh_c.x + shadow_rx * a.cos(), sh_c.y + shadow_ry * a.sin()),
                uv: Pos2::ZERO,
                color: Color32::from_rgba_unmultiplied(10, 6, 2, 0),
            });
        }
        for s in 0..sh_segs {
            let next = (s + 1) % sh_segs;
            sh_mesh.indices.extend_from_slice(&[0, 1 + s as u32, 1 + next as u32]);
        }
        p.add(Shape::mesh(sh_mesh));

        let active_sheet_id = if self.use_3d_animated {
            if working {
                self.sheet_work_tex.as_ref().or(self.sheet_idle_tex.as_ref())
            } else {
                self.sheet_idle_tex.as_ref()
            }
            .map(TextureHandle::id)
        } else {
            None
        };

        if let Some(sheet_id) = active_sheet_id {
            let frame = (self.anim_time as usize) % SHEET_FRAMES;
            let col = frame % SHEET_COLS;
            let row = frame / SHEET_COLS;
            let u0 = col as f32 / SHEET_COLS as f32;
            let u1 = (col + 1) as f32 / SHEET_COLS as f32;
            let v0 = row as f32 / SHEET_ROWS as f32;
            let v1 = (row + 1) as f32 / SHEET_ROWS as f32;

            let side_w = (w - 4.0).min(h - 4.0) * scale * stretch_x;
            let side_h = (w - 4.0).min(h - 4.0) * scale * stretch_y;
            let (ct, st) = (tilt.cos(), tilt.sin());
            let map_pt = |lx: f32, ly: f32| -> Pos2 {
                Pos2::new(pivot.x + lx * ct - ly * st, pivot.y + lx * st + ly * ct)
            };
            let mut mesh = Mesh::with_texture(sheet_id);
            mesh.vertices = vec![
                Vertex { pos: map_pt(-side_w * 0.5, -side_h), uv: Pos2::new(u0, v0), color: Color32::WHITE },
                Vertex { pos: map_pt(side_w * 0.5, -side_h), uv: Pos2::new(u1, v0), color: Color32::WHITE },
                Vertex { pos: map_pt(side_w * 0.5, 0.0), uv: Pos2::new(u1, v1), color: Color32::WHITE },
                Vertex { pos: map_pt(-side_w * 0.5, 0.0), uv: Pos2::new(u0, v1), color: Color32::WHITE },
            ];
            mesh.indices = vec![0, 1, 2, 0, 2, 3];
            p.add(Shape::mesh(mesh));
        } else if let Some(id) = tex_id {
            let pw = tex_size.x.max(1.0);
            let ph = tex_size.y.max(1.0);
            let fit_scale = ((w - 10.0) / pw).min((h - 10.0) / ph);
            let dw = pw * fit_scale * scale;
            let dh = ph * fit_scale * scale;
            let (ct, st) = (tilt.cos(), tilt.sin());
            let map_pt = |lx: f32, ly: f32| -> Pos2 {
                Pos2::new(pivot.x + lx * ct - ly * st, pivot.y + lx * st + ly * ct)
            };
            let mut mesh = Mesh::with_texture(id);
            mesh.vertices = vec![
                Vertex { pos: map_pt(-dw * 0.5, -dh), uv: Pos2::new(0.0, 0.0), color: Color32::WHITE },
                Vertex { pos: map_pt(dw * 0.5, -dh), uv: Pos2::new(1.0, 0.0), color: Color32::WHITE },
                Vertex { pos: map_pt(dw * 0.5, 0.0), uv: Pos2::new(1.0, 1.0), color: Color32::WHITE },
                Vertex { pos: map_pt(-dw * 0.5, 0.0), uv: Pos2::new(0.0, 1.0), color: Color32::WHITE },
            ];
            mesh.indices = vec![0, 1, 2, 0, 2, 3];
            p.add(Shape::mesh(mesh));
        } else {
            p.circle_filled(Pos2::new(pivot.x, pivot.y - 45.0), 32.0, C::BR_BASE);
            p.circle_stroke(Pos2::new(pivot.x, pivot.y - 45.0), 32.0, Stroke::new(2.0_f32, C::BR_SHINE));
        }
    }
}

fn draw_mode_pill_btn(ui: &mut egui::Ui, text: &str, active: bool, width: f32) -> egui::Response {
    let h = 20.0_f32;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, h), egui::Sense::click());
    let p = ui.painter();
    let hov = resp.hovered();
    let fill = if active {
        Color32::from_rgb(0x6b, 0x3b, 0x10)
    } else if hov {
        Color32::from_rgb(0x46, 0x26, 0x0c)
    } else {
        Color32::from_rgb(0x23, 0x12, 0x06)
    };
    let stroke_col = if active {
        Color32::from_rgb(0xff, 0xd9, 0x66)
    } else if hov {
        Color32::from_rgb(0xc8, 0x9b, 0x3c)
    } else {
        Color32::from_rgb(0x6e, 0x4d, 0x16)
    };
    p.rect_filled(rect, CornerRadius::same(10), fill);
    p.rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.1_f32, stroke_col), egui::StrokeKind::Inside);
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        FontId::proportional(10.0),
        if active {
            Color32::from_rgb(0xff, 0xf2, 0xbf)
        } else {
            Color32::from_rgb(0xcf, 0xb2, 0x76)
        },
    );
    resp
}

fn draw_mini_brass_btn(
    ui: &mut egui::Ui,
    text: &str,
    width: Option<f32>,
    height: Option<f32>,
) -> egui::Response {
    let h = height.unwrap_or(20.0);
    let w = width.unwrap_or(72.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), egui::Sense::click());
    let p = ui.painter();
    let hov = resp.hovered();
    p.rect_filled(
        rect,
        CornerRadius::same(4),
        if hov {
            Color32::from_rgb(0x5a, 0x32, 0x10)
        } else {
            Color32::from_rgb(0x2c, 0x17, 0x08)
        },
    );
    p.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(
            1.0_f32,
            if hov {
                Color32::from_rgb(0xf8, 0xe0, 0x40)
            } else {
                Color32::from_rgb(0x8a, 0x60, 0x18)
            },
        ),
        egui::StrokeKind::Inside,
    );
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        FontId::proportional(9.5),
        if hov {
            Color32::from_rgb(0xff, 0xf6, 0xc0)
        } else {
            Color32::from_rgb(0xf0, 0xd4, 0x70)
        },
    );
    resp
}

fn paint_radial_circle(p: &egui::Painter, center: Pos2, radius: f32, stops: &[(f32, Color32)]) {
    if radius <= 0.1 || stops.len() < 2 {
        return;
    }
    let segs = 20;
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
