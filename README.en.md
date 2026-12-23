<div align="center">

<img src="logo.svg" width="64" alt="BodyLedger">

# BodyLedger for Windows

An offline food diary and body tracker with a local MCP server and JSON CLI.

[Download for Windows x64](https://github.com/SunS1eep1ng/BodyLedger-Windows/releases/latest) · [简体中文](README.md) · [MIT](LICENSE)

</div>

![Daily energy, macros, weekly budget, and a sample food diary](docs/images/dashboard.png)

The desktop interface is in Simplified Chinese. No account, cloud service or AI key is required for manual tracking. Choose from 360 USDA foods, add your own nutrition labels, preview a meal, or track weight, body fat and activity over time.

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
