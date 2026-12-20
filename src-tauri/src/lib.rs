mod cursor_art;
mod cursors;
mod hook;
mod mouse;
mod profile;
mod tab_target;

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use mouse::{devices, read, set_autostart, SystemMouse};
use profile::{active, sanitize, Settings};
use serde::Serialize;
use tauri::{AppHandle, Manager, RunEvent, WindowEvent};

struct Core {
    path: PathBuf,
    settings: Mutex<Settings>,
    message: Mutex<String>,
    devices: Mutex<(Instant, Vec<mouse::Device>)>,
    restore_on_load: AtomicBool,
    hook: hook::Hook,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppState {
    settings: Settings,
    system: SystemMouse,
    session: hook::Session,
    devices: Vec<mouse::Device>,
    desktop: bool,
    message: String,
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            window_minimize,
            window_toggle_maximize,
            window_close,
            load_state,
            commit_settings,
            guide_permission,
            reopen_app,
            live_mouse,
            open_coffee
        ])
        .setup(|app| {
            let path = settings_path(app.handle())?;
            if let Some(dir) = path.parent() {
                cursors::set_dir(dir.to_path_buf());
            }
            let (mut settings, resumed) = load_settings(&path);
            let message = if resumed {
                format!("Restoring {}.", active(&settings).name)
            } else {
                let pointer = read().unwrap_or_default();
                adopt(&mut settings, &pointer);
                loaded_message().into()
            };
            let hook = hook::Hook::start(app.handle().clone());
            hook.configure(hook::HookConfig::from_profile(&active(&settings)));
            app.manage(Core {
                path,
                settings: Mutex::new(settings),
                message: Mutex::new(message),
                devices: Mutex::new((Instant::now(), Vec::new())),
                restore_on_load: AtomicBool::new(resumed),
                hook,
            });
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" && matches!(event, WindowEvent::Destroyed) {
                window.app_handle().exit(0);
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building A1152 Mouse Performance")
        .run(|app, event| {
            if matches!(event, RunEvent::Exit) {
                app.state::<Core>().hook.stop();
                cursors::reload();
            }
        });
}

fn loaded_message() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        "Loaded this Mac's pointer settings into Code. Nothing has been changed yet."
    }
    #[cfg(not(target_os = "macos"))]
    {
        "Loaded this PC's pointer settings into Code. Nothing has been changed yet."
    }
}

fn settings_path(app: &tauri::AppHandle) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let dir = app.path().app_config_dir()?;
    fs::create_dir_all(&dir)?;
    Ok(dir.join("settings.json"))
}

fn load_settings(path: &std::path::Path) -> (Settings, bool) {
    match fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str(&text) {
            Ok(settings) => (sanitize(settings), true),
            Err(_) => {
                let _ = fs::rename(path, path.with_extension("json.bak"));
                (Settings::default(), false)
            }
        },
        Err(_) => (Settings::default(), false),
    }
}

fn save_settings(path: &std::path::Path, settings: &Settings) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let text = serde_json::to_string_pretty(settings).map_err(|error| error.to_string())?;
    fs::write(path, text).map_err(|error| error.to_string())
}

fn adopt(settings: &mut Settings, system: &SystemMouse) {
    let id = settings.active_profile_id.clone();
    let Some(profile) = settings.profiles.iter_mut().find(|profile| profile.id == id) else {
        return;
    };
    profile.speed.pointer_speed = system.pointer_speed;
    profile.speed.curve = system.curve.clone();
    profile.speed.scroll_lines = system.scroll_lines;
    profile.speed.scroll_page = system.scroll_page;
    profile.cursor.size = system.cursor_size.clamp(1, profile::MAX_CURSOR_SIZE);
    profile.cursor.trails = system.trails;
    profile.cursor.shadow = system.cursor_shadow;
    profile.cursor.snap_to_default = system.snap_to_default;
    profile.cursor.hide_while_typing = system.hide_while_typing;
    profile.productivity.double_click_ms = system.double_click_ms;
    profile.productivity.drag_px = system.drag_px;
}

fn cached_devices(core: &Core) -> Vec<mouse::Device> {
    let mut slot = core.devices.lock().unwrap_or_else(|error| error.into_inner());
    if slot.1.is_empty() || slot.0.elapsed() > Duration::from_secs(5) {
        *slot = (Instant::now(), devices());
    }
    slot.1.clone()
}

fn snapshot(core: &Core) -> AppState {
    let settings = core.settings.lock().unwrap_or_else(|error| error.into_inner()).clone();
    let message = core.message.lock().unwrap_or_else(|error| error.into_inner()).clone();
    AppState {
        settings,
        system: read().unwrap_or_default(),
        session: core.hook.session(),
        devices: cached_devices(core),
        desktop: true,
        message,
    }
}

fn restore_if_needed(core: &Core) {
    if !core.restore_on_load.swap(false, Ordering::AcqRel) {
        return;
    }
    let settings = core.settings.lock().unwrap_or_else(|error| error.into_inner()).clone();
    let profile = active(&settings);
    let mut notes = Vec::new();
    if let Err(error) = mouse::apply(&profile) {
        notes.push(error);
    }
    if let Err(error) = set_autostart(settings.start_with_windows) {
        notes.push(format!("Sign-in start: {error}"));
    }
    let message = if notes.is_empty() {
        format!("Restored {}.", profile.name)
    } else {
        notes.join(" ")
    };
    *core.message.lock().unwrap_or_else(|error| error.into_inner()) = message;
}

#[tauri::command]
async fn load_state(app: AppHandle) -> Result<AppState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let core = app.state::<Core>();
        restore_if_needed(&core);
        Ok(snapshot(&core))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn commit_settings(app: AppHandle, settings: Settings) -> Result<AppState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let core = app.state::<Core>();
        core.restore_on_load.store(false, Ordering::Release);
        let settings = sanitize(settings);
        let profile = active(&settings);
        {
            let mut guard = core.settings.lock().unwrap_or_else(|error| error.into_inner());
            save_settings(&core.path, &settings)?;
            core.hook.configure(hook::HookConfig::from_profile(&profile));
            let mut notes = Vec::new();
            if let Err(error) = mouse::apply(&profile) {
                notes.push(error);
            }
            if let Err(error) = set_autostart(settings.start_with_windows) {
                notes.push(format!("Sign-in start: {error}"));
            }
            let message = if notes.is_empty() {
                format!("Applied {}.", profile.name)
            } else {
                notes.join(" ")
            };
            *guard = settings;
            *core.message.lock().unwrap_or_else(|error| error.into_inner()) = message;
        }
        Ok(snapshot(&core))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn guide_permission(app: AppHandle, step: String) -> Result<AppState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(target_os = "macos")]
        hook::guide_permission(&step)?;
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (app, step);
            return Err("Permissions are a Mac step.".into());
        }
        let core = app.state::<Core>();
        Ok(snapshot(&core))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
fn reopen_app(app: AppHandle) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        hook::relaunch()?;
        app.exit(0);
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = app;
        Err("Reopen is a Mac step.".into())
    }
}

#[tauri::command]
fn live_mouse(app: AppHandle) -> hook::MouseLive {
    app.state::<Core>().hook.live()
}

#[tauri::command]
fn open_coffee() -> Result<(), String> {
    const URL: &str = "https://buymeacoffee.com/carlosx";
    #[cfg(target_os = "macos")]
    let status = std::process::Command::new("open").arg(URL).status();
    #[cfg(target_os = "windows")]
    let status = std::process::Command::new("cmd").args(["/C", "start", "", URL]).status();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let status = Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "Opening a browser is not available."));
    let status = status.map_err(|error| error.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err("Could not open the coffee page.".into())
    }
}

#[tauri::command]
fn window_minimize(window: tauri::WebviewWindow) -> Result<(), String> {
    window.minimize().map_err(|error| error.to_string())
}

#[tauri::command]
fn window_toggle_maximize(window: tauri::WebviewWindow) -> Result<bool, String> {
    let maximized = window.is_maximized().map_err(|error| error.to_string())?;
    if maximized {
        window.unmaximize().map_err(|error| error.to_string())?;
    } else {
        window.maximize().map_err(|error| error.to_string())?;
    }
    window.is_maximized().map_err(|error| error.to_string())
}

#[tauri::command]
fn window_close(window: tauri::WebviewWindow) -> Result<(), String> {
    window.close().map_err(|error| error.to_string())
}
