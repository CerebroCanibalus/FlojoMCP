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

/// Normaliza un JSON Schema para que sea aceptado por clientes MCP estrictos
/// (OpenCode, APIs de modelos). `schemars` genera `true`/`false` booleanos como
/// schemas para tipos dinámicos (`serde_json::Value`), pero varios clientes los
/// rechazan con "Invalid JSON Schema" / "Failed to get tools" (opencode#650).
/// Reemplaza esos booleanos por `{}` (schema equivalente: acepta cualquier valor).
pub fn normalize_json_schema(value: &mut Value) {
    match value {
        Value::Object(obj) => {
            for (key, v) in obj.iter_mut() {
                // `additionalProperties: false` es válido y esperado; no tocar.
                if key == "additionalProperties" {
                    if v.is_object() || v.is_array() {
                        normalize_json_schema(v);
                    }
                    continue;
                }
                if v.is_boolean() {
                    // true/false en posición de schema -> {} (cualquier valor)
                    *v = Value::Object(serde_json::Map::new());
                } else {
                    normalize_json_schema(v);
                }
            }
        }
        Value::Array(arr) => {
            for item in arr.iter_mut() {
                normalize_json_schema(item);
            }
        }
        _ => {}
    }
}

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
            let mut schema = Value::Object(tool.input_schema());
            normalize_json_schema(&mut schema);
            let schema = match schema {
                Value::Object(o) => o,
                _ => JsonObject::new(),
            };
            Tool::new(
                tool.name(),
                tool.description().unwrap_or(""),
                schema,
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

/// Build a `CallToolResult` carrying a base64-encoded image.
///
/// `data` is the raw base64 string (no `data:` URI prefix). `mime_type` should
/// be e.g. `image/png` or `image/jpeg`. Used by visual tools to return
/// screenshots / previews to the model.
pub fn image_content(data: impl Into<String>, mime_type: impl Into<String>) -> CallToolResult {
    CallToolResult::success(vec![Content::image(data, mime_type)])
}

/// Build a `CallToolResult` carrying plain text content.
pub fn text_content(text: impl Into<String>) -> CallToolResult {
    CallToolResult::success(vec![Content::text(text)])
}

/// Build a `CallToolResult` with mixed content blocks (text + images).
pub fn content_result(content: Vec<Content>) -> CallToolResult {
    CallToolResult::success(content)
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

    #[test]
    fn image_content_builds_image_block() {
        let result = image_content("aG9sYQ==", "image/png");
        assert_eq!(result.content.len(), 1);
        let image = result.content[0].as_image().expect("image content");
        assert_eq!(image.data, "aG9sYQ==");
        assert_eq!(image.mime_type, "image/png");
    }

    #[test]
    fn text_content_builds_text_block() {
        let result = text_content("hello");
        assert_eq!(result.content.len(), 1);
        let text = result.content[0].as_text().expect("text content");
        assert_eq!(text.text, "hello");
    }

    #[test]
    fn content_result_keeps_all_blocks() {
        let result = content_result(vec![
            Content::text("desc"),
            Content::image("aG9sYQ==", "image/png"),
        ]);
        assert_eq!(result.content.len(), 2);
    }
}
