//! Neither SQLite backups nor sync messages contain device credentials.
#[cfg(windows)]
use crate::Database;
use tauri::AppHandle;

#[cfg(windows)]
fn protect(bytes: &[u8], seal: bool) -> Result<Vec<u8>, String> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // Windows DPAPI, current interactive user only. No extra process or key file.
    unsafe {
        let ok = if seal {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 || output.pbData.is_null() {
            return Err("无法访问本机凭据，请使用原 Windows 账户或重新配对".into());
        }
        let result = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(result)
    }
}
#[cfg(windows)]
fn secret_path(db: &Database, name: &str) -> Result<std::path::PathBuf, String> {
    if !matches!(name, "sync" | "deepseek") {
        return Err("未知凭据".into());
    }
    Ok(db.path.with_file_name(format!("device-{name}.dpapi")))
}
#[cfg(windows)]
pub fn get_local(db: &Database, name: &str) -> Result<Option<String>, String> {
    match std::fs::read(secret_path(db, name)?) {
        Ok(bytes) => String::from_utf8(protect(&bytes, false)?)
            .map(Some)
            .map_err(|_| "无效凭据".to_owned()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err("无法读取本机凭据".into()),
    }
}
#[cfg(windows)]
pub fn set_local(db: &Database, name: &str, value: Option<&str>) -> Result<(), String> {
    let dest = secret_path(db, name)?;
    if let Some(v) = value {
        let tmp = dest.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
        std::fs::write(&tmp, protect(v.as_bytes(), true)?)
            .and_then(|_| std::fs::rename(&tmp, dest))
            .map_err(|_| "无法保存本机凭据".to_owned())
    } else {
        match std::fs::remove_file(dest) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err("无法清除本机凭据".into()),
            _ => Ok(()),
        }
    }
}
pub fn get(app: &AppHandle, name: &str) -> Result<Option<String>, String> {
    #[cfg(windows)]
    {
        use tauri::Manager;
        get_local(&app.state::<Database>(), name)
    }
    #[cfg(target_os = "android")]
    {
        let result =
            crate::mobile::native(app, "secret", serde_json::json!({"op":"get","name":name}))?;
        Ok(result["value"].as_str().map(str::to_owned))
    }
}
pub fn set(app: &AppHandle, name: &str, value: Option<&str>) -> Result<(), String> {
    #[cfg(windows)]
    {
        use tauri::Manager;
        set_local(&app.state::<Database>(), name, value)
    }
    #[cfg(target_os = "android")]
    {
        crate::mobile::native(
            app,
            "secret",
            serde_json::json!({"op":"set","name":name,"value":value}),
        )?;
        Ok(())
    }
}

#[cfg(all(test, windows))]
#[test]
fn credentials_are_local_and_protected() {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::new(dir.path().join("ledger.sqlite3")).unwrap();
    assert!(get_local(&db, "sync").unwrap().is_none());
    set_local(&db, "sync", Some("only-a-qa-fixture")).unwrap();
    assert_eq!(
        get_local(&db, "sync").unwrap().as_deref(),
        Some("only-a-qa-fixture")
    );
    assert!(!std::fs::read(secret_path(&db, "sync").unwrap())
        .unwrap()
        .windows(7)
        .any(|s| s == b"only-a-"));
    set_local(&db, "sync", None).unwrap();
    assert!(get_local(&db, "sync").unwrap().is_none());
}
