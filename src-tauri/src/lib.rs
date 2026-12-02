//! Sonic Mask app shell. Audio lives in `sonic-mask-engine`; this file wires the window,
//! tray and global hotkeys to it and reports its stats back.

mod hotkeys;

use serde::Serialize;
use sonic_mask_engine::voices::{self, VOICES};
use sonic_mask_engine::{voicebox, Config, Controls, Engine, RATE};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WindowEvent, Wry};
use tauri_plugin_autostart::ManagerExt as _;

struct AppState {
    engine: Mutex<Option<Engine>>,
    controls: Arc<Controls>,
    close_to_tray: AtomicBool,
}

/// Tray checkboxes, kept in step with the window.
struct TrayItems {
    changer: CheckMenuItem<Wry>,
    background: CheckMenuItem<Wry>,
}

// ---------- devices and engine ----------

#[derive(Serialize)]
struct Device {
    id: String,
    name: String,
    is_default: bool,
}

#[derive(Serialize)]
struct DeviceList {
    inputs: Vec<Device>,
    outputs: Vec<Device>,
    /// VB-CABLE's "CABLE Input", if installed.
    cable: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StatsOut {
    running: bool,
    input_peak: f32,
    output_peak: f32,
    latency_ms: f64,
    latency_peak_ms: f64,
    voice_ms: f32,
    load: f32,
    dropouts: u32,
    trims: u32,
    capture_period_ms: f32,
    render_period_ms: f32,
    /// Latency breakdown (ms): mic packet age, our ring, and the cable side.
    mic_ms: f64,
    ring_ms: f64,
    cable_ms: f64,
    info: String,
    error: Option<String>,
}

fn convert(list: Vec<sonic_mask_engine::DeviceInfo>) -> Vec<Device> {
    list.into_iter().map(|d| Device { id: d.id, name: d.name, is_default: d.is_default }).collect()
}

#[tauri::command(async)]
fn devices() -> Result<DeviceList, String> {
    let d = sonic_mask_engine::list_devices()?;
    let cable = d.cable().map(|c| c.id.clone());
    Ok(DeviceList { inputs: convert(d.inputs), outputs: convert(d.outputs), cable })
}

#[tauri::command(async)]
fn engine_start(
    state: tauri::State<'_, AppState>,
    input: Option<String>,
    output: Option<String>,
    monitor: Option<String>,
    safety_ms: Option<u32>,
) -> Result<(), String> {
    let mut slot = state.engine.lock().unwrap();
    if let Some(old) = slot.take() {
        old.stop();
    }
    let config = Config { input, output, monitor, safety_ms: safety_ms.unwrap_or(2).min(40) };
    *slot = Some(Engine::start(config, state.controls.clone())?);
    Ok(())
}

#[tauri::command(async)]
fn engine_stop(state: tauri::State<'_, AppState>) {
    if let Some(e) = state.engine.lock().unwrap().take() {
        e.stop();
    }
}

#[tauri::command]
fn engine_stats(state: tauri::State<'_, AppState>) -> Option<StatsOut> {
    let slot = state.engine.lock().unwrap();
    let s = slot.as_ref()?.stats();
    Some(StatsOut {
        running: s.running,
        input_peak: s.input_peak,
        output_peak: s.output_peak,
        latency_ms: s.latency_ms,
        latency_peak_ms: s.latency_peak_ms,
        voice_ms: s.voice_ms,
        load: s.load,
        dropouts: s.dropouts,
        trims: s.trims,
        capture_period_ms: s.capture_period_ms,
        render_period_ms: s.render_period_ms,
        mic_ms: s.capture_age_ms,
        ring_ms: s.fill_ms,
        cable_ms: (s.queue_ms - s.fill_ms).max(0.0),
        info: s.info,
        error: s.error,
    })
}

// ---------- voices ----------

#[derive(Serialize)]
struct ControlOut {
    id: &'static str,
    label: &'static str,
    unit: &'static str,
    min: f32,
    max: f32,
    default: f32,
    step: f32,
    /// True for the background bed's level.
    background: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct VoiceOut {
    id: &'static str,
    name: &'static str,
    category: &'static str,
    description: &'static str,
    /// Delay the voice adds at its default settings (ms).
    latency_ms: f32,
    /// Name of the background bed, if the voice has one.
    background: Option<&'static str>,
    controls: Vec<ControlOut>,
}

/// The whole catalog, in display order.
#[tauri::command]
fn voices() -> Vec<VoiceOut> {
    let latencies = voicebox::default_latencies(RATE);
    VOICES
        .iter()
        .zip(latencies)
        .map(|(v, latency_ms)| VoiceOut {
            id: v.id,
            name: v.name,
            category: v.category,
            description: v.description,
            latency_ms,
            background: v.bed.map(|b| b.name()),
            controls: v
                .controls
                .iter()
                .map(|c| ControlOut {
                    id: c.id,
                    label: c.label,
                    unit: c.unit,
                    min: c.min,
                    max: c.max,
                    default: c.default,
                    step: c.step,
                    background: c.targets.iter().any(|t| matches!(t, voices::Target::Bed)),
                })
                .collect(),
        })
        .collect()
}

/// What the switches are set to; sent to the window as the `state` event.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct SwitchState {
    voice: &'static str,
    changer: bool,
    background: bool,
    muted: bool,
    hear_myself: bool,
}

fn switch_state(c: &Controls) -> SwitchState {
    SwitchState {
        voice: VOICES[c.voice()].id,
        changer: c.changer_on(),
        background: c.background_on(),
        muted: c.muted(),
        hear_myself: c.hear_myself(),
    }
}

/// Tell the window and the tray that a switch moved.
fn announce(app: &AppHandle) {
    let state = switch_state(&app.state::<AppState>().controls);
    if let Some(t) = app.try_state::<TrayItems>() {
        let _ = t.changer.set_checked(state.changer);
        let _ = t.background.set_checked(state.background);
    }
    let _ = app.emit("state", state);
}

/// Run a hotkey or tray action by name.
pub(crate) fn run_action(app: &AppHandle, action: &str) {
    let c = app.state::<AppState>().controls.clone();
    if let Some(id) = action.strip_prefix("voice:") {
        if let Some(i) = voices::find(id) {
            // Pressing the hotkey of the voice already on goes back to Clean.
            if c.voice() == i && c.changer_on() && i != 0 {
                c.set_voice(0);
            } else {
                c.set_voice(i);
                c.set_changer(true);
            }
        }
    } else {
        match action {
            "changer" => c.set_changer(!c.changer_on()),
            "background" => c.set_background(!c.background_on()),
            "mute" => c.set_muted(!c.muted()),
            "hear" => c.set_hear_myself(!c.hear_myself()),
            _ => return,
        }
    }
    announce(app);
}

#[tauri::command]
fn get_state(state: tauri::State<'_, AppState>) -> SwitchState {
    switch_state(&state.controls)
}

#[tauri::command]
fn set_voice(app: AppHandle, state: tauri::State<'_, AppState>, voice: String) -> Result<(), String> {
    let i = voices::find(&voice).ok_or("Unknown voice")?;
    state.controls.set_voice(i);
    announce(&app);
    Ok(())
}

#[tauri::command]
fn set_param(state: tauri::State<'_, AppState>, voice: String, control: String, value: f32) -> Result<(), String> {
    let v = voices::find(&voice).ok_or("Unknown voice")?;
    let c = VOICES[v].controls.iter().position(|c| c.id == control).ok_or("Unknown control")?;
    state.controls.set_param(v, c, value);
    Ok(())
}

#[tauri::command]
fn set_switch(app: AppHandle, state: tauri::State<'_, AppState>, name: String, on: bool) -> Result<(), String> {
    let c = &state.controls;
    match name.as_str() {
        "changer" => c.set_changer(on),
        "background" => c.set_background(on),
        "muted" => c.set_muted(on),
        "hearMyself" => c.set_hear_myself(on),
        _ => return Err("Unknown switch".into()),
    }
    announce(&app);
    Ok(())
}

#[tauri::command]
fn set_gain(state: tauri::State<'_, AppState>, db: f32) {
    state.controls.set_gain_db(db);
}

#[tauri::command]
fn set_hotkeys(app: AppHandle, map: HashMap<String, String>) -> hotkeys::SetResult {
    hotkeys::set(&app, map)
}

// ---------- window, tray, startup ----------

#[tauri::command]
fn set_close_to_tray(state: tauri::State<'_, AppState>, on: bool) {
    state.close_to_tray.store(on, Ordering::Relaxed);
}

#[tauri::command]
fn autostart_get(app: AppHandle) -> bool {
    app.autolaunch().is_enabled().unwrap_or(false)
}

#[tauri::command]
fn autostart_set(app: AppHandle, on: bool) -> Result<bool, String> {
    let al = app.autolaunch();
    if on { al.enable() } else { al.disable() }.map_err(|e| e.to_string())?;
    Ok(al.is_enabled().unwrap_or(false))
}

/// Only VB-CABLE's download page and this project's repository open from the app.
fn url_allowed(url: &str) -> bool {
    matches!(url, "https://vb-audio.com/Cable/" | "https://github.com/Shalby-Industries/sonic-mask")
}

#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    if !url_allowed(&url) {
        return Err("That address can't be opened from here.".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", &url])
            .creation_flags(0x0800_0000) // no console window
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn build_tray(app: &tauri::App) -> tauri::Result<()> {
    let c = app.state::<AppState>().controls.clone();
    let show = MenuItem::with_id(app, "show", "Show Sonic Mask", true, None::<&str>)?;
    let changer = CheckMenuItem::with_id(app, "changer", "Voice Changer", true, c.changer_on(), None::<&str>)?;
    let background = CheckMenuItem::with_id(app, "background", "Background effects", true, c.background_on(), None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&show, &sep, &changer, &background, &sep2, &quit])?;
    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip("Sonic Mask")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main(app),
            "changer" | "background" => run_action(app, event.id.as_ref()),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    app.manage(TrayItems { changer, background });
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // A second launch focuses the running window instead of opening the mic twice.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main(app)))
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, Some(vec!["--minimized"])))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| hotkeys::handle(app, shortcut, event))
                .build(),
        )
        .manage(hotkeys::Hotkeys::default())
        .manage(AppState { engine: Mutex::new(None), controls: Arc::new(Controls::default()), close_to_tray: AtomicBool::new(true) })
        .setup(|app| {
            build_tray(app)?;
            if std::env::args().any(|a| a == "--minimized") {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.hide();
                }
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.state::<AppState>().close_to_tray.load(Ordering::Relaxed) {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            devices,
            engine_start,
            engine_stop,
            engine_stats,
            voices,
            get_state,
            set_voice,
            set_param,
            set_switch,
            set_gain,
            set_hotkeys,
            set_close_to_tray,
            autostart_get,
            autostart_set,
            open_url
        ])
        .build(tauri::generate_context!())
        .expect("error while building Sonic Mask")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                if let Some(e) = app.state::<AppState>().engine.lock().unwrap().take() {
                    e.stop();
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_serializes_every_voice() {
        let list = voices();
        assert_eq!(list.len(), VOICES.len());
        let json = serde_json::to_value(&list).unwrap();
        assert_eq!(json[0]["id"], "clean");
        assert!(json.as_array().unwrap().iter().all(|v| v["latencyMs"].is_number()));
    }

    /// Writes the catalog for the plain-browser preview (`npm run ui`):
    /// `cargo test -p sonic-mask -- --ignored dump_catalog` writes src/js/demo-voices.json.
    #[test]
    #[ignore]
    fn dump_catalog() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/js/demo-voices.json");
        std::fs::write(path, serde_json::to_string_pretty(&voices()).unwrap()).unwrap();
    }

    #[test]
    fn only_known_urls_open() {
        assert!(url_allowed("https://vb-audio.com/Cable/"));
        assert!(!url_allowed("https://example.com"));
    }
}
