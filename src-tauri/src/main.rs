#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use bodyledger::Database;
use serde_json::Value;
#[cfg(not(feature = "ui-qa"))]
use tauri_plugin_notification::NotificationExt;
mod agent;
#[cfg(feature = "ui-qa")]
mod qa;
#[cfg(not(feature = "ui-qa"))]
mod resident;

// The timer belongs to the desktop process. No system service, autostart or remote calls.
#[cfg(not(feature = "ui-qa"))]
fn start_reminders(app: tauri::AppHandle) {
    use tauri::Manager;
    let handle = app.clone();
    let _ = app.notification().on_action(move |_| {
        resident::show(&handle);
    });
    let notifications_enabled = app.state::<Database>().notifications_enabled();
    std::thread::spawn(move || loop {
        if notifications_enabled && matches!(app.state::<Database>().reserve_alerts(), Ok(1..)) {
            // Never display health data or arbitrary agent text on a lock screen.
            let _ = app
                .notification()
                .builder()
                .title("BodyLedger")
                .body("你有一条待确认的日常提醒，打开应用查看。")
                .show();
            if let Some(w) = app.get_webview_window("main") {
                if !w.is_focused().unwrap_or(true) {
                    let _ = w.request_user_attention(Some(tauri::UserAttentionType::Informational));
                }
            }
        }
        for _ in 0..10 {
            std::thread::sleep(std::time::Duration::from_secs(2));
            resident::sync(&app);
        }
    });
}

#[tauri::command]
async fn ledger(
    db: tauri::State<'_, Database>,
    action: String,
    payload: Value,
) -> Result<Value, String> {
    let db = db.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        db.call(&action, payload, "desktop")
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}
fn main() {
    let ctx = tauri::generate_context!();
    #[cfg(feature = "ui-qa")]
    let ctx = {
        let mut ctx = ctx;
        let data = std::env::var_os("BODYLEDGER_DATA_DIR").expect("测试必须指定独立空目录");
        let root = std::path::Path::new(&data);
        assert!(root.is_absolute() && root.read_dir().unwrap().next().is_none());
        ctx.config_mut().app.windows[0].visible = false;
        if std::env::var_os("BODYLEDGER_QA_COMPACT").is_some() {
            ctx.config_mut().app.windows[0].width = 1000.;
            ctx.config_mut().app.windows[0].height = 680.;
        }
        ctx
    };
    let db = Database::local().expect("无法打开 BodyLedger 数据库");
    let builder = tauri::Builder::default();
    // Debug builds and alternate data directories must never activate a real window.
    #[cfg(not(feature = "ui-qa"))]
    let builder = if !cfg!(debug_assertions) && std::env::var_os("BODYLEDGER_DATA_DIR").is_none() {
        builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
            resident::show(app)
        }))
    } else {
        builder
    };
    #[cfg(not(feature = "ui-qa"))]
    let builder = builder
        .manage(resident::Preference::default())
        .on_window_event(resident::window_event);
    let builder = builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .manage(db)
        .invoke_handler(tauri::generate_handler![
            ledger,
            agent::agent_connection,
            bodyledger::sync::sync_ledger
        ]);
    #[cfg(feature = "ui-qa")]
    let builder = qa::install(builder);
    #[cfg(not(feature = "ui-qa"))]
    let builder = builder.setup(|app| {
        use tauri::{LogicalSize, Manager};
        // Publish the running instance only. A missing sidecar never blocks manual use.
        let _ = agent::prepare(&app.state::<Database>());
        resident::load(app.handle());
        start_reminders(app.handle().clone());
        if let Some(w) = app.get_webview_window("main") {
            if let Some(m) = w.current_monitor()? {
                let size = m.work_area().size.to_logical::<f64>(m.scale_factor());
                if size.width < 1360. || size.height < 950. {
                    w.set_size(LogicalSize::new(
                        (size.width - 36.).clamp(1000., 1330.),
                        (size.height - 65.).clamp(680., 880.),
                    ))?;
                    w.center()?;
                }
            }
        }
        Ok(())
    });
    builder.run(ctx).expect("BodyLedger 启动失败");
}
