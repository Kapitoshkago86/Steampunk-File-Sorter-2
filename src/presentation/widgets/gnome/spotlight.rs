use eframe::egui::{self, Color32, Rect};
use std::collections::HashMap;

/// No-op spotlight state (visual highlight overlay removed so dialogs and widgets are never obscured).
pub struct SpotlightOverlay {
    pub enabled: bool,
    pub targets: Vec<&'static str>,
    pub accent: Color32,
}

impl Default for SpotlightOverlay {
    fn default() -> Self {
        Self {
            enabled: false,
            targets: Vec::new(),
            accent: crate::presentation::theme::C::BR_SHINE,
        }
    }
}

impl SpotlightOverlay {
    pub fn set_targets(&mut self, targets: &[&'static str], accent: Color32) {
        self.targets = targets.to_vec();
        self.accent = accent;
    }

    pub fn clear(&mut self) {
        self.targets.clear();
    }

    #[must_use]
    pub fn has_visible_targets(&self, _target_rects: &HashMap<&'static str, Rect>) -> bool {
        false
    }

    pub fn show(
        &mut self,
        _ctx: &egui::Context,
        _target_rects: &HashMap<&'static str, Rect>,
        _animations_enabled: bool,
        _dt: f32,
    ) {
    }
}
