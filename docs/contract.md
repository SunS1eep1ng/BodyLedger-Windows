# 内部接口 v1

单机单用户，记录是扁平 JSON 对象。外层提供 id:string, rev:number, kind:food | meal | target | measure | daily | photo | profile | reminder | promptState，日期类记录均有 date:'YYYY-MM-DD'。字段用 camelCase。可选数值缺失为 null 或缺省，不能填零。能量 kcal，宏量 g，钠 mg。
- food: name, brand?, code?, alias?, flavor?, barcode?, package?, state?, source:'label'|'usda'|'measured'|'estimate', note?, unit:'g'|'mL'|'份'|'粒'|'个'|'袋', basis:number, kj?, kcal, protein, fat, carbs, fiber?, sugar?, saturated?, sodium?, totalCarbs?, minKcal?, maxKcal?, density? (g/mL), grams? (每个unit的克数，unit=g时代表每份克数), creatine? (每基准有效肌酸g), favorite?:boolean, archived?:boolean. 不完整项允许留空。
- meal: date, time?:'HH:mm'（新增默认本地保存时间，更正沿用，历史导入可空）, name?（兼容旧餐次）, note?, items:[{foodId,qty,unit,index? (修改时原行索引),foodRev?}], 输出每行含原输入和 food:完整快照, kcal, protein, fat, carbs, minKcal?, maxKcal?, creatine?, note?。meal 外层另加 kcal,protein,fat,carbs 合计。导入时用历史旧数，food内存当时的基础营养。旧餐更正用原行index复用历史快照，若份量未改保留历史数值。
- target: date, kcal,protein,fat,carbs,pMin,pMax,fMin,fMax,weekly,phase(阶段名),flexMeals?(每周 0–7 次),rules?(执行规则)。周日至周六，周中改目标，周预算以周日生效版本为准。
- daily(同日唯一): date, complete?:boolean(饮食已记全),steps?,training?:boolean|null,trainingMinutes?,cardio?:boolean|null,cardioName?,cardioMinutes?,resistance?,cardioHr?,restHr?,sleep?,nap?,fatigue?,hunger?,recovery?,note?
- measure: date,time?:'HH:mm',weight?,morning?:boolean,include?:boolean,low?,high? (修正体重下上界),waist?,chest?,arm?,thigh?,hip?,bodyFat?,fatLow?,fatHigh?,method?,note?
- photo: date, pose, note?, image:string (data URI，仅按需获取，不在普通列表返回内容)。
- profile: name, sex?, birthYear?, height?, baseline?, background?, training?, diet?, preferences?, limits?, rules?, note?
- 默认目标由 root 提供，id 'default', rev 0, date '1900-01-01'。种子食品 id 'usda-编号',code:'六位编号',rev 0。新增其他记录id由外层分配；导入条目使用稳定 'legacy-' 前缀 ID，rev 由外层提供。
## 提醒与询问 v2

- reminder 由桌面或完整管理客户端维护，topic 为 weight、meal、advice、review、steps，clock 为 HH:mm 本地时刻，days 为 ISO 星期编号数组（周一 1，周日 7）。meal 和 advice 默认核对同一饮食日提醒时间前后两小时的记录。双方都有旧餐次名时沿用名称匹配。delivery 取 local 或 agent，enabled 控制启停，startsAt 避免新建时补发当天已错过的时间。
- promptState 单独保存本次询问的状态。一次提醒用规则 ID、版本及发生日期定位。状态可以是延迟 snooze、跳过 skip、由 Agent 发布 publish 或外部已送达 delivered。待办令牌关联发生日期、状态版本和提问依据。答复时重新检查有效性，已补记、改动或过期时拒绝失效操作。
- Desktop 与 MCP 共用 checkin、reminders.due 和 reminders.reply。日常模式只能读分配给它的到期事项并回答当次提醒。完整管理还可配置规则并通过本机待办接口跳过、延迟。系统通知仅包含通用提示，点击横幅时可切回应用。现有表结构可容纳新增记录，不需要改写 0.1.0 的历史表。
- 餐食项可以使用 temp- 前缀的 foodId，配套 temporary 营养快照用于一次性估算。来源、备注和区间随餐保存，试算不会创建新食物。

## 本机接入和重复记录 v3

- MCP 的 `ledger_status` 和命令行 `--status` 提供 `version`（程序版本）、`revision`（账本版本）、`mode`、`ledgerId`、`readOnly`、`localTime`、`today`、`diaryDate`、`dayStartsAt`。标识由本机账本规范路径计算，核对目录用途，不是凭证。指定 `--expect` 时先检查文件和标识，再打开账本。
- 试算新增餐食时返回 `duplicateId`。同一饮食日按食物 ID、食物版本、换算后的基准单位与份量比较，忽略行顺序、时间和备注。双方都有旧餐次名时还需名称相同。临时食物用名字匹配。保存时在写事务内再次核对，确实重复食用才传 `value.repeatOf`。更正原餐使用原记录 ID 和版本。相同请求编号优先返回第一次写入的回执。
- 桌面操作记录只向用户提供当前版本的 Agent 写入撤销。完整管理接口支持撤销最新修订、恢复软删除及批次回退。桌面与本机工具共用业务规则、请求编号和版本检查，账本表结构保持兼容。
- `agent.json` 由桌面端生成，只存接入信息。关窗托盘偏好存入本机 SQLite meta.desktop.tray，首次显式设置前兼容读取旧版 `tray.setting`。恢复备份保留本机偏好。

## 业务操作 v4

桌面调用 Database::call，命令行和 MCP 走同一套 typed handlers 后调用该入口。日常接口使用 agent，管理接口使用 manager，桌面使用 desktop。单条 save、试算、批量变更和导入共享业务验证与营养计算。旧档案的实测逐项营养优先于当前食品标签。详见[能力对照](Agent-First.md)。

records 保留现有表结构，history 保存变更前内容和修改后版本。imports.report 扩展为含 type、status、changes、summary 的对象，兼容旧版无 changes 的历史导入。预检以事务模拟，完成后回滚。提交以写事务串行执行，先查请求回执，再核对 revision、来源、操作、逐行选择和行版本，失败整体回滚。仅改动账本时更新 revision。恢复时将可信备份的各表记录复制至现有表并验证，保留当前目录身份，写入新 revision。恢复后 meta.lastRestore 标识一次恢复，界面清除旧表单。客户端编辑时同时检查版本和 rev，恢复过的账本要求 Agent 更正或预检已有记录的变更时提供查询返回的 version。备份或导出增加审计序号，刷新列表，无需改变业务版本。

同一自然日可以有多次测量，只有一条晨重可设 include=true。day_summary 和 stats 的 weight 曲线共用有效天数与均值计算。两个客户端也共用 food_search 的多词匹配、分页顺序和分类逻辑。批量保存照片和食物时支持 imagePath，预检凭证包含源字节摘要，业务记录只保留处理后图片的引用。

相同自然键的多行可在同一导入批次补齐空缺，回退恢复首次写入前的状态。同批来源 ID 需唯一。人工删除的稳定来源记录保留删除状态，已撤销批次支持再次导入。缺少稳定编号且原文发生变化时，需核对匹配候选。
