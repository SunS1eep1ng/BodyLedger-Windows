//! Publish local routing metadata only. No shell command or client config is executed.
use bodyledger::{Database, Res};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use uuid::Uuid;

const SKILL: &str = include_str!("../../agent/bodyledger/SKILL.md");

fn skill_path(db: &Database) -> Res<PathBuf> {
    let home = if cfg!(feature = "ui-qa") {
        db.path.with_file_name("qa-home")
    } else {
        dirs::home_dir().ok_or("未找到当前用户目录")?
    };
    Ok(home.join(".agents/skills/bodyledger/SKILL.md"))
}
fn skill_state(path: &Path) -> &'static str {
    match fs::read_to_string(path) {
        Ok(text) if text == SKILL => "installed",
        Ok(text)
            if matches!(
                format!(
                    "{:X}",
                    Sha256::digest(text.replace("\r\n", "\n").as_bytes())
                )
                .as_str(),
                "A91C294EB525FF58C2C2FBD4F5FF7130D18D487F465EF1D23C33FD951C697749"
                    | "5526EA1D8C4C6DEFE934ED43DC7D615BBF6EF05DFC1B430E1131C4B30AA03563"
                    | "DD23FB0E1037C9D8AD929B9F41CE67719E5AD843A110ED64164FB7C22835BDF3"
                    | "129FBFF7CDD82F6EF17C3EFD272296A10475B8AB96B231028B5E9BD65FDF5E4C"
            ) =>
        {
            "upgrade"
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => "absent",
        _ => "custom",
    }
}
fn set_skill(path: &Path, install: bool) -> Res<()> {
    if install {
        fs::create_dir_all(path.parent().ok_or("技能目录无效")?)?;
        if skill_state(path) == "upgrade" {
            let old = path.with_file_name(format!("SKILL-previous-{}.bak", Uuid::new_v4()));
            fs::rename(path, &old)?;
            if let Err(err) = set_skill(path, true) {
                if !path.exists() {
                    fs::rename(old, path)?;
                }
                return Err(err);
            }
            return Ok(());
        }
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?;
        f.write_all(SKILL.as_bytes())?;
        f.sync_all()?;
    } else {
        if skill_state(path) != "installed" {
            return Err("该技能已更改，请自行核对，未移除".into());
        }
        fs::remove_file(path)?;
    }
    Ok(())
}

fn publish(db: &Database, exe: &Path) -> Res<Value> {
    let dest = db.path.with_file_name("agent.json");
    let bytes = fs::read(exe)
        .map_err(|_| "请将 bodyledger-mcp.exe 与桌面程序放在同一目录，或重新安装完整版本。")?;
    let link = json!({"app":"BodyLedger","version":env!("CARGO_PKG_VERSION"),
        "command":exe,"sha256":format!("{:x}",Sha256::digest(&bytes)),
        "ledgerId":db.ledger_id()?});
    let contents = serde_json::to_vec_pretty(&link)?;
    if fs::read(&dest).ok().as_deref() != Some(contents.as_slice()) {
        let tmp = dest.with_file_name(format!("agent-{}.tmp", Uuid::new_v4()));
        fs::write(&tmp, &contents)?;
        if let Err(e) = fs::rename(&tmp, &dest) {
            let _ = fs::remove_file(&tmp);
            return Err(e.into());
        }
    }
    Ok(link)
}

pub fn prepare(db: &Database) -> Res<Value> {
    let mut link = publish(
        db,
        &std::env::current_exe()?.with_file_name("bodyledger-mcp.exe"),
    )?;
    // A test or alternate profile should never register the user's real skill.
    let isolated = std::env::var_os("BODYLEDGER_DATA_DIR").is_some() || cfg!(debug_assertions);
    if isolated {
        link["dir"] = json!(db.path.parent());
    }
    if isolated && !cfg!(feature = "ui-qa") {
        link["skill"] = json!("isolated");
    } else {
        link["skill"] = json!(skill_state(&skill_path(db)?));
    }
    Ok(link)
}

#[tauri::command]
pub async fn agent_connection(
    db: tauri::State<'_, Database>,
    install: Option<bool>,
) -> Result<Value, String> {
    let db = db.inner().clone();
    tauri::async_runtime::spawn_blocking(move || -> Res<Value> {
        let mut link = prepare(&db)?;
        if let Some(enable) = install {
            if link["skill"] == "isolated" {
                return Err("隔离账本不修改客户端技能".into());
            }
            let path = skill_path(&db)?;
            set_skill(&path, enable)?;
            link["skill"] = json!(skill_state(&path));
        }
        Ok(link)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn skill_never_overwrites_or_removes_other_content() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bodyledger/SKILL.md");
        set_skill(&path, true).unwrap();
        assert_eq!(skill_state(&path), "installed");
        set_skill(&path, false).unwrap();
        fs::write(&path, "personal").unwrap();
        assert!(set_skill(&path, true).is_err());
        assert!(set_skill(&path, false).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "personal");
    }
    #[test]
    fn no_health_data_or_database_path_in_discovery() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::new(dir.path().join("ledger.sqlite3")).unwrap();
        let exe = dir.path().join("bodyledger-mcp.exe");
        assert!(publish(&db, &exe).is_err());
        fs::write(&exe, "v1").unwrap();
        let first = publish(&db, &exe).unwrap();
        assert_eq!(first.as_object().unwrap().len(), 5);
        fs::write(&exe, "v2").unwrap();
        let link = publish(&db, &exe).unwrap();
        assert_eq!(link["ledgerId"], first["ledgerId"]);
        assert_ne!(link["sha256"], first["sha256"]);
        let saved = fs::read(dir.path().join("agent.json")).unwrap();
        assert_eq!(serde_json::from_slice::<Value>(&saved).unwrap(), link);
    }
}
