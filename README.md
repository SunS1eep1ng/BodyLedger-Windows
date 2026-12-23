<div align="center">

<img src="logo.svg" width="74" height="74" alt="BodyLedger">

# BodyLedger for Windows

**在电脑上记录饮食和体重，也可以让本地 AI 助手代记。**

[![Windows](https://img.shields.io/badge/Windows-x64-25624D)](https://github.com/SunS1eep1ng/BodyLedger-Windows/releases/latest)
[![Release](https://img.shields.io/github/v/release/SunS1eep1ng/BodyLedger-Windows?color=25624D)](https://github.com/SunS1eep1ng/BodyLedger-Windows/releases/latest)
[![Windows CI](https://github.com/SunS1eep1ng/BodyLedger-Windows/actions/workflows/windows.yml/badge.svg)](https://github.com/SunS1eep1ng/BodyLedger-Windows/actions/workflows/windows.yml)
[![MIT](https://img.shields.io/badge/license-MIT-25624D)](LICENSE)

[下载安装包](https://github.com/SunS1eep1ng/BodyLedger-Windows/releases/latest) · [连接 Codex](docs/MCP.md) · [35 项工具](docs/Agent-First.md) · [English](README.en.md)

</div>

![今日概览。每条食物直接显示时间、重量、热量和三大营养素，右侧汇总周预算及身体记录。图中为测试数据。](docs/images/dashboard.png)

BodyLedger 把账本保存在自己的电脑上。离线即可查食物、记饮食、看趋势，不需要注册账号或提供模型密钥。桌面界面、MCP 和命令行共用同一套营养计算、数据校验和撤销规则。

## 第一次使用

1. 从 [Releases](https://github.com/SunS1eep1ng/BodyLedger-Windows/releases/latest) 下载 Windows x64 安装包或便携包。便携版请完整解压，让 `BodyLedger.exe` 和 `bodyledger-mcp.exe` 留在同一个目录。
2. 打开 **设置 → 档案与目标**，按自己的情况调整每日目标和周预算。使用前请核对默认值是否合适。
3. 在 **今日概览** 点 **记饮食**，搜索食物并输入份量。时间默认取添加时刻，可以修改，也可以切换日期补记。
4. 点 **试算下一餐**，查看吃完后的热量和蛋白质余量。只有点 **确认记账** 才会保存。

<details>
<summary>查看试算截图</summary>

![输入鸡蛋、米饭和牛奶后，界面同时显示本餐合计、吃后累计和餐后余量](docs/images/preview.png)

</details>

两个版本共用 `%LOCALAPPDATA%\BodyLedger\ledger.sqlite3`。升级或配对前，请在 **设置 → 数据与备份** 创建完整备份。便携版也使用本机数据目录。当前构建未做 Windows 代码签名，可用发布页的 `SHA256SUMS.txt` 核对文件。若系统缺少 [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/)，安装程序会联网获取。

## 可以记录什么

| 使用场景 | 应用中的操作 |
| --- | --- |
| 经常吃同一种食物 | 从 360 种基础食品里搜索，或按包装标签自建食品。支持克、毫升和自定义份量。修改标签后，旧记录保留当时的营养值。 |
| 不确定外食份量 | 先保存估算区间和备注，拿到更准确的信息后再修正。 |
| 跟踪身体变化 | 记录体重、体脂、围度、睡眠、步数与训练。可指定哪些称重纳入晨重均值。 |
| 整理旧记录 | 预检 Markdown、JSON 或 CSV，逐项处理重复和冲突，核对合计后提交。支持增量导入和按批次回退。 |
| 两台设备分别记录 | 按需启用[双向同步](docs/同步.md)。需要兼容的另一台设备和中转。本仓库仅发布 Windows 客户端。 |

## 让 Agent 代记

在 **设置 → Agent 接入** 复制配置，交给支持 MCP stdio 的客户端。确认连接后，即使桌面窗口关闭，Agent 也可以通过同一个本地账本工作。

| 权限 | 工具数 | 可以这样说 |
| --- | ---: | --- |
| 只读 | 8 | “试算 150 克熟白米饭和 100 克水煮鸡蛋，先不要记账。” |
| 日常记录 | 13 | “刚吃了 150 克熟白米饭和 100 克去壳水煮鸡蛋，记在现在这个时间。” |
| 完整管理 | 35 | “先备份，再导入这些记录。跳过完全重复项，把有冲突的称重列给我核对。” |

**第一次接入建议从只读开始。** 完整管理可删除、恢复、访问照片和导入本地文件。只向可信的 Agent 授权。使用云端模型的客户端可能将工具结果发给模型服务商。

<details>
<summary>在 PowerShell 直接试算一餐</summary>

在解压后的程序目录执行。以下示例只查询和试算，不会写入饮食记录。首次运行会初始化本地账本。

```powershell
$OutputEncoding = [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$exe = '.\bodyledger-mcp.exe'
$status = & $exe --read-only --status | ConvertFrom-Json
$request = @{ value = @{ date = $status.diaryDate; time = '12:15'; items = @(
  @{ foodId = 'usda-168930'; qty = 150; unit = 'g' }
  @{ foodId = 'usda-173424'; qty = 100; unit = 'g' }
) } }
$json = $request | ConvertTo-Json -Depth 8 -Compress
$result = $json | & $exe --read-only --expect $status.ledgerId --call meal_preview | ConvertFrom-Json
$result.meal | Select-Object kcal, protein, fat, carbs
```

使用预置食物时，合计为 **350 kcal**，蛋白质 16.15 g、脂肪 10.93 g、碳水 44.01 g。

</details>

[MCP 与 CLI 接入](docs/MCP.md) · [工具对照与导入示例](docs/Agent-First.md) · [Agent Skill](agent/bodyledger/SKILL.md) · [数据约定](docs/contract.md)

## 从源码运行

需要 Windows x64、Node.js 24、Rust stable MSVC、Visual Studio C++ 桌面开发工具和 WebView2。可参考 [Tauri Windows 环境说明](https://v2.tauri.app/start/prerequisites/#windows)。

```powershell
git clone https://github.com/SunS1eep1ng/BodyLedger-Windows.git
cd BodyLedger-Windows
npm ci
npm run desktop
```

调试版默认使用独立的 `BodyLedger-Dev` 目录。前端使用 React 和 TypeScript，业务层使用 Rust，数据保存在 SQLite。测试、打包和代码目录见[贡献指南](CONTRIBUTING.md)。

## 数据与许可

- 基础食品来自 [USDA FoodData Central](src-tauri/data/README.md)，数据按 CC0 提供。体脂估算和营养目标仅供个人记录参考。
- 公开反馈请使用虚构数据。完整备份可能含照片、历史记录和个人档案。见[安全说明](SECURITY.md)。
- 项目代码采用 [MIT 许可证](LICENSE)。依赖沿用各自的[第三方许可](THIRD_PARTY_NOTICES.txt)。
