use flojo_mcp::prelude::*;

#[flojo_mcp(name = "calculator", version = "1.0.0")]
struct Calculator;

#[tool(description = "Add two numbers")]
async fn add(a: f64, b: f64) -> Result<f64, ToolError> {
    Ok(a + b)
}

#[tool(description = "Multiply two numbers")]
async fn multiply(a: f64, b: f64) -> Result<f64, ToolError> {
    Ok(a * b)
}

#[tool(description = "Divide two numbers")]
async fn divide(a: f64, b: f64) -> Result<f64, ToolError> {
    if b == 0.0 {
        return Err(ToolError::invalid_params("division by zero"));
    }
    Ok(a / b)
}

#[tokio::main]
async fn main() -> Result<(), ServerError> {
    flojo_run_stdio(Calculator::new()).await
}
