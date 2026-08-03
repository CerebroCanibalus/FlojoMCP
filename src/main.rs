use flojo_mcp::prelude::*;
use serde::Serialize;

#[derive(Serialize)]
struct Status {
    ok: bool,
}

#[flojo_mcp(name = "MinimalTest", version = "1.0.0")]
pub struct MinimalTest;

#[tool(name = "minimal_status", description = "Return OK status")]
async fn minimal_status() -> Result<Status, ToolError> {
    Ok(Status { ok: true })
}

#[tokio::main]
async fn main() -> Result<(), ServerError> {
    eprintln!("[MINIMAL-DEBUG] process started");

    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter("info")
        .init();

    eprintln!("[MINIMAL-DEBUG] about to call flojo_run_stdio");
    flojo_run_stdio(MinimalTest::new()).await
}
