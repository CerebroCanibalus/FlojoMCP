use flojo_mcp::prelude::*;

#[flojo_mcp(name = "echo-ws", version = "1.0.0")]
struct EchoWs;

#[tool(description = "Echo the provided text back")]
async fn echo(text: String) -> Result<String, ToolError> {
    Ok(text)
}

#[tokio::main]
async fn main() -> Result<(), ServerError> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter("info")
        .init();

    let addr = std::env::var("ECHO_WS_ADDR").unwrap_or_else(|_| "127.0.0.1:9099".to_string());
    eprintln!("[echo_ws] listening on ws://{addr}");

    flojo_run_ws(EchoWs::new, &addr).await
}
