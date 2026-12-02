//! Sonic Mask app shell. Audio lives in `sonic-mask-engine`; this file only wires
//! the window's buttons to it and reports its stats back.

use serde::Serialize;
use sonic_mask_engine::{dsp::Voice, Config, Controls, Engine};
use std::sync::{Arc, Mutex};
use tauri::Manager;

struct AppState {
    engine: Mutex<Option<Engine>>,
    controls: Arc<Controls>,
}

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

#[tauri::command]
fn set_gain(state: tauri::State<'_, AppState>, db: f32) {
    state.controls.set_gain_db(db);
}

#[tauri::command]
fn set_voice(state: tauri::State<'_, AppState>, voice: String) -> Result<(), String> {
    let v = Voice::from_name(&voice).ok_or("Unknown voice")?;
    state.controls.set_voice(v);
    Ok(())
}

#[tauri::command]
fn set_muted(state: tauri::State<'_, AppState>, on: bool) {
    state.controls.set_muted(on);
}

#[tauri::command]
fn set_hear_myself(state: tauri::State<'_, AppState>, on: bool) {
    state.controls.set_hear_myself(on);
}

fn show_main(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // A second launch focuses the running window instead of opening the mic twice.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main(app)))
        .manage(AppState { engine: Mutex::new(None), controls: Arc::new(Controls::default()) })
        .invoke_handler(tauri::generate_handler![
            devices,
            engine_start,
            engine_stop,
            engine_stats,
            set_gain,
            set_voice,
            set_muted,
            set_hear_myself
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
