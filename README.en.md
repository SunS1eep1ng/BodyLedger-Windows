<div align="center">

<img src="logo.svg" width="64" alt="BodyLedger">

# BodyLedger for Windows

An offline food diary and body tracker with a local MCP server and JSON CLI.

[Download for Windows x64](https://github.com/SunS1eep1ng/BodyLedger-Windows/releases/latest) · [简体中文](README.md) · [MIT](LICENSE)

</div>

![Daily energy, macros, weekly budget, and a sample food diary](docs/images/dashboard.png)

The desktop interface is in Simplified Chinese. No account, cloud service or AI key is required for manual tracking. Choose from 360 USDA foods, add your own nutrition labels, preview a meal, or track weight, body fat and activity over time.

## How I use it

**New foods.** I attach a photo of the packaging and nutrition panel in a vision-capable agent chat connected to BodyLedger. “I just finished this 150 g cup of yogurt. Look for the same brand and flavor first. If it’s new, save the label, log one cup, and tell me how much protein I have left today.” Next time I can say “half a cup of yesterday’s yogurt.” Saving a label alone doesn’t log a meal.

**Eating out.** “Here’s my rice bowl. I left a third of the rice. Estimate a calorie range, explain your assumptions about portions and oil, and wait for me to confirm before logging.” A one-off estimate can stay out of the food library. The agent’s model interprets the photo. Cloud models may receive images and ledger results.

**Longer-term planning.** I ask the agent to use the past four weeks of weight, body fat and food records to draft an eight-week plan. We pick a few weekly indicators and agree on when to revisit the plan.

**Weekly review.** I give a scheduled agent read-only access to pull fresh data directly from the ledger. “Every Sunday at 9 am, review the last four full weeks. Show how many days were fully logged, compare seven-day morning weight averages, calories and protein, then plan around Saturday dinner within this week’s budget. Leave my targets unchanged.” The agent client runs the schedule and needs access to the PC and ledger at that time. The desktop window can stay closed. See the [workflow examples in Chinese](docs/MCP.md#从照片记账到每周复盘).

## Run the app

Choose the installer or extract the entire portable ZIP. Keep `bodyledger-mcp.exe` beside `BodyLedger.exe`. Both builds use `%LOCALAPPDATA%\BodyLedger\ledger.sqlite3`. Back up the ledger before upgrading. Builds are unsigned. Use the SHA-256 checksums on the release page to verify downloads. The installer may fetch WebView2 if it is missing.

## Connect an agent

Open **设置 → Agent 接入** to copy the configuration for your MCP client. The desktop app can be closed while tools run. Start with read-only access. From the application directory, try these PowerShell commands.

```powershell
.\bodyledger-mcp.exe --read-only --status
.\bodyledger-mcp.exe --read-only --tools
.\bodyledger-mcp.exe --read-only --schema meal_preview
```

Daily access adds logging tools. Full management unlocks all 35 tools, including edits, batch import, deletion, backup and restore. It requires the expected ledger ID. The [tool reference](docs/Agent-First.md) and [agent skill](agent/bodyledger/SKILL.md) describe the workflow.

## Build and contribute

On Windows, install Node.js 24, Rust stable with MSVC, C++ Build Tools and WebView2. Run `npm ci` followed by `npm run desktop`. Run `npm test` for the Rust and agent suites and `npm run package` to build the installer.

Use synthetic data for [contributions](CONTRIBUTING.md). Review [security and privacy](SECURITY.md) before filing a report. [USDA data](src-tauri/data/README.md) is in the public domain. Dependencies retain their [upstream licenses](THIRD_PARTY_NOTICES.txt).
