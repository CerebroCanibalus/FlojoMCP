//! Heren MCP v4 — bridge Rust (FlojoMCP dogfooding).
//!
//! OpenCode (stdio MCP) <-> heren-server (FlojoMCP stdio)
//!                        <-> WS peer registry <-> EditorPlugin v4

use heren_server::run;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            std::env::var("RUST_LOG").unwrap_or_else(|_| "info".to_string()),
        )
        .init();

    run().await.map_err(|e| e.into())
}
