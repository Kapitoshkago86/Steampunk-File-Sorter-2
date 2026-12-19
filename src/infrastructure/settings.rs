use crate::domain::entities::AppSettings;
use crate::domain::error::SorterError;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Persisted window geometry (`config/window_state.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowState {
    pub width: f32,
    pub height: f32,
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            width: 1360.0,
            height: 820.0,
        }
    }
}

/// Loads settings from `path`, returning `AppSettings::default()` if the file does not exist yet.
#[must_use]
pub fn load_settings(path: &Path) -> AppSettings {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return AppSettings::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

/// Atomically writes `settings` to `path` via a temporary file + rename.
pub fn save_settings_atomic(path: &Path, settings: &AppSettings) -> Result<(), SorterError> {
    write_json_atomic(path, settings)
}

/// Loads persisted window state or returns defaults.
#[must_use]
pub fn load_window_state(path: &Path) -> WindowState {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return WindowState::default();
    };
    let mut state: WindowState = serde_json::from_str(&raw).unwrap_or_default();
    state.width = state.width.clamp(1040.0, 3840.0);
    state.height = state.height.clamp(680.0, 2160.0);
    state
}

/// Persists window size atomically.
pub fn save_window_state(path: &Path, state: &WindowState) -> Result<(), SorterError> {
    write_json_atomic(path, state)
}

/// Lists saved preset profile names from `presets_dir`.
#[must_use]
pub fn list_presets(presets_dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(presets_dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension().and_then(|s| s.to_str()) == Some("json") {
                p.file_stem().and_then(|s| s.to_str()).map(str::to_owned)
            } else {
                None
            }
        })
        .collect();
    names.sort();
    names
}

/// Sanitizes a preset name to prevent path traversal.
fn preset_path(presets_dir: &Path, name: &str) -> Result<PathBuf, SorterError> {
    let clean: String = name
        .trim()
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | ' '))
        .collect();
    if clean.is_empty() {
        return Err(SorterError::InvalidPath("empty preset name".to_owned()));
    }
    Ok(presets_dir.join(format!("{clean}.json")))
}

/// Saves a named settings preset atomically.
pub fn save_preset(
    presets_dir: &Path,
    name: &str,
    settings: &AppSettings,
) -> Result<(), SorterError> {
    let path = preset_path(presets_dir, name)?;
    write_json_atomic(&path, settings)
}

/// Loads a named settings preset.
pub fn load_preset(presets_dir: &Path, name: &str) -> Result<AppSettings, SorterError> {
    let path = preset_path(presets_dir, name)?;
    let raw = std::fs::read_to_string(&path).map_err(|e| SorterError::io(&path, e))?;
    Ok(serde_json::from_str(&raw)?)
}

/// Deletes a named settings preset.
pub fn delete_preset(presets_dir: &Path, name: &str) -> Result<(), SorterError> {
    let path = preset_path(presets_dir, name)?;
    if path.exists() {
        std::fs::remove_file(&path).map_err(|e| SorterError::io(&path, e))?;
    }
    Ok(())
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), SorterError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| SorterError::io(parent, e))?;
    }
    let tmp = path.with_extension("json.tmp");
    let json = serde_json::to_string_pretty(value)?;
    std::fs::write(&tmp, json).map_err(|e| SorterError::io(&tmp, e))?;
    if path.exists() {
        std::fs::remove_file(path).map_err(|e| SorterError::io(path, e))?;
    }
    std::fs::rename(&tmp, path).map_err(|e| SorterError::io(path, e))?;
    Ok(())
}

/// Plays a steampunk mechanical notification sound via `rodio`.
pub fn play_sound_notification(is_error: bool) {
    play_sound_notification_with_volume(is_error, 0.7);
}

/// Plays a steampunk mechanical notification sound via `rodio` at the specified volume (`0.0..=1.0`).
pub fn play_sound_notification_with_volume(is_error: bool, volume: f32) {
    use crate::infrastructure::audio::{SoundEffect, play_effect};
    let effect = if is_error {
        SoundEffect::BrassAlarm
    } else {
        SoundEffect::TrainWhistle
    };
    play_effect(effect, true, volume);
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn preset_save_list_load_delete_roundtrip() {
        let dir = TempDir::new().expect("tempdir");
        let presets = dir.path().join("presets");
        let s = AppSettings {
            thread_count: 14,
            ..AppSettings::default()
        };

        save_preset(&presets, "fast_ssd", &s).expect("save");
        assert_eq!(list_presets(&presets), vec!["fast_ssd".to_owned()]);

        let loaded = load_preset(&presets, "fast_ssd").expect("load");
        assert_eq!(loaded.thread_count, 14);

        delete_preset(&presets, "fast_ssd").expect("delete");
        assert!(list_presets(&presets).is_empty());
    }
}
