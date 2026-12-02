//! Global hotkeys. The frontend sends the full `{ action: accelerator }` map; we register
//! only what changed. Actions run here, in Rust, so they work while the window is hidden:
//! `voice:<id>` selects a voice, `changer`, `background`, `mute` and `hear` toggle.
//! The UI is told afterwards through the `state` event.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutEvent, ShortcutState};

#[derive(Default)]
pub struct Hotkeys {
    /// shortcut id -> (shortcut, action)
    active: Mutex<HashMap<u32, (Shortcut, String)>>,
}

#[derive(serde::Serialize)]
pub struct SetResult {
    pub failed: Vec<String>,
}

/// Turn a frontend accelerator ("Ctrl+Shift+A", "Numpad1") into a plugin Shortcut.
pub fn parse(acc: &str) -> Option<Shortcut> {
    acc.parse::<Shortcut>().ok()
}

pub fn handle(app: &AppHandle, shortcut: &Shortcut, event: ShortcutEvent) {
    if event.state() != ShortcutState::Pressed {
        return;
    }
    let action = app.state::<Hotkeys>().active.lock().unwrap().get(&shortcut.id()).map(|(_, a)| a.clone());
    if let Some(action) = action {
        crate::run_action(app, &action);
    }
}

pub fn set(app: &AppHandle, map: HashMap<String, String>) -> SetResult {
    let gs = app.global_shortcut();
    let hotkeys = app.state::<Hotkeys>();
    let mut active = hotkeys.active.lock().unwrap();

    // desired: shortcut id -> (shortcut, action); first owner wins on duplicates
    let mut desired: HashMap<u32, (Shortcut, String)> = HashMap::new();
    let mut failed = Vec::new();
    let mut entries: Vec<_> = map.into_iter().filter(|(_, acc)| !acc.is_empty()).collect();
    entries.sort();
    for (action, acc) in entries {
        match parse(&acc) {
            Some(sc) => {
                desired.entry(sc.id()).or_insert((sc, action));
            }
            None => failed.push(action),
        }
    }

    let current: HashSet<u32> = active.keys().copied().collect();
    let wanted: HashSet<u32> = desired.keys().copied().collect();
    for gone in current.difference(&wanted) {
        if let Some((sc, _)) = active.remove(gone) {
            let _ = gs.unregister(sc);
        }
    }
    for (sid, (sc, action)) in desired {
        if let Some(entry) = active.get_mut(&sid) {
            entry.1 = action; // same keys, maybe a different action now
            continue;
        }
        match gs.register(sc) {
            Ok(()) => {
                active.insert(sid, (sc, action));
            }
            Err(_) => failed.push(action),
        }
    }
    SetResult { failed }
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn parses_frontend_accelerators() {
        for acc in ["Ctrl+A", "Ctrl+Alt+Shift+F13", "Numpad1", "NumpadAdd", "Shift+1", "Alt+Space", "Ctrl+Up", "F24", "Ctrl+-"] {
            assert!(parse(acc).is_some(), "failed to parse {acc}");
        }
    }

    #[test]
    fn same_combo_same_id() {
        assert_eq!(parse("Ctrl+Shift+A").unwrap().id(), parse("Shift+Ctrl+A").unwrap().id());
    }
}
