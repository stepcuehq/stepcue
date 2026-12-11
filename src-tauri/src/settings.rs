//! User settings, stored as JSON in the app's config folder.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// Background opacity of the prompter, 0.2 to 1.0. Text always stays fully opaque.
    pub opacity: f64,
    /// Base font size in CSS pixels.
    pub font_size: u32,
    /// Last window position and size in physical pixels; `None` means "snap to top-centre".
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Action name to accelerator, e.g. `"next": "Ctrl+Alt+Shift+ArrowRight"`.
    pub hotkeys: BTreeMap<String, String>,
    pub obs: ObsSettings,
    pub last_script: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ObsSettings {
    /// Use OBS for scene switching and chapters while stepping. The self-test works either way.
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    /// obs-websocket password. Stored in plain text in settings.json on this machine.
    pub password: String,
    pub switch_scenes: bool,
    pub chapters: bool,
}

/// Every action that can have a global hotkey, with its default.
pub const ACTIONS: &[(&str, &str)] = &[
    ("next", "Ctrl+Alt+Shift+ArrowRight"),
    ("prev", "Ctrl+Alt+Shift+ArrowLeft"),
    ("scroll_down", "Ctrl+Alt+Shift+ArrowDown"),
    ("scroll_up", "Ctrl+Alt+Shift+ArrowUp"),
    ("copy_run", "Ctrl+Alt+Shift+KeyC"),
    ("toggle_visible", "Ctrl+Alt+Shift+KeyH"),
    ("click_through", "Ctrl+Alt+Shift+KeyT"),
    ("reset_timers", "Ctrl+Alt+Shift+KeyR"),
    ("settings", "Ctrl+Alt+Shift+KeyS"),
    ("open_script", "Ctrl+Alt+Shift+KeyO"),
];

impl Default for Settings {
    fn default() -> Self {
        Settings {
            opacity: 0.92,
            font_size: 20,
            x: None,
            y: None,
            width: None,
            height: None,
            hotkeys: ACTIONS.iter().map(|(a, k)| (a.to_string(), k.to_string())).collect(),
            obs: ObsSettings::default(),
            last_script: None,
        }
    }
}

impl Default for ObsSettings {
    fn default() -> Self {
        ObsSettings {
            enabled: false,
            host: "127.0.0.1".into(),
            port: 4455,
            password: String::new(),
            switch_scenes: true,
            chapters: true,
        }
    }
}

impl Settings {
    /// Fills in hotkeys missing from an older settings file and clamps values.
    pub fn normalise(mut self) -> Self {
        for (action, key) in ACTIONS {
            self.hotkeys.entry(action.to_string()).or_insert_with(|| key.to_string());
        }
        self.opacity = self.opacity.clamp(0.2, 1.0);
        self.font_size = self.font_size.clamp(10, 64);
        self
    }
}

fn path(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_config_dir().ok().map(|d| d.join("settings.json"))
}

pub fn load(app: &AppHandle) -> Settings {
    let Some(p) = path(app) else { return Settings::default() };
    match std::fs::read_to_string(&p) {
        Ok(text) => serde_json::from_str::<Settings>(&text)
            .unwrap_or_else(|e| {
                eprintln!("stepcue: ignoring unreadable {}: {e}", p.display());
                Settings::default()
            })
            .normalise(),
        Err(_) => Settings::default(),
    }
}

pub fn save(app: &AppHandle, settings: &Settings) {
    let Some(p) = path(app) else { return };
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    match serde_json::to_string_pretty(settings) {
        Ok(text) => {
            // Write then rename, so a crash never leaves a half-written file.
            let tmp = p.with_extension("json.tmp");
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(&tmp, &p);
            }
        }
        Err(e) => eprintln!("stepcue: could not save settings: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_files_get_new_hotkeys_and_clamped_values() {
        let s: Settings = serde_json::from_str(r#"{"opacity": 5, "hotkeys": {"next": "F13"}}"#).unwrap();
        let s = s.normalise();
        assert_eq!(s.opacity, 1.0);
        assert_eq!(s.hotkeys["next"], "F13");
        assert_eq!(s.hotkeys["prev"], "Ctrl+Alt+Shift+ArrowLeft");
        assert_eq!(s.obs.port, 4455);
    }
}
