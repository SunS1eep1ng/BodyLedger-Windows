use crate::{secrets, Database};
use serde_json::{json, Value};
use tauri::{
    plugin::{Builder, PluginHandle},
    AppHandle, Manager, Wry,
};

struct Native(PluginHandle<Wry>);
pub(crate) fn native(app: &AppHandle, command: &str, payload: Value) -> Result<Value, String> {
    app.state::<Native>()
        .0
        .run_mobile_plugin(command, payload)
        .map_err(|e| e.to_string())
}
async fn device(app: AppHandle, command: &str, payload: Value) -> Result<Value, String> {
    let reply: Value = app
        .state::<Native>()
        .0
        .run_mobile_plugin_async(command, payload)
        .await
        .map_err(|e| e.to_string())?;
    Ok(reply["value"].clone())
}

#[tauri::command]
async fn pick_images(app: AppHandle, source: String) -> Result<Value, String> {
    if !matches!(source.as_str(), "camera" | "album") {
        return Err("图片来源无效".into());
    }
    device(app, "select", json!({"action":source})).await
}
#[tauri::command]
async fn device_action(app: AppHandle, action: String, value: String) -> Result<Value, String> {
    let method = match action.as_str() {
        "shared" | "pick" | "prepare" | "finish" | "background" => "select",
        "request" | "settings" | "status" | "test" | "enable" | "disable" => "notifications",
        _ => return Err("未知设备操作".into()),
    };
    device(app, method, json!({"action":action,"value":value})).await
}
#[tauri::command]
async fn secret_has(app: AppHandle, name: String) -> Result<bool, String> {
    if name != "deepseek" {
        return Err("未知设置".into());
    }
    tauri::async_runtime::spawn_blocking(move || secrets::get(&app, &name).map(|v| v.is_some()))
        .await
        .map_err(|_| "读取密钥失败".to_owned())?
}
#[tauri::command]
async fn secret_set(app: AppHandle, name: String, value: String) -> Result<(), String> {
    if name != "deepseek" || value.len() > 512 || value.contains(['\r', '\n']) {
        return Err("请检查密钥".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        secrets::set(
            &app,
            &name,
            (!value.trim().is_empty()).then_some(value.trim()),
        )
    })
    .await
    .map_err(|_| "保存密钥失败".to_owned())?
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

// A scheduled alarm must use the same diary day, gap and deduplication rules
// even after Android reclaimed the WebView. Never initialise a second ledger.
#[no_mangle]
pub extern "system" fn Java_app_bodyledger_mobile_ReminderReceiver_reserve(
    mut env: jni::JNIEnv,
    _receiver: jni::objects::JObject,
    path: jni::objects::JString,
) -> jni::sys::jboolean {
    let Ok(dir) = env.get_string(&path) else {
        return 0;
    };
    let path = std::path::PathBuf::from(String::from(dir)).join("ledger.sqlite3");
    if !path.is_file() {
        return 0;
    }
    Database { path }.reserve_alerts().is_ok_and(|n| n > 0) as u8
}

#[tauri::mobile_entry_point]
pub fn run() {
    let plugin = Builder::<Wry>::new("device")
        .setup(|app, api| {
            app.manage(Native(api.register_android_plugin(
                "app.bodyledger.mobile",
                "DevicePlugin",
            )?));
            Ok(())
        })
        .build();
    tauri::Builder::default()
        .plugin(plugin)
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let dir = app.path().app_data_dir()?.join("files");
            std::fs::create_dir_all(&dir)?;
            app.manage(Database::new(dir.join("ledger.sqlite3")).map_err(|e| e.to_string())?);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            ledger,
            crate::tools::agent_tools,
            crate::tools::agent_call,
            crate::assistant::assistant_model,
            secret_set,
            secret_has,
            pick_images,
            device_action,
            crate::sync::sync_ledger
        ])
        .run(tauri::generate_context!())
        .expect("BodyLedger 启动失败");
}
