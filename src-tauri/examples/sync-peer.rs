//! Disposable local partner for Android emulator end-to-end tests.
//! Build with --features ui-qa. The single JSON line includes a temporary
//! pairing code. Keep that line in memory and out of test logs.
#[cfg(all(windows, feature = "ui-qa"))]
fn main() -> bodyledger::Res<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let [url] = args.as_slice() else {
        return Err("用法：sync-peer http://127.0.0.1:48751".into());
    };
    println!("{}", bodyledger::sync::create_qa_peer(url)?);
    Ok(())
}
#[cfg(not(all(windows, feature = "ui-qa")))]
fn main() {
    eprintln!("仅可在 Windows 的 ui-qa 隔离测试构建中使用。");
    std::process::exit(2);
}
