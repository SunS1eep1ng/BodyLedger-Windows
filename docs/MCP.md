# 让本机 Agent 使用 BodyLedger

BodyLedger 的 MCP 进程通过标准输入输出与客户端通信，不监听端口。桌面端和 MCP 调用同一套 Rust 业务逻辑。客户端可以在界面关闭时查询和记账，退出客户端后无需保留后台服务。

**0.5.0 提供三档权限。** 只读开放 8 项，日常开放 13 项，完整管理开放 35 项。见[完整管理与能力对照](Agent-First.md)，包含无 GUI 接入、Markdown 和结构化导入、冲突处理、恢复和批量操作。

已配对时，`ledger_status` 会返回最近对账时间、队列与冲突数量。完整管理模式可调用 `sync_now`，输入空对象。遇到 `SYNC_FAILED` 时先告知用户手机数据可能还未到达。详见[同步说明](同步.md)。

## 接入客户端

优先从 **设置 → Agent 接入** 复制当前版本的配置。生成的配置使用 `--expect` 核对本地账本路径标识，若指向其他目录或原账本不存在会停止。该标识随目录变化，只用于防止连错位置，不能替代权限控制。恢复备份到同一位置时标识保持不变。

在支持 MCP stdio 的客户端中，将命令设置为 `bodyledger-mcp.exe` 的绝对路径。首次使用建议加 `--read-only`，确认连到正确的账本后再按需移除这个参数。只读模式仅开放八个工具，写入工具不可调用。

下面是 Codex 配置示例。将路径改为实际程序所在位置。

```toml
[mcp_servers.bodyledger]
command = 'C:\Apps\BodyLedger\bodyledger-mcp.exe'
args = ['--read-only']
```

使用 JSON 配置的客户端可以采用以下结构。

```json
{
  "mcpServers": {
    "bodyledger": {
      "command": "C:/Apps/BodyLedger/bodyledger-mcp.exe",
      "args": ["--read-only"]
    }
  }
}
```

Windows 正式版默认连接当前用户的 `%LOCALAPPDATA%\BodyLedger\ledger.sqlite3`，调试版默认连接 `%LOCALAPPDATA%\BodyLedger-Dev\ledger.sqlite3`。环境变量 `BODYLEDGER_DATA_DIR` 可指定独立的数据目录。请确保两个进程使用相同的版本与目录。

默认日常模式不提供原始导入文本、照片、档案、删除、归档、批量写入、目标或恢复操作。用户指定完整管理后可调用这些接口。**所选客户端及其模型供应商可能接收工具返回的记录和备注。** 仅向受信任的客户端开放账本，按需查询最短日期范围。只读模式仍能读取健康数据。给有本地文件权限的 Agent 配置 MCP，不会撤销它本来拥有的系统权限。

## 本地技能与命令行

Windows 正式版启动后在数据目录生成 `agent.json`，包含软件名、版本、Agent 程序绝对路径、SHA-256 和账本标识，不含健康记录。更换免安装目录时请完全退出并打开新版。文件校验只能识别程序和清单是否一致，不能替代可信来源或数字签名。

设置页可按需将 [BodyLedger 技能](../agent/bodyledger/SKILL.md) 安装到 `~/.agents/skills/bodyledger/SKILL.md`，可选择升级已识别的旧版原始技能并留存旧文件，不会覆盖自定义技能或修改 Codex 配置。客户端必须支持技能发现与本机命令。技能优先使用已配置的 MCP。没有 MCP 时按说明从本机清单找到命令行程序。调试版及指定了独立数据目录的程序不安装到真实技能目录。

命令行模式与 MCP 共用工具、参数、回执和权限。用 `--tools` 列出工具，`--schema 工具名` 取得输入规范。用 `--call 工具名` 从标准输入读一个 UTF-8 JSON 对象，调用成功输出 JSON，失败向标准错误输出错误并返回非零退出码。请不要把私人记录直接写入可留存的命令行参数。

```powershell
$OutputEncoding = [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$link = Get-Content -Encoding UTF8 -Raw -LiteralPath "$env:LOCALAPPDATA\BodyLedger\agent.json" | ConvertFrom-Json
$exe = $link.command
if ((Get-FileHash -LiteralPath $exe -ErrorAction Stop).Hash -ne $link.sha256) { throw '请核对连接信息' }
$base = @('--read-only', '--expect', $link.ledgerId)
& $exe @base --status
& $exe @base --schema meal_preview
@{query='水煮蛋'} | ConvertTo-Json -Compress | & $exe @base --call food_search
```

## 日常模式工具范围

所有日期使用 `YYYY-MM-DD`。记录归属日由调用者明确填写，跨午夜夜宵按用户指定的记账日处理，睡眠按醒来日记录。缺失值留空，明确没有训练才传 `false`。写入结果和查询结果位于 `structuredContent`，同时提供兼容旧客户端的 JSON 文本。

| 工具 | 参数 | 结果或用途 |
| --- | --- | --- |
| `ledger_status` | 空对象 | 软件版本、账本标识、只读状态、本地时钟、自然日 today 与饮食日 diaryDate。无健康记录 |
| `check_in` | `topic`，可选 `date`，旧规则可传 `meal` | 外部任务按自己的时间询问。读取记录缺口和必要的预算信息 |
| `reminders_due` | 空对象 | 只读取向 Agent 开放且到期的提醒，查询不会将提醒标记为已送达 |
| `reminder_reply` | `token`、`requestId`、`action`，可选 `message` | 向软件回传询问或确认已在外部送达，需写入权限 |
| `food_search` | `query`、可选 `tab`、`offset`、`limit` | 返回 `version`、`count`、`foods`。多个关键字用空格分隔。tab 取 all、recent、favorite、custom，完整管理可查 archived |
| `records` | `date` 或 `start` 和 `end`，可选 `kind`、`limit` | 查 `meal`、`measure`、`daily` 或 `target`，返回 `version`、`count`、`records` |
| `day_summary` | `date` | 返回日目标、合计、余量、本周预算、饮食完整性、建议、过去 7 天有效晨重天数 morningDays 和均值 morningAverage。若 `logged=false`，当天尚未记餐 |
| `stats` | `start`、`end`，可选 `metric`、`method` | 默认返回逐日数据、完整饮食日数和日均热量。传 metric 获取桌面图表的序列和汇总，method 仅用于体脂来源 |
| `meal_preview` | `value` | 只试算，返回 `meal` 和模拟后的 `after`。允许未来日期 |
| `food_save` | `value`、`requestId`、可选 `confirmed` | 保存一条食物。新建必填 `name`、`source`、`basis`、`unit`。只发包装资料时到此结束 |
| `meal_save` | `value`、`requestId`、可选 `confirmed` | 记录已经吃过的一餐，返回 `record` 与 `day` |
| `daily_save` | `value`、`requestId`、可选 `confirmed` | 同日一条。记录步数、训练、有氧、恢复、睡眠或饮食完整性 |
| `measure_save` | `value`、`requestId`、可选 `confirmed` | 每次测量一条，体重用 kg、围度用 cm、体脂率用百分数 |

日期范围含首尾，普通查询跨度最多一年。`stats` 带 metric 时最多 3660 天，详见[趋势与设置](Agent-First.md#与桌面同步的查询和设置)。检索默认返回前 30 项，最多 200 项。`count` 给出全部匹配数，若大于返回长度，可缩短时间窗口或增加检索关键词。

## 示例流程

1. 调用 `food_search` 查询品牌、名称及称重状态。遇到多个可能品牌或不清楚的可食重量时，先向用户核实。拿到的 `id` 和 `rev` 分别填入 `foodId` 和 `foodRev`。
2. 将下列示例中虚构的编号和日期替换为真实输入，调用 `meal_preview`。传入实际称重单位，不自行计算营养值。饮食记录无需 `name`。省略 `value.time` 时按保存时的本地时间记账，指定时间用 24 小时制，如 `"time":"12:35"`。批量导入没有时刻的历史记录时保留空值。

```json
{
  "value": {
    "date": "2025-06-12",
    "items": [
      {"foodId":"example-a","foodRev":1,"qty":120,"unit":"g"},
      {"foodId":"example-b","foodRev":3,"qty":150,"unit":"mL"}
    ]
  }
}
```

3. 核对逐项结果与总量。用户只要求试算时到此结束。若试算返回非空 `duplicateId`，已有同样的一餐。核实用户确实又吃了一份后才将这个编号填入 `value.repeatOf`。日常首次入账无需此字段。明确已经食用且信息充分时，复用试算的**输入**，在外层添加新的 `requestId` 后调用 `meal_save`。试算结果中的营养数值、快照等输出字段不能传回写入工具。

```json
{
  "requestId": "6bfa7cda-3a4c-474f-a9cb-a7d84c31ca63",
  "value": {
    "date": "2025-06-12",
    "items": [
      {"foodId":"example-a","foodRev":1,"qty":120,"unit":"g"},
      {"foodId":"example-b","foodRev":3,"qty":150,"unit":"mL"}
    ]
  }
}
```

4. 更正时，先用 `records` 或 `food_search` 取得记录的当前 `id` 和 `rev`。仅当用户明确要求更正时，在外层加 `confirmed: true`。饮食更正需传日期、保留的所有明细和备注。省略 `time` 沿用原时间。原行的 `index` 从 0 起算，匹配当时的食物快照。替换食物或增加新行时省略 `index`。以下示例仅减少第一项重量。

```json
{
  "requestId": "7d554dc0-3ed7-4c9d-92e9-2a79e815414c",
  "confirmed": true,
  "value": {
    "id": "example-meal",
    "rev": 1,
    "date": "2025-06-12",
    "items": [
      {"index":0,"foodId":"example-a","foodRev":1,"qty":100,"unit":"g"},
      {"index":1,"foodId":"example-b","foodRev":3,"qty":150,"unit":"mL"}
    ]
  }
}
```

## 从照片记账到每周复盘

### 新食品只拍一次标签

在已接入 BodyLedger 的识图会话中附上照片。包装正面用于辨认品牌、口味和净含量，营养成分表用于读取每份、每 100 g 或每 100 mL 的营养值。**上传到会话、保存食品、记录摄入是三个独立动作。** 识图由当前模型完成，记账只需要结构化数值。无需把原图存进账本，也无需为识别会话附件开通完整管理。

| 对 Agent 说 | Agent 应该做什么 |
| --- | --- |
| 「看看这个新品，先别保存。」 | 用 `food_search` 查同款，列出从标签读到的基准、能量和三大营养素。看不清的数字请用户补拍。 |
| 「帮我存进食物库，还没吃。」 | 日常权限下，确认没有同款后用 `food_save` 建档，保留品牌、口味、包装和原始单位。 |
| 「刚吃完一杯，150 克，帮我记上。」 | 取食品的 `id` 和 `rev`，按实际份量调用 `meal_preview`。输入明确且无重复时用 `meal_save` 写入，再用 `day_summary` 核对余量。 |
| 「只拍了餐盘，估一下，等我确认。」 | 先询问影响最大的未知量，如剩了多少米饭。用[临时食物](#模糊描述外食和图片)试算并展示范围与假设。用户接受估算且明确吃过后再记。 |

例如，某款酸奶每 100 g 标注 340 kJ、蛋白质 4 g、脂肪 3 g、碳水 9.5 g。下面是 `food_save` 的 `value`，调用时另加外层 `requestId`。

```json
{
  "name": "示例原味酸奶", "brand": "示例", "package": "150 g/杯",
  "source": "label", "basis": 100, "unit": "g", "kj": 340,
  "protein": 4, "fat": 3, "carbs": 9.5
}
```

一杯按 150 g 试算得到 **121.89 kcal、蛋白质 6 g、脂肪 4.5 g、碳水 14.25 g**。下次吃半杯就传 75 g。标签写 kJ 时保留 `kj`，由软件换算。注意区分整杯净含量和每 100 g 的标注基准。

### 让 Agent 每周自己取数

在支持定时任务且可以访问本机 MCP 的客户端设置每周日 09:00 运行。以下文字可以直接作为任务内容，使用只读权限即可。

> 每次运行都重新读取 BodyLedger。按周日到周六，回顾截至昨天的四个完整周。逐周列出饮食记全的天数、完整日平均热量和蛋白质、周末的七日平均晨重。告诉我哪些变化有数据支持，哪些还看不出来。结合新一周的预算，为周六聚餐留出空间，给一条工作日能执行的建议。下次对照实际记录复盘。不要写入记录或改目标。

1. 用 `ledger_status` 核对账本和日期。对已配对设备说明最近同步时间，涉及未同步的记录时标明局限。
2. 用 `day_summary` 读当天的 `goal`、`week.start`、`week.end`、`week.budget` 和 `week.left`。以本周开始的前一天为截止日，向前取 28 天。按七天拆成四段，`stats` 的 `start` 和 `end` 都包含当天。
3. 每周用 `stats` 读取 `completeDays` 和 `meanKcal`，再加 `metric: "protein"` 查询 `summary.protein.mean` 和有效天数 `summary.protein.count`。用 `metric: "weight"` 读取各周最后一天的 `values.average`。只有连续七天都有纳入均值的晨重时才有这个值。若计划还包括体脂，用 `metric: "bodyFat"` 并指定相同的测量来源 `method`。缺记不能算零，数据不足时先指出缺口。
4. 若希望下周对照上次的具体建议，让定时任务保留上期摘要或在同一会话复盘。账本可随时重新查询，会话里的建议不会自动成为营养目标。

临时想知道今天怎么吃，直接问「读取我今天和本周的剩余额度，按冰箱里现有的鸡蛋、牛奶和米饭试算两种搭配，先不要记账」。如果只想在可能漏记时收到消息，按下节设置 `check_in`。

## 定时询问

MCP 由客户端启动，实际定时执行由客户端或桌面程序负责。请选择下列方式之一。没有连接 Agent 时，用户仍可在设置里直接选择本机提醒。

1. **由 Agent 安排时间**。例如定时调用 `check_in`，参数为 `{"topic":"meal"}`。饮食记录和餐前建议默认核对同一饮食日前后两小时内的记录，直接查询以本地当前时间为准，定时规则以设定的提醒时间为准。只有 `shouldAsk=true` 时才问用户。可用类型为 `weight`、`meal`、`advice`、`review`、`steps`。省略日期会遵守凌晨 4 点的饮食日期边界。该方式支持只读权限，由客户端防止同一任务重复通知。
2. **由软件安排时间**。在设置中选择 Agent 优先。受信任的外部客户端每 10 分钟调用一次 `reminders_due`。列表为空时静默结束。出现事项时读取 `date`、`topic`、`meal`、`question`，以及适用时的 `nutrition` 和 `hint`。按需检索食品或试算，避免索取无关健康数据。用返回的 `token` 调用 `reminder_reply`，传 `action=publish` 和不超过 500 字的 `message`。应用将其作为纯文本展示。若已可靠地在外部对话送达，则改用 `action=delivered`，避免本机重复提示。请勿在未实际送达时报告成功。

Agent 处理窗口为到点后 20 分钟。已记餐、已完成相应记录、暂停规则或相关预算变化时，旧令牌可能失效。此时重新查询。令牌只用于该次响应，不能修改提醒配置。外部没有回执时，桌面程序在剩余时间内接手，提醒从原定时刻起一般有效 2 小时。用相同的请求 ID 重试即可恢复回执。已显示的建议若依据发生变化，会回到本机重新计算的提示。

## 模糊描述、外食和图片

先查个人食物库。品牌、份量、是否含骨及用油差异可能改变判断时，优先询问影响最大的一项。仅收到标签可以建档。联网查询只用食品信息。保留来源、单位、称重状态和主要不确定性。Agent 只能分析用户明确提供给它的图片，完整管理模式可按授权用 photo_get 读取照片。

下例使用合成数据，展示如何用临时食物调用 `meal_preview`。软件会按比例换算区间并使用中点，试算和实际记账都不会污染常用食物库。

```json
{
  "value": {
    "date": "2026-01-05",
    "items": [{
      "foodId": "temp-lunch-1", "qty": 120, "unit": "g",
      "temporary": {
        "name": "外食示例", "source": "estimate", "basis": 100, "unit": "g",
        "minKcal": 100, "maxKcal": 150, "protein": 9, "fat": 5, "carbs": 12,
        "note": "照片估算，按可食熟重，酱汁用量未知。"
      }
    }]
  }
}
```

预期热量为约 150 kcal，估算区间 120–180 kcal。用户明确吃过且接受相应假设后，才可用同一个 `value` 加新的 `requestId` 调用 `meal_save`。在图形界面也可以选择“自定义或临时食物”并勾选“仅用于这次餐食”。

## 重试和纠错

- 每次有 requestId 的独立写入使用新的 UUID 作为 `requestId`。调用超时或进程中断时，**使用相同请求编号和相同内容重试**，软件会返回第一次写入的回执。回执中的日汇总对应当时的状态，可另查 `day_summary` 获取最新数据。
- 同一编号配不同内容会被拒绝。版本过期时先重新查询，核对变化后再决定是否使用新的请求编号继续。不要在结果未知时生成新编号重发同一餐。
- 更正时建议始终带查询结果的账本 `version`，从备份恢复后的账本更正必须带上。先核对原始记录与 `rev`，再传 `confirmed=true`。同日最多一条 `include=true` 的晨重。食物、日常和测量更正只覆盖提交的非空字段。测量和日常需同时提供日期。删除或清空字段可用桌面端或完整管理模式的 batch_preview 和 batch_commit。
- `confirmed` 表示客户端已经获得明确更正指令。软件不校验对话原文，要求严格人工控制时请开启客户端的写入审批或只读模式。

## 开发验证

在工程根目录执行以下命令。测试脚本会在系统临时目录建立全新账本，用合成数据验证初始化、工具发现、试算、记账、更正、跨进程重试和权限边界，最后清理本次临时目录。

```powershell
cargo build --manifest-path src-tauri/Cargo.toml --bin bodyledger-mcp
node tests/management.mjs
node tests/mcp-smoke.mjs
node tests/agent-cli.mjs
```

也可以通过 `node tests/mcp-smoke.mjs "C:\Apps\BodyLedger\bodyledger-mcp.exe"` 验证特定构建。
