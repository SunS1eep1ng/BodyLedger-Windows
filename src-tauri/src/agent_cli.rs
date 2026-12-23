//! One-shot bridge for local clients without an MCP host. No SQL, HTTP or
//! arbitrary file arguments. Route through the same typed MCP handlers.
use super::*;
#[cfg(not(target_os = "android"))]
use std::io::{self, Read};

#[cfg(not(target_os = "android"))]
const HELP: &str = "BodyLedger · 默认以 MCP stdio 运行。命令行用法
bodyledger-mcp [--read-only | --daily | --full] [--expect 账本标识] [操作]
默认 daily。完整管理必须先获得用户授权，再用 --full --expect 账本标识。
  --status          核对版本、权限、本机日期和饮食日，不返回健康记录
  --tools           列出当前开放的工具
  --schema 工具名   查看一项工具的参数
  --call 工具名     从标准输入读取一个 UTF-8 JSON 对象，成功输出 JSON，失败写 stderr 并返回非零退出码
先查 food_search，再用 meal_preview 试算。只记录明确已吃的餐食。相同操作重试请保留 requestId。";

#[cfg(not(target_os = "android"))]
pub(super) fn describe(router: &ToolRouter<Ledger>, args: &[String]) -> Res<bool> {
    match args {
        [] => return Ok(false),
        [flag] if flag == "--help" || flag == "-h" => println!("{HELP}"),
        [flag] if flag == "--tools" => {
            let tools:Vec<_>=router.list_all().into_iter().map(|t|json!({"name":t.name,"description":t.description,"readOnly":t.annotations.and_then(|a|a.read_only_hint)})).collect();
            println!("{}", json!({"tools":tools}));
        }
        [flag, name] if flag == "--schema" => {
            let tool = router
                .list_all()
                .into_iter()
                .find(|t| t.name == *name)
                .ok_or("没有此工具或当前为只读模式")?;
            println!("{}", serde_json::to_string(&tool)?);
        }
        [flag] if flag == "--status" => return Ok(false),
        [flag, name] if flag == "--call" && router.has_route(name) => return Ok(false),
        [flag, _] if flag == "--call" => return Err("没有此工具或当前为只读模式".into()),
        _ => return Err(HELP.into()),
    }
    Ok(true)
}

#[cfg(not(target_os = "android"))]
pub(super) async fn invoke(server: &Ledger, args: &[String]) -> Res<()> {
    let (name, params) = if args[0] == "--status" {
        ("ledger_status", json!({}))
    } else {
        let mut raw = String::new();
        const LIMIT: u64 = 64 * 1024 * 1024;
        io::stdin().take(LIMIT + 1).read_to_string(&mut raw)?;
        if raw.len() > LIMIT as usize {
            return Err("输入超过 64 MiB".into());
        }
        let params: Value = serde_json::from_str(raw.trim_start_matches('\u{feff}'))?;
        if !params.is_object() {
            return Err("请输入 JSON 对象，无参数时使用 {}".into());
        }
        (args[1].as_str(), params)
    };
    let value = dispatch(server, name, params).await?;
    println!("{value}");
    Ok(())
}

pub(super) async fn dispatch(server: &Ledger, name: &str, params: Value) -> Res<Value> {
    if !server.tool_router.has_route(name) {
        return Err("工具不可用".into());
    }
    macro_rules! dispatch {
        ($($method:ident),*) => {
            match name {
                "ledger_status" if params==json!({})=>server.ledger_status().await,
                "reminders_due" if params==json!({})=>server.reminders_due().await,
                $(stringify!($method)=>server.$method(Parameters(serde_json::from_value(params)?)).await,)*
                _=>return Err("未知工具或多余参数，请用 --schema 核对".into())
            }
        };
    }
    let response = dispatch!(
        record_query,
        operation_history,
        integrity_check,
        batch_preview,
        batch_commit,
        import_preview,
        import_validate,
        import_resolve_conflicts,
        import_commit,
        import_history,
        import_status,
        import_undo,
        backup_create,
        backup_list,
        backup_restore,
        export_data,
        photo_get,
        local_reminders_due,
        local_reminder_reply,
        desktop_preferences,
        desktop_update,
        sync_now,
        check_in,
        reminder_reply,
        food_search,
        records,
        day_summary,
        stats,
        meal_preview,
        meal_save,
        food_save,
        daily_save,
        measure_save
    );
    let value = response.structured_content.ok_or("无结构化结果")?;
    if response.is_error == Some(true) {
        return Err(value["error"]
            .as_str()
            .unwrap_or("工具调用失败")
            .to_owned()
            .into());
    }
    Ok(value)
}
