//! Opt-in WebView2 end-to-end test. Never included by a normal build.
//! The main entry point verifies the empty QA directory and hides the parent
//! window. Only the app's own WebView is captured; no desktop or HTTP access.
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant},
};
use tauri::{webview::PageLoadEvent, Builder, Manager, Webview, Wry};
use webview2_com::{
    CapturePreviewCompletedHandler,
    Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
};
use windows::{
    core::HSTRING,
    Win32::{
        Storage::FileSystem::FILE_ATTRIBUTE_NORMAL,
        System::Com::{IStream, STGC_DEFAULT, STGM_CREATE, STGM_READWRITE, STGM_SHARE_EXCLUSIVE},
        UI::Shell::SHCreateStreamOnFileEx,
    },
};

const JS: &str = include_str!("../../tests/ui.js");
const WAIT: Duration = Duration::from_secs(12);

// Simulate another program recording a meal while the WebView is still open.
fn add_from_agent(root: &Path, date: &str) -> bodyledger::Res<Value> {
    use std::{
        io::Write,
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    let exe = std::env::current_exe()?.with_file_name("bodyledger-mcp.exe");
    let link: Value = serde_json::from_slice(&fs::read(root.join("agent.json"))?)?;
    let mut child = Command::new(exe)
        .env("BODYLEDGER_DATA_DIR", root)
        .args([
            "--expect",
            link["ledgerId"].as_str().ok_or("QA missing ledger ID")?,
            "--call",
            "meal_save",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(0x08000000)
        .spawn()?;
    let data = json!({"requestId":"qa-cli-banana","value":{"date":date,"items":[{"foodId":"usda-173944","foodRev":0,"unit":"g","qty":100}]}});
    child
        .stdin
        .take()
        .unwrap()
        .write_all(data.to_string().as_bytes())?;
    let out = child.wait_with_output()?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned().into());
    }
    let response: Value = serde_json::from_slice(&out.stdout)?;
    Ok(response["day"]["total"].clone())
}

// The callback and stream must remain in the WebView2 UI apartment.
// Wait on a background thread only; do not spin a second GUI message loop.
fn capture(view: &Webview<Wry>, path: PathBuf) -> bodyledger::Res<()> {
    let (tx, rx) = mpsc::channel();
    view.with_webview(move |platform| {
        let start = || -> windows::core::Result<()> {
            let callback = tx.clone();
            let name = HSTRING::from(path.as_os_str());
            // SAFETY: Wry runs the closure on its UI thread. The output is a
            // fixed leaf in this process's isolated and initially empty folder.
            unsafe {
                let core = platform.controller().CoreWebView2()?;
                let stream = SHCreateStreamOnFileEx(
                    &name,
                    STGM_CREATE.0 | STGM_READWRITE.0 | STGM_SHARE_EXCLUSIVE.0,
                    FILE_ATTRIBUTE_NORMAL.0,
                    true,
                    None::<&IStream>,
                )?;
                let writer = stream.clone();
                let done = CapturePreviewCompletedHandler::create(Box::new(move |status| {
                    let result = status.and_then(|()| writer.Commit(STGC_DEFAULT));
                    drop(writer);
                    let _ = callback.send(result);
                    Ok(())
                }));
                core.CapturePreview(
                    COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                    &stream,
                    &done,
                )
            }
        };
        if let Err(error) = start() {
            let _ = tx.send(Err(error));
        }
    })?;
    rx.recv_timeout(WAIT)??;
    Ok(())
}

fn status(view: &Webview<Wry>) -> bodyledger::Res<Value> {
    let (tx, rx) = mpsc::channel();
    view.eval_with_callback("window.__bodyLedgerTest?.status ?? null", move |v| {
        let _ = tx.send(v);
    })?;
    Ok(serde_json::from_str(&rx.recv_timeout(WAIT)?)?)
}

fn run(view: &Webview<Wry>, out: &Path) -> bodyledger::Res<Value> {
    // Keep the renderer active even under a hidden top-level HWND. This
    // only sets the child controller's state; the window itself stays hidden.
    let (tx, rx) = mpsc::channel();
    view.with_webview(move |platform| {
        // SAFETY: the controller belongs to this UI thread.
        let _ = tx.send(unsafe { platform.controller().SetIsVisible(true) });
    })?;
    rx.recv_timeout(WAIT)??;
    view.eval(JS)?;
    let stop = Instant::now() + Duration::from_secs(115);
    let mut last = String::new();
    loop {
        thread::sleep(Duration::from_millis(100));
        let state = status(view)?;
        if state["done"] == true {
            if state["ok"] != true {
                let _ = capture(view, out.join("error.png"));
            }
            return Ok(state);
        }
        if Instant::now() >= stop {
            return Err(format!("UI check timed out. Last status: {state}").into());
        }
        if let Some(date) = state["agent"].as_str() {
            let total = add_from_agent(out, date)?;
            view.eval(format!("window.__bodyLedgerTest.resume({total})"))?;
            continue;
        }
        let Some(name) = state["shot"].as_str() else {
            continue;
        };
        if name == last {
            continue;
        }
        if name.is_empty()
            || name.len() > 50
            || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        {
            return Err("Invalid test capture name".into());
        }
        let path = out.join(format!("{name}.png"));
        capture(view, path.clone())?;
        if fs::metadata(path)?.len() < 1024 {
            return Err(format!("Invalid capture: {name}").into());
        }
        last = name.to_owned();
        view.eval("window.__bodyLedgerTest.resume()")?;
    }
}

pub fn install(builder: Builder<Wry>) -> Builder<Wry> {
    let root =
        PathBuf::from(std::env::var_os("BODYLEDGER_DATA_DIR").expect("QA requires isolated data"));
    let started = AtomicBool::new(false);
    let finished = Arc::new(AtomicBool::new(false));
    let watchdog = finished.clone();
    let timeout_path = root.join("ui-report.json");
    builder
        .setup(move |app| {
            crate::agent::prepare(&app.state::<bodyledger::Database>()).expect("QA agent bridge");
            let app = app.handle().clone();
            thread::spawn(move || {
                thread::sleep(Duration::from_secs(135));
                if !watchdog.swap(true, Ordering::SeqCst) {
                    let _ = fs::write(
                        timeout_path,
                        r#"{"ok":false,"error":"WebView test watchdog timeout"}"#,
                    );
                    app.exit(1);
                }
            });
            Ok(())
        })
        .on_page_load(move |view, event| {
            if view.label() != "main"
                || !matches!(event.event(), PageLoadEvent::Finished)
                || started.swap(true, Ordering::SeqCst)
            {
                return;
            }
            let view = view.clone();
            let root = root.clone();
            let finished = finished.clone();
            thread::spawn(move || {
                let report =
                    run(&view, &root).unwrap_or_else(|e| json!({"ok":false,"error":e.to_string()}));
                if !finished.swap(true, Ordering::SeqCst) {
                    let saved = fs::write(
                        root.join("ui-report.json"),
                        serde_json::to_vec_pretty(&report).unwrap(),
                    );
                    view.app_handle()
                        .exit(if report["ok"] == true && saved.is_ok() {
                            0
                        } else {
                            1
                        });
                }
            });
        })
}
