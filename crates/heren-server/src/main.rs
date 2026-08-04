//! Heren MCP v4 — bridge Rust (FlojoMCP dogfooding).
//!
//! OpenCode (stdio MCP) <-> heren-server (FlojoMCP stdio)
//!                        <-> WS peer registry <-> EditorPlugin v4
//!
//! Logging:
//! - El log de tracing va a HEREN_LOG_FILE (si está definido) o a stderr.
//!   Nivel: HEREN_LOG_LEVEL o RUST_LOG (default "info").
//! - Mensajes críticos SIEMPRE van a stderr (para que OpenCode los capte).

use heren_server::run;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let level = std::env::var("HEREN_LOG_LEVEL")
        .or_else(|_| std::env::var("RUST_LOG"))
        .unwrap_or_else(|_| "info".to_string());

    // Si HEREN_LOG_FILE está definido, log a archivo; si no, a stderr.
    if let Ok(log_path) = std::env::var("HEREN_LOG_FILE") {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)?;
        tracing_subscriber::fmt()
            .with_writer(file)
            .with_env_filter(&level)
            .with_ansi(false)
            .init();
        eprintln!("[heren-server] log a archivo: {log_path} (level={level})");
    } else {
        tracing_subscriber::fmt()
            .with_writer(std::io::stderr)
            .with_env_filter(&level)
            .with_ansi(false)
            .init();
    }

    eprintln!("[heren-server] iniciando (log level={level})");
    run().await.map_err(|e| e.into())
}
