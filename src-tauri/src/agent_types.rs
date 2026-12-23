//! Management schemas. The CLI and MCP use the very same request types.
use super::*;

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Resolution {
    /// changes 中的来源零基行号。
    index: usize,
    /// keep 保留，merge 只补空缺，overwrite 覆盖该行，duplicate 明确另录一条。
    action: String,
    /// 存在多个候选时明确指定目标。
    id: Option<String>,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportInput {
    /// markdown 用 log 和 library 绝对路径，或 logText 和 libraryText 原文。json、csv 用 path 或 text。records 直接传记录数组。
    format: String,
    log: Option<String>,
    library: Option<String>,
    log_text: Option<String>,
    library_text: Option<String>,
    path: Option<String>,
    text: Option<String>,
    /// 每行是含 kind 的对象。meal.items 指向现有 foodId 或同批食物的来源 id。历史饮食可传 time（HH:mm），省略则保留未知。
    /// food、measure、daily、meal 的业务字段参见对应 *_save 的 value。profile、target、reminder 参见 batch_preview.operations.value。
    records: Option<Vec<serde_json::Map<String, Value>>>,
    /// safe 自动去重、补空缺并标出冲突，missing 或 keep 仅新增，merge 保留已有非空值。
    strategy: Option<String>,
    resolutions: Option<Vec<Resolution>>,
    /// 提交时必填最新预检 batch 和 version，以及 confirmed=true 和 requestId。
    batch: Option<String>,
    version: Option<String>,
    confirmed: Option<bool>,
    request_id: Option<String>,
    auto_backup: Option<bool>,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Reference {
    id: String,
    rev: u64,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Operation {
    /// save、delete 用 kind 和 value。undo、restore、item、move、split、mergeMeals、mergeFoods、recalculate 用顶层 id、rev。
    action: String,
    /// food、measure、daily、meal、target、profile、photo、reminder。
    kind: Option<String>,
    /// 新增或更正使用业务对象，更正必传 id、rev。meal 要整餐，其他默认局部合并。delete 只需 id、rev。item 可改 qty、unit、note 或换 foodId。
    /// food、measure、daily、meal 的新增字段见同名 *_save.value。food 还可传 archived、image（data URI）、clearImage。
    /// profile 必填 name。可选 sex、birthYear、height、background、baseline、preferences、rules、limits、diet、training、note。
    /// target 需 date、phase、kcal、protein、pMin、pMax、fat、fMin、fMax、carbs、weekly，可选 flexMeals(0–7)、rules。
    /// reminder 需 topic(weight/meal/advice/review/steps)、clock(HH:mm)、days(1至7的数组)、enabled、delivery(local/agent)。饮食提醒按时间核对，无需 meal。
    /// photo 需 date、image（JPEG/PNG/WebP data URI），可选 pose、note。photo 和 food 还可用 imagePath 指定用户授权的本地 JPEG、PNG 或 WebP 文件绝对路径代替 image，最多 30 MiB。
    value: Option<serde_json::Map<String, Value>>,
    replace: Option<bool>,
    id: Option<String>,
    rev: Option<u64>,
    /// item 指定原明细零基行号，删除该行加 remove=true。
    index: Option<usize>,
    remove: Option<bool>,
    /// split 拆出的零基行号，可选 date。move 传目标 date。
    indices: Option<Vec<usize>>,
    /// move、split 的目标时间 HH:mm，默认沿用原时间。
    time: Option<String>,
    name: Option<String>,
    date: Option<String>,
    /// 合并时保留 id 指定的记录，other 提供另一条的 id、rev。
    other: Option<Reference>,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Batch {
    operations: Vec<Operation>,
    /// 提交时使用预检返回的 version。恢复过备份后，预检已有记录的修改也须传 record_query.version。
    version: Option<String>,
    /// 提交时必填最新预检 batch、version、confirmed=true、requestId。
    batch: Option<String>,
    confirmed: Option<bool>,
    request_id: Option<String>,
    auto_backup: Option<bool>,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    kind: Option<String>,
    id: Option<String>,
    ids: Option<Vec<String>>,
    query: Option<String>,
    date: Option<String>,
    start: Option<String>,
    end: Option<String>,
    deleted: Option<bool>,
    limit: Option<u16>,
    offset: Option<u32>,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Page {
    limit: Option<u16>,
    offset: Option<u32>,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryQuery {
    batch: Option<String>,
    limit: Option<u16>,
    offset: Option<u32>,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Empty {}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BatchId {
    batch: String,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Rollback {
    batch: String,
    confirmed: bool,
    request_id: String,
    version: String,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackupInput {
    path: Option<String>,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LocalFile {
    path: String,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RestoreInput {
    path: String,
    confirmed: bool,
    request_id: String,
    version: String,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordId {
    id: String,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LocalReply {
    token: String,
    request_id: String,
    action: String,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DesktopUpdate {
    tray: Option<bool>,
    test_notification: Option<bool>,
    version: String,
    confirmed: bool,
    request_id: String,
}
