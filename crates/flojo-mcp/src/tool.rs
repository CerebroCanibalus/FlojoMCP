use std::future::Future;
use std::pin::Pin;

use rmcp::model::{CallToolResult, ContentBlock, ErrorData, JsonObject, Tool, ToolAnnotations};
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

    /// Host-facing annotations (`readOnlyHint`, `destructiveHint`,
    /// `idempotentHint`, `openWorldHint`).
    ///
    /// Defaults to `None`, which keeps every existing tool byte-compatible in
    /// its `tools/list` payload. The `#[tool]` macro fills this in when at
    /// least one hint is declared, so hosts can warn the user before invoking
    /// a mutating tool instead of guessing from the description.
    fn annotations(&self) -> Option<ToolAnnotations> {
        None
    }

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
            let info = Tool::new(tool.name(), tool.description().unwrap_or_default(), schema);
            match tool.annotations() {
                Some(annotations) => info.with_annotations(annotations),
                None => info,
            }
        })
        .collect()
}

pub fn value_to_result(value: Value) -> Result<CallToolResult, ErrorData> {
    // Auto-detect image content: si el resultado contiene `__image_base64`,
    // construir CallToolResult con ContentBlock::image() real (MCP image_content)
    // en vez de envolver como JSON text. Los clientes MCP (OpenCode, APIs)
    // muestran la imagen inline en vez de un blob de base64 ilegible.
    if let Some(obj) = value.as_object() {
        if let Some(b64) = obj.get("__image_base64").and_then(|b| b.as_str()) {
            let mime = obj
                .get("__image_format")
                .and_then(|f| f.as_str())
                .unwrap_or("image/png");
            // Metadata como text, imagen como image block — mixed content.
            let mut metadata = obj.clone();
            metadata.remove("__image_base64");
            metadata.remove("__image_format");
            let mut content = vec![];
            if !metadata.is_empty() {
                if let Ok(text) = serde_json::to_string_pretty(&Value::Object(metadata)) {
                    content.push(ContentBlock::text(text));
                }
            }
            content.push(ContentBlock::image(b64.to_string(), mime.to_string()));
            return Ok(CallToolResult::success(content));
        }
    }
    // A tool that returns an object can say what happened in a `summary` field. The model
    // reads that line; the rest of the object travels as structured content, so a client can
    // read the numbers without parsing prose.
    let summary = value
        .get("summary")
        .and_then(Value::as_str)
        .map(str::to_string);

    let text = match &summary {
        Some(summary) => summary.clone(),
        None => match serde_json::to_string_pretty(&value) {
            Ok(s) => s,
            Err(e) => {
                return Err(
                    ToolError::internal(format!("failed to serialize result: {e}")).to_error_data(),
                );
            }
        },
    };

    let mut result = CallToolResult::success(vec![ContentBlock::text(text)]);
    // The structured content is the data itself. MCP defines it for exactly this: a result
    // that is data rather than prose.
    if value.is_object() || value.is_array() {
        result.structured_content = Some(value);
    }
    Ok(result)
}

/// Build a `CallToolResult` carrying a base64-encoded image.
///
/// `data` is the raw base64 string (no `data:` URI prefix). `mime_type` should
/// be e.g. `image/png` or `image/jpeg`. Used by visual tools to return
/// screenshots / previews to the model.
pub fn image_content(data: impl Into<String>, mime_type: impl Into<String>) -> CallToolResult {
    CallToolResult::success(vec![ContentBlock::image(data, mime_type)])
}

/// Build a `CallToolResult` carrying plain text content.
pub fn text_content(text: impl Into<String>) -> CallToolResult {
    CallToolResult::success(vec![ContentBlock::text(text)])
}

/// Build a `CallToolResult` with mixed content blocks (text + images).
pub fn content_result(content: Vec<ContentBlock>) -> CallToolResult {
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
    fn an_object_result_travels_as_structured_content() {
        // The data goes in `structuredContent`, which is what the MCP spec defines for a
        // result that is data rather than prose.
        let value = serde_json::json!({"answer": 42, "unit": "mm"});
        let result = value_to_result(value).unwrap();
        let structured = result.structured_content.expect("structured content");
        assert_eq!(structured["answer"], 42);
        assert_eq!(structured["unit"], "mm");
    }

    #[test]
    fn a_summary_field_becomes_the_text_the_model_reads() {
        // The summary is one line; the whole object still travels as structured content, so
        // nothing is lost and nothing is repeated.
        let value = serde_json::json!({
            "summary": "moved 'head' to (0,40,0)",
            "position": [0, 40, 0]
        });
        let result = value_to_result(value).unwrap();
        let text = result.content[0].as_text().expect("text content");
        assert_eq!(text.text, "moved 'head' to (0,40,0)");
        let structured = result.structured_content.expect("structured content");
        assert_eq!(structured["position"][1], 40);
    }

    #[test]
    fn a_result_without_a_summary_keeps_the_pretty_json_as_text() {
        let value = serde_json::json!({"answer": 42});
        let result = value_to_result(value).unwrap();
        let text = result.content[0].as_text().expect("text content");
        assert!(text.text.contains("42"), "{}", text.text);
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
            ContentBlock::text("desc"),
            ContentBlock::image("aG9sYQ==", "image/png"),
        ]);
        assert_eq!(result.content.len(), 2);
    }
}
