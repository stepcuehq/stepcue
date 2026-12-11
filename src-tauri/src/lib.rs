mod app;
mod capture;
mod obs;
mod selftest;
mod settings;

use app::{AppState, ObsConn, State};
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, DragDropEvent, Manager, PhysicalPosition, PhysicalSize, RunEvent, WindowEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

/// Runs a named action. Hotkeys, the tray menu and the UI all come through here.
fn act(app: &AppHandle, action: &str) {
    match action {
        "next" => app::go(app, 1),
        "prev" => app::go(app, -1),
        "scroll_down" => scroll(app, 1),
        "scroll_up" => scroll(app, -1),
        "copy_run" => app::copy_run(app),
        "toggle_visible" => app::toggle_visible(app),
        "click_through" => app::toggle_click_through(app),
        "reset_timers" => app::reset_timers(app),
        "settings" => app::toggle_settings(app),
        "open_script" => app::open_script_dialog(app),
        "snap" => app::snap_top_center(app),
        "self_test" => {
            tauri::async_runtime::spawn(selftest::run(app.clone()));
        }
        "quit" => {
            app::remember_geometry(app);
            app::save_settings_now(app);
            app.exit(0);
        }
        other => eprintln!("stepcue: unknown action {other}"),
    }
}

fn scroll(app: &AppHandle, dir: i32) {
    use tauri::Emitter;
    let _ = app.emit("scroll", dir);
}

// ---------- commands called by the window ----------

#[tauri::command]
fn get_view(app: AppHandle) -> serde_json::Value {
    app::view_json(&app)
}

#[tauri::command]
fn action(app: AppHandle, name: String) {
    act(&app, &name);
}

#[tauri::command]
fn goto_step(app: AppHandle, index: usize) {
    app::goto(&app, index);
}

#[tauri::command]
fn load_script(app: AppHandle, path: String) {
    app::load_script(&app, &PathBuf::from(path));
}

/// Saves settings from the settings panel and applies what changed.
#[tauri::command]
fn update_settings(app: AppHandle, settings: settings::Settings) -> Result<(), String> {
    let new = settings.normalise();
    let old = app::update(&app, |s| {
        let old = s.settings.clone();
        s.settings = new.clone();
        s.settings_dirty = true;
        old
    });
    if old.hotkeys != new.hotkeys {
        register_hotkeys(&app)?;
    }
    if old.obs != new.obs {
        app::reset_obs(&app);
    }
    app::save_settings_now(&app);
    Ok(())
}

// ---------- hotkeys ----------

/// (Re)registers every hotkey from settings. Returns the ones that could not be registered.
fn register_hotkeys(app: &AppHandle) -> Result<(), String> {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    let hotkeys = app.state::<AppState>().0.lock().map(|s| s.settings.hotkeys.clone()).unwrap_or_default();
    let mut problems = Vec::new();
    for (action, accel) in hotkeys {
        if accel.trim().is_empty() {
            continue;
        }
        let result = accel.parse::<Shortcut>().map_err(|e| e.to_string()).and_then(|sc| {
            gs.on_shortcut(sc, move |app, _, event| {
                if event.state() == ShortcutState::Pressed {
                    act(app, &action);
                }
            })
            .map_err(|e| e.to_string())
        });
        if let Err(e) = result {
            problems.push(format!("{accel}: {e}"));
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(format!("Some hotkeys could not be registered (another app may use them): {}", problems.join("; ")))
    }
}

// ---------- setup ----------

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let item = |id: &str, label: &str| MenuItem::with_id(app, id, label, true, None::<&str>);
    let menu = Menu::with_items(
        app,
        &[
            &item("toggle_visible", "Show / hide prompter")?,
            &item("click_through", "Click-through on / off")?,
            &item("open_script", "Open script…")?,
            &item("snap", "Move to top centre")?,
            &item("self_test", "Run OBS self-test")?,
            &item("settings", "Settings")?,
            &PredefinedMenuItem::separator(app)?,
            &item("quit", "Quit StepCue")?,
        ],
    )?;
    let mut tray = TrayIconBuilder::with_id("stepcue")
        .tooltip("StepCue: prompter hidden from screen capture")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| act(app, event.id().as_ref()));
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let handle = app.handle().clone();
    let settings = settings::load(&handle);
    let last_script = settings.last_script.clone();
    let (x, y, w, h) = (settings.x, settings.y, settings.width, settings.height);
    app.manage(AppState(Mutex::new(State { settings, started_at_ms: app::now_ms(), ..State::default() })));
    app.manage(ObsConn(tokio::sync::Mutex::new(None)));

    let window = app.get_webview_window("main").ok_or("main window missing")?;
    if let (Some(w), Some(h)) = (w, h) {
        let _ = window.set_size(PhysicalSize::new(w, h));
    }
    match (x, y) {
        (Some(x), Some(y)) => {
            let _ = window.set_position(PhysicalPosition::new(x, y));
        }
        _ => app::snap_top_center(&handle),
    }

    if let Err(e) = register_hotkeys(&handle) {
        app::update(&handle, |s| s.error = Some(e));
    }
    build_tray(&handle)?;

    // A script path on the command line wins over the last one used.
    let script = std::env::args().nth(1).or(last_script).map(PathBuf::from).filter(|p| p.exists());
    if let Some(p) = script {
        app::load_script(&handle, &p);
    }
    app::watch_script(handle.clone());
    app::autosave_settings(handle.clone());

    // Capture exclusion is applied inside show(), before the window first appears.
    app::show(&handle);
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![get_view, action, goto_step, load_script, update_settings])
        .setup(setup)
        .on_window_event(|window, event| match event {
            WindowEvent::Moved(_) | WindowEvent::Resized(_) => app::remember_geometry(window.app_handle()),
            WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) => {
                if let Some(p) = paths.first() {
                    app::load_script(window.app_handle(), p);
                }
            }
            _ => {}
        })
        .build(tauri::generate_context!())
        .expect("error while building StepCue")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                app::save_settings_now(app);
            }
        });
}
