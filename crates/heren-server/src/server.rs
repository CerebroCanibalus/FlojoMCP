//! HerenServer — FlojoMCP server con las tools MCP v4.
//!
//! Fase 4 enfoque paridad: cada tool reenvía al EditorPlugin v4 via
//! EditorRegistry (el bridge Python es el benchmark de comportamiento).

use flojo_mcp::prelude::*;
use serde_json::Value;
use tracing::info;

use crate::editor::normalize_project_path;
use crate::registry::EditorRegistry;

/// Server FlojoMCP: struct marcado con #[flojo_mcp].
#[flojo_mcp(name = "heren-server", version = "4.1.0")]
pub struct Heren;

/// Resuelve el project_path: el editor conectado ES la sesión (ADR-004).
fn resolve_project(project_path: Option<&str>) -> Result<String, ToolError> {
    match project_path {
        Some(p) if !p.trim().is_empty() => Ok(normalize_project_path(p)),
        _ => Err(ToolError::invalid_params(
            "project_path required — use session/open first",
        )),
    }
}

#[tool(description = "Health check del server y del editor")]
async fn health(project_path: Option<String>) -> Result<Value, ToolError> {
    let registry = EditorRegistry::global();
    let editors = registry.connected_projects().await;
    let project_connected = match project_path.as_deref() {
        Some(p) => registry.has_editor(p).await,
        None => false,
    };
    Ok(serde_json::json!({
        "ok": true,
        "server": "heren-server (Rust)",
        "version": env!("CARGO_PKG_VERSION"),
        "connected_projects": editors,
        "project_connected": project_connected,
    }))
}

#[tool(description = "Gestion de sesiones v4: list|info|health (open/close via launcher externo)")]
async fn session(
    action: String,
    project_path: Option<String>,
) -> Result<Value, ToolError> {
    let registry = EditorRegistry::global();
    match action.as_str() {
        "list" => Ok(serde_json::json!({
            "ok": true,
            "projects": registry.connected_projects().await,
        })),
        "health" => {
            let editors = registry.connected_projects().await;
            Ok(serde_json::json!({
                "ok": true,
                "connected_projects": editors,
                "count": editors.len(),
            }))
        }
        "info" => {
            let proj = resolve_project(project_path.as_deref())?;
            let connected = registry.has_editor(&proj).await;
            Ok(serde_json::json!({
                "ok": true,
                "project_path": proj,
                "connected": connected,
            }))
        }
        "open" => Err(ToolError::invalid_params(
            "session/open launch: the Rust server accepts the plugin WS connection \
             (patron gopeak). Launch Godot with the plugin and it connects \
             automatically — or use the Python godot_launcher for auto-launch.",
        )),
        "close" => Err(ToolError::invalid_params(
            "session/close in Rust: pending (taskkill optional). For now close the editor window.",
        )),
        other => Err(ToolError::invalid_params(format!(
            "unknown session action: {other}"
        ))),
    }
}

#[tool(description = "Escenas (v4): get_open_scenes|get_edited_scene_root|open|save|create|unload")]
async fn scene(
    action: String,
    project_path: Option<String>,
    scene_path: Option<String>,
    root_type: Option<String>,
    root_name: Option<String>,
) -> Result<Value, ToolError> {
    let proj = resolve_project(project_path.as_deref())?;
    let registry = EditorRegistry::global();
    let args = serde_json::json!({
        "scene_path": scene_path,
        "root_type": root_type,
        "root_name": root_name,
    });
    forward(registry, &proj, &format!("scene/{action}"), args).await
}

#[tool(description = "Nodos (v4): add|remove|set_prop|get_prop|get_info|move|rename|...")]
#[allow(clippy::too_many_arguments)] // MCP tool: 1 arg por campo del schema
async fn node(
    action: String,
    project_path: Option<String>,
    node_path: Option<String>,
    node_type: Option<String>,
    node_name: Option<String>,
    properties: Option<Value>,
    property_name: Option<String>,
    value: Option<Value>,
    new_name: Option<String>,
    new_parent: Option<String>,
    parent_path: Option<String>,
) -> Result<Value, ToolError> {
    let proj = resolve_project(project_path.as_deref())?;
    let registry = EditorRegistry::global();
    let args = serde_json::json!({
        "node_path": node_path,
        "node_type": node_type,
        "node_name": node_name,
        "properties": properties,
        "property_name": property_name,
        "value": value,
        "new_name": new_name,
        "new_parent": new_parent,
        "parent_path": parent_path,
    });
    forward(registry, &proj, &format!("node/{action}"), args).await
}

/// Reenvía tools/call al editor y devuelve el resultado desenvuelto.
async fn forward(
    registry: &EditorRegistry,
    project_path: &str,
    tool_name: &str,
    args: Value,
) -> Result<Value, ToolError> {
    let raw = registry
        .call_tool(tool_name, args, project_path)
        .await
        .map_err(ToolError::internal)?;
    Ok(unwrap_result(&raw))
}

/// Desenvuelve la respuesta del plugin: content[0].text como JSON dict.
fn unwrap_result(raw: &Value) -> Value {
    // El plugin responde CallToolResult:
    // {"content": [{"type":"text","text":"{...json...}"}], "structuredContent": ...}
    if let Some(content) = raw.get("content").and_then(|c| c.as_array()) {
        for item in content {
            if let Some(text) = item.get("text").and_then(|t| t.as_str()) {
                if let Ok(parsed) = serde_json::from_str::<Value>(text) {
                    return parsed;
                }
            }
        }
    }
    raw.clone()
}

/// Punto de entrada del binario.
pub async fn run() -> Result<(), ServerError> {
    EditorRegistry::init_global();

    // WS plugin server: el EditorPlugin Godot conecta aquí (patrón gopeak).
    // El plugin manda notifications/godot_ready con su project_path → se
    // registra en el registry → las tools scene/node reenvían por WS.
    let ws_addr = std::env::var("HEREN_WS_ADDR").unwrap_or_else(|_| "127.0.0.1:9099".into());
    let ws_addr_clone = ws_addr.clone();
    tokio::spawn(async move {
        if let Err(e) = crate::ws_plugin_server::run_ws_plugin_server(&ws_addr_clone).await {
            eprintln!("[heren-server] WS plugin server error: {e}");
        }
    });
    info!(ws_addr = %ws_addr, "WS plugin server spawned");

    // MCP server por stdio (OpenCode). Este bloquea hasta que termine.
    flojo_run_stdio(Heren::new()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unwrap_result_parses_text_content() {
        let raw = serde_json::json!({
            "content": [{"type": "text", "text": "{\"ok\":true,\"a\":1}"}],
            "structuredContent": null
        });
        let out = unwrap_result(&raw);
        assert_eq!(out, serde_json::json!({"ok": true, "a": 1}));
    }

    #[test]
    fn unwrap_result_passthrough_non_text() {
        let raw = serde_json::json!({"raw": [1, 2, 3]});
        assert_eq!(unwrap_result(&raw), raw);
    }
}
