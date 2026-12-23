#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    bodyledger::tools::entry().await
}
