//! The tray follows the saved device preference, including changes made while
//! the window is hidden. All native tray changes run on the UI thread.
use bodyledger::{Database, Res};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{
    menu::MenuBuilder,
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, WindowEvent,
};

const TRAY: &str = "bodyledger";
#[derive(Default)]
pub struct Preference(AtomicBool);

pub fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}
pub fn window_event(w: &tauri::Window, event: &WindowEvent) {
    if let WindowEvent::CloseRequested { api, .. } = event {
        if w.label() != "main" {
            return;
        }
        // A CLI command may have committed since the last poll.
        load(w.app_handle());
        if w.state::<Preference>().0.load(Ordering::Acquire)
            && w.app_handle().tray_by_id(TRAY).is_some()
            && w.hide().is_ok()
        {
            api.prevent_close();
        }
    }
}
fn visible(app: &AppHandle, enabled: bool) -> Res<()> {
    if let Some(icon) = app.tray_by_id(TRAY) {
        icon.set_visible(enabled)?;
    } else if enabled {
        let menu = MenuBuilder::new(app)
            .text("show-ledger", "打开 BodyLedger")
            .separator()
            .text("quit-ledger", "完全退出")
            .build()?;
        let icon = app.default_window_icon().ok_or("没有找到应用图标")?.clone();
        TrayIconBuilder::with_id(TRAY)
            .icon(icon)
            .tooltip("BodyLedger · 饮食与身体记录")
            .menu(&menu)
            .show_menu_on_left_click(false)
            .on_menu_event(|app, event| match event.id.as_ref() {
                "show-ledger" => show(app),
                "quit-ledger" => app.exit(0),
                _ => (),
            })
            .on_tray_icon_event(|icon, event| {
                if matches!(
                    event,
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    }
                ) {
                    show(icon.app_handle())
                }
            })
            .build(app)?;
    }
    Ok(())
}
fn saved(app: &AppHandle) -> Res<bool> {
    let prefs =
        app.state::<Database>()
            .call("desktop.preferences", serde_json::json!({}), "desktop")?;
    Ok(prefs["tray"] == true)
}
pub fn load(app: &AppHandle) {
    let Ok(enabled) = saved(app) else { return };
    let state = app.state::<Preference>();
    if state.0.load(Ordering::Acquire) == enabled {
        return;
    }
    if !enabled {
        // Never remove the last way to reach a hidden window.
        if let Some(w) = app.get_webview_window("main") {
            if !w.is_visible().unwrap_or(false) && w.show().is_err() {
                return;
            }
        }
    }
    if visible(app, enabled).is_ok() {
        state.0.store(enabled, Ordering::Release);
    }
}
pub fn sync(app: &AppHandle) {
    if saved(app)
        .is_ok_and(|enabled| enabled != app.state::<Preference>().0.load(Ordering::Acquire))
    {
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || load(&handle));
    }
}
