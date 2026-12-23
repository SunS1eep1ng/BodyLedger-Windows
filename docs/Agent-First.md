# BodyLedger 0.5.0 · 完整管理与能力对照

桌面、MCP 和 CLI 共用本机账本、业务校验、营养计算和事务。客户端只调用官方工具。MCP 与 CLI 不监听端口。Windows 仅在用户开启本机中转后才监听选定地址。无需启动桌面、操作文件选择器或读写数据库。

0.5.0 新增 [设备同步](同步.md)。所有模式的 `ledger_status` 会给出同步状态，完整管理模式的 `sync_now {}` 可以对已配对账本立即对账。Windows 上由用户设置本机中转和配对。本仓库只发布 Windows 客户端。

## 首次连接

在发布目录打开 PowerShell。以下命令核对版本、模式、目录标识和饮食日。默认指向当前 Windows 用户的正式账本，空目录会初始化空账本。测试须在启动任一客户端前将 BODYLEDGER_DATA_DIR 设置为新的隔离目录。

```powershell
$OutputEncoding = [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$exe = (Resolve-Path -LiteralPath '.\bodyledger-mcp.exe').Path
$status = & $exe --read-only --status | ConvertFrom-Json
if ($LASTEXITCODE -ne 0 -or $status.ledgerId -notmatch '^[a-f0-9]{16}$') { throw '请核对账本' }
$status
```

| 用户授予的权限 | 进程参数，按所示顺序传递 | 可用工具 |
|---|---|---|
| 只读 | `--read-only --expect <ledgerId>` | 8 项，查询、试算、查缺口 |
| 日常记录 | `--daily --expect <ledgerId>` | 13 项，另含餐食、食品、测量、日常保存及 Agent 提醒响应。兼容旧配置，省略模式参数仍为日常 |
| 完整管理 | `--full --expect <ledgerId>` | 35 项，含下表全部业务操作。必须指定已存在的账本标识 |

用户授权后将上方程序的绝对路径作为 MCP stdio 的 command，按权限填 args 数组，如 `["--full","--expect","这里填已核对的16位标识"]`。注册到 Codex 的命令为 `codex mcp add bodyledger -- $exe --full --expect $status.ledgerId`。只在用户要求配置时执行，已有同名连接先核对原配置。其他客户端也可直接运行 CLI。已配置只读时禁止绕过。目录标识用于防止连错账本，无法限制拥有同一 Windows 账户命令执行权的人。严格隔离应在客户端限制文件和命令权限。健康数据、本地备份和审计历史需妥善保管。

## GUI、MCP 与 CLI 业务对照

CLI 列中的工具均用 `--call 工具名`，输入是 UTF-8 JSON 对象。完整管理比日常模式多开放 22 项。批量操作统一传给 batch_preview 和 batch_commit。字段见[数据模型](contract.md)，日常工具详见[MCP 使用说明](MCP.md)。

| GUI 操作 | MCP 工具与参数 | CLI 工具 |
|---|---|---|
| Agent 接入、账本身份与权限 | ledger_status、tools/list | --status、--tools、--schema 工具名 |
| 已配对设备状态与立即同步 | ledger_status、sync_now | --status、sync_now |
| 今日概览、余量、周预算、趋势 | day_summary、stats（可传 metric、method）、records | day_summary、stats、records |
| 搜索、最近、收藏、归档、批量查询 | food_search 按 tab、query、offset、limit 筛选，record_query 按 kind、ids 查询 | food_search、record_query |
| 新建或改食物、品牌、别名、条码、包装、标签、换算、估算上下限与来源 | food_save，或批量 save food，favorite、archived、image | food_save、batch_preview、batch_commit |
| 食物去重与合并 | integrity_check、mergeFoods | integrity_check、batch_preview、batch_commit |
| 单餐或多餐试算、复制、临时食物、历史补录 | meal_preview、meal_save，批量 save meal | meal_preview、meal_save、batch_preview、batch_commit |
| 单行更正、移动、合并、拆分与保留快照 | item、move、mergeMeals、split | batch_preview、batch_commit |
| 体重及修正区间、晨重均值开关、体脂及围度 | measure_save，批量 save measure | measure_save、batch_preview、batch_commit |
| 步数、夜睡、补觉、力量、有氧、疲劳、饥饿、恢复、饮食完整性 | daily_save，批量 save daily | daily_save、batch_preview、batch_commit |
| 照片与食品图片 | photo_get，批量 save photo 或 food，传 imagePath 或 image | photo_get、batch_preview、batch_commit |
| 档案、背景、起点、限制、长期规则及偏好 | record_query、save profile | record_query、batch_preview、batch_commit |
| 阶段目标、生效日期、蛋白与脂肪范围、周预算及聚餐规则 | record_query、save target | record_query、batch_preview、batch_commit |
| 删除、恢复、撤销、历史及已删除记录 | operation_history、record_query，delete、restore、undo | operation_history、record_query、batch_preview、batch_commit |
| 完整性、疑似重复、修复预览 | integrity_check、recalculate | integrity_check、batch_preview、batch_commit |
| 导入与补记、逐行争议处理 | import_preview、import_validate、import_resolve_conflicts、import_commit | import_preview、import_validate、import_resolve_conflicts、import_commit |
| 批次状态、明细及回退 | import_history、import_status、import_undo | import_history、import_status、import_undo |
| 备份、列出、恢复、导出 | backup_create、backup_list、backup_restore、export_data | backup_create、backup_list、backup_restore、export_data |
| 提醒配置与删除 | record_query、save / delete reminder | record_query、batch_preview、batch_commit |
| 查缺口、按记录生成建议、外部任务回执 | check_in、reminders_due、reminder_reply | check_in、reminders_due、reminder_reply |
| 本机待办、稍后提醒及跳过 | local_reminders_due、local_reminder_reply | local_reminders_due、local_reminder_reply |
| 关窗后驻留、固定测试通知 | desktop_preferences、desktop_update | desktop_preferences、desktop_update |

窗口布局、授予客户端权限、安装或移除技能由用户管理。工具不控制系统窗口、不执行任意脚本、不注册系统定时任务。用户选定的调度器可在桌面关闭时启动客户端，先调用 check_in 或 reminders_due 再决定是否通知。未实际送达不得传 delivered。提醒不自动记摄入。

## 与桌面同步的查询和设置

- `food_search` 的 tab 取 all、recent、favorite、custom 或 archived。归档查询要求完整权限。query 传空字符串可按分类列出，空格分隔的多个关键词须全部命中，支持名称、品牌、别名、口味、条码、编号、状态和包装。offset 从 0 开始，每页最多 200 项。
- `stats` 示例 `{"start":"2024-05-01","end":"2024-05-31","metric":"weight"}`。带 metric 时支持 3660 天，返回 points、observed 及 summary。每个有数据的序列含 count、total、mean、first、last、change。体重给出 morningDays，只有连续 7 天都有有效晨重才给 average。日概览同样返回 morningDays 和 morningAverage。
- metric 取 weight、bodyFat、waist、chest、kcal、booked、protein、steps、training、trainingMinutes、restHr、sleep、fatigue。bodyFat 可从 methods 选择 method，同一曲线只用同一种来源。booked 按完整的周日至周六合计已记餐食，kcal 与 protein 仅统计标为已记全的饮食日。缺测值留空。
- `desktop_preferences` 返回 tray、version、notificationsSuppressed。将其 version、confirmed=true 和新 requestId 传给 `desktop_update`，同时提供 tray 布尔值或 testNotification=true，二选一。关闭驻留时会先显示隐藏的窗口。测试通知仅用固定文案，simulated 代表隔离模拟，requested 代表已请求 Windows 发送，均不能作为已显示的证据。
- 照片示例 `{"operations":[{"action":"save","kind":"photo","value":{"date":"2024-05-01","pose":"正面","imagePath":"D:\\图片\\正面.jpg"}}]}`。同样适用 food。授权路径仅接受本机 JPEG、PNG、WebP，文件最大 30 MiB，最多 6400 万像素。按方向旋转后压缩为 JPEG，删除元数据，不保存原路径。预检与提交之间更换文件会使凭证失效。

## 从预检到核对

在已核对且用户允许完整管理的 PowerShell 会话中运行。示例只预检。把路径改成获准读取的两份旧版档案，或使用下方结构化输入。

```powershell
$base = @('--full','--expect',$status.ledgerId)
function Invoke-BodyLedgerTool([string]$Tool, [hashtable]$Payload) {
  $out = $Payload | ConvertTo-Json -Depth 60 -Compress | & $exe @base --call $Tool
  if ($LASTEXITCODE -ne 0) { throw "BodyLedger $Tool 调用失败，检查错误 JSON" }
  $out | ConvertFrom-Json
}
$source = @{format='markdown'; log='D:\旧档案\减脂与体成分追踪.md'; library='D:\旧档案\食物库.md'}
$plan = Invoke-BodyLedgerTool import_preview $source
$plan.report
$plan.changes | Where-Object action -eq conflict
```

- Markdown 适用旧版两份档案结构，支持 log 和 library 路径，或同时传 logText、libraryText 原文。迁移基线、个人背景、训练和饮食习惯、长期规则、目标、明细与汇总。基线默认不计入晨重均值。无明确证据的字段保留未知。
- JSON 和 CSV 用 format=json 或 csv 加 path 或 text。JSON 接受数组或带 records 的对象。CSV 首行用 kind,date,weight 等模型字段。items 与 days 用 JSON 单元格，软件导出文件以 details_json 保留完整对象。
- 结构化输入可直接用 `{"format":"records","records":[{"kind":"measure","date":"2024-01-20","weight":72.3,"morning":true,"include":true}]}`。同批食物给来源 id，餐食 items 引用该 foodId。每餐全用历史快照或全用食品引用。历史快照行保留原营养，按行重新合计。只提供引用时按当前食品计算。
- 每批 1 至 20000 条。路径必须是本地绝对路径并匹配扩展名，单文件最多 32 MB，CLI 标准输入最多 64 MiB。外部 MCP 宿主可能有更小的消息限制，长档案优先传路径。
- import_validate、import_resolve_conflicts 与预检使用相同输入和算法。默认 strategy=safe 自动跳过重复及同日同值称重，保留原称重设置，补互补字段。missing 和 keep 只新增。merge 在冲突时只补空缺。可追加 `"resolutions":[{"index":3,"action":"keep"},{"index":7,"action":"overwrite"}]`，index 为 changes 标注的零基来源行号。多个候选用 id 指定。逐项 merge 仅补空缺，overwrite 用来源行替换整条，duplicate 允许另录食物、餐次、测量或提醒。修改选择后重新预检。
- 同日只允许一条 include=true 的晨重。同批互补的日常记录可合并。合并若会改写已有营养值，先保留或明确覆盖。已手动删除的来源和引用这些食品的餐次会给出原因，确需恢复时先查询回收站，通过 restore 恢复后重做预检。
- 先看 canCommit、warnings、missing、unrecognized、conflicts、changes 和 nutrition。change 为预计相对当前的变动，difference 为预计合计减原档案汇总，无原表对照时为 null。0 表示一致，未知不当成零。重复且没有变更可直接结束。

用户已经委托导入且核对完预检时，用同一输入提交。正常流程无需桌面点击。

```powershell
if (-not $plan.canCommit) { throw '请先处理预检报告' }
if ($plan.report.added + $plan.report.updated -gt 0) {
  $request = $source + @{batch=$plan.batch;version=$plan.version;confirmed=$true;requestId=[guid]::NewGuid().ToString()}
  $done = Invoke-BodyLedgerTool import_commit $request
  $done.backup
  Invoke-BodyLedgerTool import_status @{batch=$done.batch}
  foreach ($d in $plan.report.nutrition) {
    $actual = Invoke-BodyLedgerTool day_summary @{date=$d.date}
    foreach ($field in 'kcal','protein','fat','carbs') {
      if ($d.after.$field -ne $actual.total.$field) { throw "导入后合计不符 $($d.date) $field" }
    }
  }
  Invoke-BodyLedgerTool integrity_check @{}
}
```

## 管理、回退与错误处理

- 单条更正和批量编辑前，把 records、food_search 或 record_query 返回的 version 与原记录一起保存。把它作为 *_save 或 batch_preview 的外层 version。账本恢复过备份后，更正已有记录时必须提供此版本，防止旧表单碰巧遇到同一修订号。版本过期应重新查询并核对内容。
- record_query 可传 kind、id、ids、date、start、end、query、deleted、offset、limit，默认 50，最多 500。deleted=true 单独查回收站。完整照片内容只由 photo_get 按 id 返回。operation_history 默认 40 条。import_history 包括导入和批量变更，import_status 传 batch 查成员 id 和提交 rev。
- 例 `{"operations":[{"action":"save","kind":"profile","value":{"name":"我","preferences":"清淡"}},{"action":"save","kind":"target","value":{"date":"2025-01-05","phase":"维持","kcal":2100,"weekly":14700,"protein":140,"pMin":130,"pMax":150,"fat":70,"fMin":60,"fMax":80,"carbs":227.5,"flexMeals":1,"rules":"聚餐计入本周预算"}}]}`。仅在档案和该日期目标不存在时新增。更正先取 id、rev 放入 value，除整餐外默认局部合并，replace=true 整条替换。flexMeals 和 rules 是供用户及 Agent 参考的执行约定，摄入始终计入预算。
- 先 batch_preview，再将完全相同的 operations 加 batch、version、confirmed=true、新 requestId 交给 batch_commit。一次 1 至 1000 项，同一记录每批只变更一次。预览分配的新增 ID 为临时值，以提交结果为准。未来餐次只能试算。
- delete 传 kind 和 value 内的 id、rev。restore 或 undo 用顶层 id、rev。item 传顶层 id、rev、index、value，删除一行传 remove=true。move 传 date，split 传 indices 和可选 date。两者均可指定 time（HH:mm），省略时沿用原时间。mergeMeals 或 mergeFoods 用 id、rev 标记保留记录，另传 other 对象含 id、rev。合并食品改变引用，不重算旧餐。修复时先检查 integrity_check.repairPreview，再以此作为 operations 预览。
- import_undo 传 batch、最新 ledger_status.revision 作为 version、confirmed=true、requestId。只回退此批次，保留无关后续记录。批次成员已更改或新增食品被批次外餐次引用时拒绝回退。组合操作优先整批回退。
- 批量提交默认先建立完整本地副本，显式 autoBackup=false 才关闭。backup_create 可不传 path 或提供新的 .sqlite3、.backup 路径。backup_list 列出仍在的已登记和自动副本。backup_restore 使用可信 path、最新 revision 作为 version、confirmed=true、requestId。恢复替换账本中的历史与照片，另存恢复前安全副本。export_data 使用新的 .json 或 .csv 路径，只含当前可移植业务记录，不包含图片、提醒响应及操作历史。
- 参数发现用 tools/list 或 `--schema 工具名`。成功读 MCP structuredContent 或 CLI stdout。失败读 isError 或非零退出码和 stderr JSON 的 code、reason、recovery。INVALID_INPUT 查字段，PERMISSION_DENIED 和 LEDGER_MISMATCH 停止，STALE_VERSION 重新查询和预检，DUPLICATE、CONFLICT、NOT_FOUND 核对实际记录，CONFIRMATION_REQUIRED 检查凭证，FILE_ERROR 核对文件，BUSY 稍后重试。已提交的同一请求重试时保持 requestId 和全部参数不变，REQUEST_CONFLICT 表示编号已用于其他内容。不要把软件版本 version 当作 ledger_status.revision。
