//! System-wide media shortcuts (global hotkeys), registered through tauri-plugin-global-shortcut.
//!
//! Playback, volume, like, show/hide and desktop-lyrics actions are handled natively so they
//! keep working while the main window is hidden in the tray.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::CmdResult;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShortcutBinding {
    pub action: String,
    pub accelerator: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutApplyResult {
    pub action: String,
    pub accelerator: String,
    pub ok: bool,
    pub error: Option<String>,
}

fn toggle_main_window(app: &AppHandle) {
    let Some(win) = app.get_webview_window("main") else { return };
    let visible = win.is_visible().unwrap_or(false);
    let minimized = win.is_minimized().unwrap_or(false);
    if visible && !minimized {
        let _ = win.hide();
    } else {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

pub(crate) fn handle_action(app: &AppHandle, action: &str) {
    match action {
        "show_hide" => toggle_main_window(app),
        "dlyrics" => crate::dlyrics::toggle_from_shortcut(app),
        _ => {
            let Some(state) = app.try_state::<crate::AppState>() else { return };
            let engine = &state.amber.engine;
            match action {
                "toggle" => engine.toggle(),
                "prev" => engine.prev(),
                "next" => engine.next(),
                "vol_up" | "vol_down" => {
                    let step = if action == "vol_up" { 0.05 } else { -0.05 };
                    let cur = engine.snapshot().volume;
                    let next = (cur + step).clamp(0.0, 1.0);
                    engine.set_volume(next);
                    if let Ok(db) = state.amber.db.lock() {
                        let _ = db.set_setting("volume", &format!("{next:.3}"));
                    }
                }
                "like" => {
                    let Some(track) = engine.snapshot().current else { return };
                    let liked = match state.amber.db.lock() {
                        Ok(db) => db.toggle_favorite(track.id).unwrap_or(false),
                        Err(_) => return,
                    };
                    let _ = app.emit("shortcut:liked", serde_json::json!({ "id": track.id, "liked": liked }));
                    let _ = app.emit("library:changed", ());
                }
                _ => {}
            }
        }
    }
}

/// Unregisters every previously bound accelerator and registers the provided list.
/// `enabled == false` only clears the registrations. Each binding reports its own outcome so
/// the settings page can show "正常" / "冲突（被占用）" per row.
#[tauri::command]
pub async fn global_shortcuts_apply(app: AppHandle, enabled: bool, bindings: Vec<ShortcutBinding>) -> CmdResult<Vec<ShortcutApplyResult>> {
    let gs = app.global_shortcut();
    if let Err(e) = gs.unregister_all() {
        eprintln!("[amber] unregister shortcuts: {e}");
    }
    let mut out = Vec::with_capacity(bindings.len());
    if !enabled {
        for b in bindings {
            out.push(ShortcutApplyResult {
                action: b.action,
                accelerator: b.accelerator,
                ok: false,
                error: Some("disabled".into()),
            });
        }
        return Ok(out);
    }
    let mut seen: HashMap<String, String> = HashMap::new();
    for b in bindings {
        let acc = b.accelerator.trim().to_string();
        if acc.is_empty() {
            out.push(ShortcutApplyResult {
                action: b.action,
                accelerator: acc,
                ok: false,
                error: Some("未设置快捷键".into()),
            });
            continue;
        }
        let key = acc.to_lowercase();
        if let Some(first) = seen.get(&key) {
            out.push(ShortcutApplyResult {
                action: b.action,
                accelerator: acc,
                ok: false,
                error: Some(format!("与「{}」重复", first)),
            });
            continue;
        }
        let action = b.action.clone();
        let cb_action = action.clone();
        match gs.on_shortcut(acc.as_str(), move |app, _shortcut, event| {
            if event.state == ShortcutState::Pressed {
                handle_action(app, &cb_action);
            }
        }) {
            Ok(()) => {
                seen.insert(key, action.clone());
                out.push(ShortcutApplyResult {
                    action: b.action,
                    accelerator: acc,
                    ok: true,
                    error: None,
                });
            }
            Err(e) => out.push(ShortcutApplyResult {
                action: b.action,
                accelerator: acc,
                ok: false,
                error: Some(format!("无法注册（可能已被其他程序占用）：{e}")),
            }),
        }
    }
    Ok(out)
}
