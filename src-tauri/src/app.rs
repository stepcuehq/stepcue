//! Prompter state and every action that changes it. Hotkeys, the tray, the UI and the file
//! watcher all call these functions, then the new view is sent to the window.

use crate::capture::{self, CaptureStatus};
use crate::obs::{self, Obs};
use crate::settings::{self, Settings};
use serde::Serialize;
use serde_json::json;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use stepcue_script::{Diagnostic, Script, Step};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewWindow};
use tauri_plugin_clipboard_manager::ClipboardExt;

#[derive(Default)]
pub struct State {
    pub path: Option<PathBuf>,
    pub modified: Option<SystemTime>,
    pub script: Option<Script>,
    pub error: Option<String>,
    pub index: usize,
    /// Which RUN command of the current step the next copy takes.
    pub run_cursor: usize,
    pub copied: Option<usize>,
    pub click_through: bool,
    pub settings_open: bool,
    pub marker: bool,
    pub started_at_ms: u64,
    pub step_started_at_ms: u64,
    pub capture: CaptureStatus,
    pub settings: Settings,
    pub settings_dirty: bool,
    pub obs_status: String,
    pub self_test: Option<crate::selftest::SelfTestResult>,
    pub self_test_running: bool,
    pub chapters: ChapterLog,
}

#[derive(Default)]
pub struct ChapterLog {
    /// Recording time of the last chapter written, to notice when a new recording starts.
    pub last_secs: Option<u64>,
}

pub struct AppState(pub Mutex<State>);
pub struct ObsConn(pub tokio::sync::Mutex<Option<Obs>>);

/// Everything the window needs to draw itself.
#[derive(Serialize)]
pub struct View<'a> {
    title: Option<&'a str>,
    path: Option<String>,
    error: Option<&'a str>,
    warnings: &'a [Diagnostic],
    index: usize,
    count: usize,
    step: Option<&'a Step>,
    next_title: Option<&'a str>,
    copied: Option<usize>,
    click_through: bool,
    settings_open: bool,
    marker: bool,
    started_at_ms: u64,
    step_started_at_ms: u64,
    capture: &'a CaptureStatus,
    settings: &'a Settings,
    obs_status: &'a str,
    self_test: Option<&'a crate::selftest::SelfTestResult>,
    self_test_running: bool,
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub fn main_window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window("main")
}

impl State {
    fn view(&self) -> View<'_> {
        let steps = self.script.as_ref().map(|s| s.steps.as_slice()).unwrap_or(&[]);
        View {
            title: self.script.as_ref().and_then(|s| s.title.as_deref()),
            path: self.path.as_ref().map(|p| p.display().to_string()),
            error: self.error.as_deref(),
            warnings: self.script.as_ref().map(|s| s.warnings.as_slice()).unwrap_or(&[]),
            index: self.index,
            count: steps.len(),
            step: steps.get(self.index),
            next_title: steps.get(self.index + 1).map(|s| s.title.as_str()),
            copied: self.copied,
            click_through: self.click_through,
            settings_open: self.settings_open,
            marker: self.marker,
            started_at_ms: self.started_at_ms,
            step_started_at_ms: self.step_started_at_ms,
            capture: &self.capture,
            settings: &self.settings,
            obs_status: &self.obs_status,
            self_test: self.self_test.as_ref(),
            self_test_running: self.self_test_running,
        }
    }

    fn step(&self) -> Option<&Step> {
        self.script.as_ref()?.steps.get(self.index)
    }
}

/// Runs `f` on the state, then pushes the new view to the window.
pub fn update<R>(app: &AppHandle, f: impl FnOnce(&mut State) -> R) -> R {
    let st = app.state::<AppState>();
    let mut s = st.0.lock().unwrap_or_else(|e| e.into_inner());
    let r = f(&mut s);
    let _ = app.emit("view", serde_json::to_value(s.view()).unwrap_or_default());
    r
}

pub fn view_json(app: &AppHandle) -> serde_json::Value {
    let st = app.state::<AppState>();
    let s = st.0.lock().unwrap_or_else(|e| e.into_inner());
    serde_json::to_value(s.view()).unwrap_or_default()
}

// ---------- scripts ----------

/// Loads (or reloads) a script. On reload the current step is kept by matching its title.
pub fn load_script(app: &AppHandle, path: &Path) {
    let text = std::fs::read_to_string(path);
    let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let changed_step = update(app, |s| {
        let reload = s.path.as_deref() == Some(path);
        s.modified = modified;
        let parsed = match text {
            Ok(t) => stepcue_script::parse(&t).map_err(|e| e.to_string()),
            Err(e) => Err(format!("Could not read {}: {e}", path.display())),
        };
        match parsed {
            Ok(script) => {
                let old_title = s.step().map(|st| st.title.clone());
                let old_index = s.index;
                s.index = if reload {
                    old_title
                        .and_then(|t| script.steps.iter().position(|st| st.title == t))
                        .unwrap_or(old_index)
                        .min(script.steps.len().saturating_sub(1))
                } else {
                    0
                };
                s.script = Some(script);
                s.error = None;
                if !reload {
                    s.path = Some(path.to_path_buf());
                    s.started_at_ms = now_ms();
                    s.step_started_at_ms = s.started_at_ms;
                    s.run_cursor = 0;
                    s.copied = None;
                    s.settings.last_script = Some(path.display().to_string());
                    s.settings_dirty = true;
                }
                !reload
            }
            Err(e) => {
                // Keep showing the last good version while the file is being edited.
                s.error = Some(e);
                if !reload {
                    s.path = Some(path.to_path_buf());
                    s.script = None;
                }
                false
            }
        }
    });
    if changed_step {
        on_step_entered(app);
    }
}

pub fn open_script_dialog(app: &AppHandle) {
    use tauri_plugin_dialog::DialogExt;
    let handle = app.clone();
    app.dialog()
        .file()
        .set_title("Open a StepCue script")
        .add_filter("StepCue script", &["md", "markdown", "txt"])
        .pick_file(move |file| {
            if let Some(path) = file.and_then(|f| f.into_path().ok()) {
                load_script(&handle, &path);
            }
        });
}

/// Polls the script file and reloads it when it changes on disk.
pub fn watch_script(app: AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(400));
        let (path, known) = {
            let st = app.state::<AppState>();
            let s = st.0.lock().unwrap_or_else(|e| e.into_inner());
            (s.path.clone(), s.modified)
        };
        let Some(path) = path else { continue };
        let Ok(modified) = std::fs::metadata(&path).and_then(|m| m.modified()) else { continue };
        if Some(modified) != known {
            load_script(&app, &path);
        }
    });
}

// ---------- stepping ----------

pub fn go(app: &AppHandle, delta: i64) {
    let moved = update(app, |s| {
        let count = s.script.as_ref().map(|sc| sc.steps.len()).unwrap_or(0);
        if count == 0 {
            return false;
        }
        let target = (s.index as i64 + delta).clamp(0, count as i64 - 1) as usize;
        if target == s.index {
            return false;
        }
        s.index = target;
        s.run_cursor = 0;
        s.copied = None;
        s.step_started_at_ms = now_ms();
        true
    });
    if moved {
        on_step_entered(app);
    }
}

pub fn goto(app: &AppHandle, index: usize) {
    let current = app.state::<AppState>().0.lock().map(|s| s.index).unwrap_or(0);
    go(app, index as i64 - current as i64);
}

pub fn reset_timers(app: &AppHandle) {
    update(app, |s| {
        s.started_at_ms = now_ms();
        s.step_started_at_ms = s.started_at_ms;
    });
}

/// Copies the step's next RUN command to the clipboard; pressing again moves to the next one.
pub fn copy_run(app: &AppHandle) {
    let text = update(app, |s| {
        let cmds = s.step().map(|st| st.run.clone()).unwrap_or_default();
        if cmds.is_empty() {
            return None;
        }
        let i = s.run_cursor % cmds.len();
        s.copied = Some(i);
        s.run_cursor = i + 1;
        Some(cmds[i].text.clone())
    });
    if let Some(t) = text {
        if let Err(e) = app.clipboard().write_text(t) {
            eprintln!("stepcue: clipboard: {e}");
        }
    }
}

// ---------- window ----------

pub fn toggle_visible(app: &AppHandle) {
    let Some(w) = main_window(app) else { return };
    if w.is_visible().unwrap_or(false) {
        let _ = w.hide();
    } else {
        show(app);
    }
}

/// Shows the window, re-applying capture exclusion first so it is never shown unprotected.
pub fn show(app: &AppHandle) {
    let Some(w) = main_window(app) else { return };
    let status = capture::protect(&w, true);
    update(app, |s| s.capture = status);
    let _ = w.show();
}

pub fn set_click_through(app: &AppHandle, on: bool) {
    let Some(w) = main_window(app) else { return };
    let _ = w.set_ignore_cursor_events(on);
    update(app, |s| {
        s.click_through = on;
        if on {
            s.settings_open = false;
        }
    });
}

pub fn toggle_click_through(app: &AppHandle) {
    let on = app.state::<AppState>().0.lock().map(|s| s.click_through).unwrap_or(false);
    set_click_through(app, !on);
}

pub fn toggle_settings(app: &AppHandle) {
    let open = update(app, |s| {
        s.settings_open = !s.settings_open;
        s.settings_open
    });
    if open {
        set_click_through(app, false);
        show(app);
    }
}

/// Places the window at the top centre of its monitor, just under a laptop webcam.
pub fn snap_top_center(app: &AppHandle) {
    let Some(w) = main_window(app) else { return };
    let monitor = match w.current_monitor() {
        Ok(Some(m)) => Some(m),
        _ => w.primary_monitor().ok().flatten(),
    };
    let Some(m) = monitor else { return };
    let Ok(size) = w.outer_size() else { return };
    let x = m.position().x + (m.size().width as i32 - size.width as i32) / 2;
    let y = m.position().y + (8.0 * m.scale_factor()) as i32;
    let _ = w.set_position(PhysicalPosition::new(x, y));
}

pub fn remember_geometry(app: &AppHandle) {
    let Some(w) = main_window(app) else { return };
    let (Ok(pos), Ok(size)) = (w.outer_position(), w.inner_size()) else { return };
    let st = app.state::<AppState>();
    let mut s = st.0.lock().unwrap_or_else(|e| e.into_inner());
    s.settings.x = Some(pos.x);
    s.settings.y = Some(pos.y);
    s.settings.width = Some(size.width);
    s.settings.height = Some(size.height);
    s.settings_dirty = true;
}

/// Writes settings to disk every couple of seconds when something changed.
pub fn autosave_settings(app: AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(2));
        save_settings_now(&app);
    });
}

pub fn save_settings_now(app: &AppHandle) {
    let snapshot = {
        let st = app.state::<AppState>();
        let mut s = st.0.lock().unwrap_or_else(|e| e.into_inner());
        if !s.settings_dirty {
            return;
        }
        s.settings_dirty = false;
        s.settings.clone()
    };
    settings::save(app, &snapshot);
}

// ---------- OBS ----------

/// Sends one request to OBS, connecting first if needed and retrying once on a dropped connection.
pub async fn obs_request(app: &AppHandle, request_type: &str, data: serde_json::Value) -> Result<serde_json::Value, String> {
    let cfg = app.state::<AppState>().0.lock().map(|s| s.settings.obs.clone()).unwrap_or_default();
    let conn = app.state::<ObsConn>();
    let mut guard = conn.0.lock().await;
    for attempt in 0..2 {
        if guard.is_none() {
            match Obs::connect(&cfg.host, cfg.port, &cfg.password).await {
                Ok(o) => *guard = Some(o),
                Err(e) => {
                    set_obs_status(app, &e);
                    return Err(e);
                }
            }
        }
        match guard.as_mut().unwrap().request(request_type, data.clone()).await {
            Ok(v) => {
                set_obs_status(app, "Connected to OBS");
                return Ok(v);
            }
            Err(e) if e.starts_with("OBS refused") => return Err(e),
            Err(e) => {
                *guard = None;
                if attempt == 1 {
                    set_obs_status(app, &e);
                    return Err(e);
                }
            }
        }
    }
    unreachable!()
}

/// Drops the OBS connection so the next request reconnects with new settings.
pub fn reset_obs(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        *app.state::<ObsConn>().0.lock().await = None;
    });
}

fn set_obs_status(app: &AppHandle, msg: &str) {
    update(app, |s| s.obs_status = msg.to_string());
}

/// Called when a new step becomes current: switches the OBS scene and adds a chapter marker.
fn on_step_entered(app: &AppHandle) {
    let (cfg, scene, title, script_path) = {
        let st = app.state::<AppState>();
        let s = st.0.lock().unwrap_or_else(|e| e.into_inner());
        let step = s.step();
        (s.settings.obs.clone(), step.and_then(|st| st.scene.clone()), step.map(|st| st.title.clone()), s.path.clone())
    };
    if !cfg.enabled {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if cfg.switch_scenes {
            if let Some(scene) = scene {
                if let Err(e) = obs_request(&app, "SetCurrentProgramScene", json!({ "sceneName": scene })).await {
                    set_obs_status(&app, &e);
                }
            }
        }
        if cfg.chapters {
            if let (Some(title), Some(path)) = (title, script_path) {
                add_chapter(&app, &title, &path).await;
            }
        }
    });
}

/// While OBS is recording, adds a chapter marker to the file (Hybrid MP4/MOV) and appends a
/// YouTube-ready `mm:ss Title` line to `<script>.chapters.txt`.
async fn add_chapter(app: &AppHandle, title: &str, script: &Path) {
    let Ok(status) = obs_request(app, "GetRecordStatus", json!({})).await else { return };
    if status["outputActive"].as_bool() != Some(true) || status["outputPaused"].as_bool() == Some(true) {
        return;
    }
    let Some(secs) = status["outputTimecode"].as_str().and_then(obs::timecode_secs) else { return };
    // Not every recording format takes chapter markers; the text file works with all of them.
    let _ = obs_request(app, "CreateRecordChapter", json!({ "chapterName": title })).await;

    let new_recording = update(app, |s| {
        let new = s.chapters.last_secs.is_none_or(|last| secs < last);
        s.chapters.last_secs = Some(secs);
        new
    });
    let mut out = String::new();
    if new_recording {
        out.push_str(&format!("\n# Recording started {}\n", local_stamp()));
        if secs > 0 {
            out.push_str("00:00 Intro\n");
        }
    }
    out.push_str(&format!("{} {}\n", format_chapter_time(secs), title));
    let file = script.with_extension("chapters.txt");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&file) {
        let _ = f.write_all(out.as_bytes());
    }
}

pub fn format_chapter_time(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, secs % 3600 / 60, secs % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m:02}:{s:02}") }
}

fn local_stamp() -> String {
    // Seconds since the Unix epoch; precise local time formatting is not worth a dependency here.
    format!("(unix time {})", now_ms() / 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chapter_times_follow_youtube_format() {
        assert_eq!(format_chapter_time(0), "00:00");
        assert_eq!(format_chapter_time(65), "01:05");
        assert_eq!(format_chapter_time(3725), "1:02:05");
    }
}
