use rmcp::model::ReadResourceResult;
use flojo_mcp::prelude::*;

#[flojo_mcp(name = "bench-server", version = "1.0.0")]
struct BenchServer;

#[tool(description = "Add two numbers")]
async fn add(a: f64, b: f64) -> Result<f64, ToolError> {
    Ok(a + b)
}

#[tool(description = "Echo input")]
async fn echo(msg: String) -> Result<String, ToolError> {
    Ok(msg)
}

#[tool(description = "Simulate I/O-bound work")]
async fn fetch(delay_ms: u64) -> Result<String, ToolError> {
    tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
    Ok("done".to_string())
}

#[resource(uri = "calc://result/{id}", name = "Cached calculation")]
async fn calc_resource(uri: String) -> Result<ReadResourceResult, ToolError> {
    let id = uri.strip_prefix("calc://result/").unwrap_or(&uri);
    Ok(text_resource(format!("Result for {id}"), uri))
}

#[prompt(name = "help", description = "Help message")]
async fn help(topic: String) -> Result<Vec<rmcp::model::PromptMessage>, ToolError> {
    Ok(vec![rmcp::model::PromptMessage::new_text(
        rmcp::model::PromptMessageRole::Assistant,
        format!("Help about {topic}"),
    )])
}

#[tokio::main]
async fn main() -> Result<(), ServerError> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();
    flojo_run_stdio(BenchServer::new()).await
}
