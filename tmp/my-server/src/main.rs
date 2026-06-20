use flojo_mcp::prelude::*;

#[flojo_mcp(name = "example", version = "0.1.0")]
struct ExampleServer;

#[tool(description = "Say hello")]
async fn hello(name: String) -> Result<String, ToolError> {
    Ok(format!("Hello, {}!", name))
}

#[tokio::main]
async fn main() -> Result<(), ServerError> {
    flojo_run_stdio(ExampleServer).await
}
