# 参与 BodyLedger

这个仓库维护 Windows 版。欢迎提出日常使用中遇到的问题，包括记账步骤、食品单位换算、键盘操作和 Agent 工具。提交问题时请用虚构的食物、日期、体重和份量复现，避免上传真实账本。

## 开发环境

使用 Windows x64、Node.js 24、Rust stable MSVC、Visual Studio C++ 桌面开发工具和 Microsoft Edge WebView2 Runtime。建议在新的 PowerShell 窗口中运行。

```powershell
npm ci
$env:BODYLEDGER_DATA_DIR = Join-Path $env:TEMP ("BodyLedger-Dev-" + [guid]::NewGuid())
npm run desktop
```

单独运行 `npm run dev` 只启动前端开发服务器。要读写 SQLite，请使用桌面命令。在同一 PowerShell 窗口里启动的 CLI 也会使用上述隔离目录。关闭这个窗口即可结束环境变量的作用范围。

## 从哪里改起

| 目录 | 负责的内容 |
| --- | --- |
| `src/components` | 饮食、身体、趋势、提醒、设置等页面 |
| `src-tauri/src/storage.rs` | 账本事务、修订号、幂等请求 |
| `src-tauri/src/nutrition.rs`、`summary.rs` | 份量换算、营养快照和汇总 |
| `src-tauri/src/tools.rs`、`agent_cli.rs` | MCP 工具、权限和 CLI |
| `src-tauri/data` | USDA 基础食品、中文名称及生成说明 |
| `tests`、`src-tauri/tests` | Agent、数据库及桌面回归测试 |

涉及账本计算的改动应在 Rust 业务层实现。新增业务能力时，请核对手动操作、MCP、CLI 三个入口及只读权限，更新相应的工具说明和测试。

## 验证

```powershell
npm run build
npm test
npm run test:assistant
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings
```

改动桌面交互时，用以下命令在独立测试窗口里验证。测试生成的截图和报告位于 `.local`，请只挑选已核对、无路径和身份信息的合成数据截图。

```powershell
npm run test:ui
npm run test:ui -- -Compact
```

运行 `npm run package` 生成 Windows 安装包，输出目录为 `src-tauri/target/release/bundle/nsis`。添加依赖时请同步锁文件和第三方许可声明。提交前清除真实目录、密钥和导出文件。PR 请写明用户会观察到的变化、验证步骤和仍未测试的情况。
