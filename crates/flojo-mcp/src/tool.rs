use std::future::Future;
use std::pin::Pin;

use rmcp::model::{CallToolResult, Content, ErrorData, JsonObject, Tool};
use serde::Serialize;
use serde_json::Value;

use crate::context::Context;
use crate::error::ToolError;

pub type FlojoToolFuture =
    Pin<Box<dyn Future<Output = Result<CallToolResult, ErrorData>> + Send + 'static>>;

pub trait FlojoTool: Send + Sync + 'static {
    fn name(&self) -> &'static str;
    fn description(&self) -> Option<&'static str>;
    fn input_schema(&self) -> JsonObject;
    fn call(&self, args: Value, ctx: Context) -> FlojoToolFuture;
}

pub struct ToolRegistration {
    pub factory: fn() -> Box<dyn FlojoTool>,
}

inventory::collect!(ToolRegistration);

pub fn collect_tools() -> Vec<Box<dyn FlojoTool>> {
    inventory::iter::<ToolRegistration>
        .into_iter()
        .map(|reg| (reg.factory)())
        .collect()
}

pub fn collect_tool_infos() -> Vec<Tool> {
    collect_tools()
        .into_iter()
        .map(|tool| {
            Tool::new(
                tool.name(),
                tool.description().unwrap_or(""),
                tool.input_schema(),
            )
        })
        .collect()
}

pub fn value_to_result(value: Value) -> Result<CallToolResult, ErrorData> {
    let text = match serde_json::to_string_pretty(&value) {
        Ok(s) => s,
        Err(e) => {
            return Err(
                ToolError::internal(format!("failed to serialize result: {e}")).to_error_data(),
            );
        }
    };
    Ok(CallToolResult::success(vec![Content::text(text)]))
}

pub fn ok_to_value<T: Serialize>(value: T) -> Result<Value, ErrorData> {
    serde_json::to_value(value).map_err(|e| {
        ToolError::internal(format!("failed to serialize result: {e}")).to_error_data()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_to_result_serializes_json() {
        let value = serde_json::json!({"answer": 42});
        let result = value_to_result(value).unwrap();
        assert_eq!(result.content.len(), 1);
    }

    #[test]
    fn ok_to_value_serializes_value() {
        #[derive(Serialize)]
        struct Foo {
            x: i32,
        }
        let value = ok_to_value(Foo { x: 7 }).unwrap();
        assert_eq!(value["x"], 7);
    }
}
