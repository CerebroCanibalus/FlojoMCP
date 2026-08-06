//! EditorRegistry — WS peer registry (port de `WsServer` en ws_server.py).
//!
//! Mantiene los editores Godot conectados (project_path → canal WS),
//! correlaciona respuestas por id JSON-RPC (tolerante a "1.0"/"1"),
//! y reenvía `tools/call` al editor correcto.

use std::collections::HashMap;
use std::sync::Arc;

use futures::channel::mpsc;
use futures::lock::Mutex;
use serde_json::{Value, json};
use tokio::sync::oneshot;
use tracing::{debug, info};

use crate::editor::{GodotReady, JsonRpcResponse, ToolCallParams, normalize_project_path};

/// Canal de salida hacia un editor conectado (sender WS).
#[derive(Debug)]
pub enum EditorChannel {
    /// Text frame JSON-RPC.
    Send(serde_json::Value),
    /// Binario (payload `__image_base64`).
    SendBytes(Vec<u8>),
}

#[derive(Debug, Clone)]
pub struct EditorHandle {
    pub project_path: String,
    pub tx: mpsc::UnboundedSender<EditorChannel>,
    /// Versión del plugin que corre en el editor (reportada en godot_ready).
    pub plugin_version: Option<String>,
}

/// Estado compartido del registry.
#[derive(Debug, Default)]
pub struct RegistryState {
    editors: HashMap<String, EditorHandle>,
    pending: HashMap<String, oneshot::Sender<Result<Value, String>>>,
}

#[derive(Debug, Clone, Default)]
pub struct EditorRegistry {
    state: Arc<Mutex<RegistryState>>,
}

/// Registry global del proceso (single-instance server binario).
/// Las tools de FlojoMCP se registran vía inventory (funciones libres),
/// así que necesitan acceso global al registry — no al server instance.
static GLOBAL: std::sync::OnceLock<EditorRegistry> = std::sync::OnceLock::new();

impl EditorRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Inicializa el registry global (idempotente; devuelve el existente).
    pub fn init_global() -> &'static EditorRegistry {
        GLOBAL.get_or_init(EditorRegistry::new)
    }

    /// Acceso al registry global (panics si no inicializado — solo se usa
    /// desde run(), que llama init_global primero).
    pub fn global() -> &'static EditorRegistry {
        GLOBAL
            .get()
            .expect("EditorRegistry::init_global() must be called in run()")
    }

    /// Registra un editor conectado (notificación godot_ready).
    pub async fn register(
        &self,
        ready: GodotReady,
        tx: mpsc::UnboundedSender<EditorChannel>,
    ) -> String {
        let key = normalize_project_path(&ready.project_path);
        self.register_ctrl(key, tx, ready.plugin_version.clone())
            .await
    }

    /// Registra un editor por clave canónica ya normalizada.
    pub async fn register_ctrl(
        &self,
        key: String,
        tx: mpsc::UnboundedSender<EditorChannel>,
        plugin_version: Option<String>,
    ) -> String {
        let mut state = self.state.lock().await;
        info!(project_path = %key, plugin_version = ?plugin_version.as_deref(), "editor registered");
        state.editors.insert(
            key.clone(),
            EditorHandle {
                project_path: key.clone(),
                tx,
                plugin_version,
            },
        );
        key
    }

    /// Des-registra un editor (desconexión).
    pub async fn unregister(&self, project_path: &str) {
        let key = normalize_project_path(project_path);
        let mut state = self.state.lock().await;
        state.editors.remove(&key);
        debug!(project_path = %key, "editor unregistered");
    }

    /// ¿Hay editor conectado para el proyecto?
    pub async fn has_editor(&self, project_path: &str) -> bool {
        let key = normalize_project_path(project_path);
        let state = self.state.lock().await;
        state.editors.contains_key(&key)
    }

    /// Versión del plugin que corre en el editor conectado (si lo hay).
    pub async fn editor_plugin_version(&self, project_path: &str) -> Option<String> {
        let key = normalize_project_path(project_path);
        let state = self.state.lock().await;
        state.editors.get(&key).and_then(|h| h.plugin_version.clone())
    }

    /// Proyectos con editor vivo.
    pub async fn connected_projects(&self) -> Vec<String> {
        let state = self.state.lock().await;
        let mut keys: Vec<String> = state.editors.keys().cloned().collect();
        keys.sort();
        keys
    }

    /// Envía `tools/call` al editor y espera la respuesta correlacionada.
    pub async fn call_tool(
        &self,
        tool_name: &str,
        args: Value,
        project_path: &str,
    ) -> Result<Value, String> {
        let key = normalize_project_path(project_path);
        let tx = {
            let state = self.state.lock().await;
            state
                .editors
                .get(&key)
                .map(|h| h.tx.clone())
                .ok_or_else(|| format!("no editor connected: {key}"))?
        };

        let req_id = make_req_id();
        let (resp_tx, resp_rx) = oneshot::channel();
        {
            let mut state = self.state.lock().await;
            state.pending.insert(req_id.clone(), resp_tx);
        }

        let msg = json!({
            "jsonrpc": "2.0",
            "method": "tools/call",
            "id": req_id,
            "params": ToolCallParams {
                name: tool_name.to_string(),
                arguments: args,
            },
        });

        tx.unbounded_send(EditorChannel::Send(msg))
            .map_err(|e| format!("ws send failed: {e}"))?;

        let resp = tokio::time::timeout(tokio::time::Duration::from_secs(35), resp_rx)
            .await
            .map_err(|_| format!("tool timeout: {tool_name}"))?
            .map_err(|_| format!("tool cancelled: {tool_name}"))?;

        let mut state = self.state.lock().await;
        state.pending.remove(&req_id);
        resp
    }

    /// Resuelve una respuesta entrante contra un request pendiente.
    /// Tolerante al id del plugin: str(id) del request puede llegar como "1.0".
    pub async fn resolve_response(&self, resp: JsonRpcResponse) -> bool {
        let candidates = id_candidates(&resp.id);
        let mut state = self.state.lock().await;
        for key in &candidates {
            if let Some(tx) = state.pending.remove(key) {
                if let Some(err) = resp.error {
                    let _ = tx.send(Err(err.message.to_string()));
                } else {
                    let _ = tx.send(Ok(resp.result.unwrap_or(Value::Null)));
                }
                return true;
            }
        }
        false
    }

    /// Empuja una notificación al editor (p.ej. para pings).
    pub async fn send_notification(&self, project_path: &str, method: &str, params: Value) {
        let key = normalize_project_path(project_path);
        let state = self.state.lock().await;
        if let Some(h) = state.editors.get(&key) {
            let _ = h.tx.unbounded_send(EditorChannel::Send(json!({
                "jsonrpc": "2.0",
                "method": method,
                "params": params,
            })));
        }
    }
}

/// Genera un id de request único.
fn make_req_id() -> String {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    format!(
        "h{}",
        COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    )
}

/// Normaliza el id de una respuesta: exacto, string, y float-normalizado.
fn id_candidates(id: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let raw = match id {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    out.push(raw.clone());
    // "1.0" -> "1"
    if let Ok(f) = raw.parse::<f64>() {
        if f.fract() == 0.0 {
            out.push(format!("{:.0}", f));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_candidates_normalize_float_strings() {
        let c = id_candidates(&Value::String("1.0".into()));
        assert!(c.contains(&"1.0".to_string()));
        assert!(c.contains(&"1".to_string()));
    }

    #[test]
    fn normalize_same_key() {
        assert_eq!(
            normalize_project_path(r"D:\proj\"),
            normalize_project_path("D:/proj")
        );
    }
}
