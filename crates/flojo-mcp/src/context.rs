use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::Arc;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::sync::RwLock;

#[cfg(feature = "session")]
use crate::session::Session;

/// Volatile in-memory key/value store shared across all handlers.
#[derive(Debug, Clone, Default)]
pub struct State {
    inner: Arc<RwLock<HashMap<String, Value>>>,
}

impl State {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn get<T: DeserializeOwned>(
        &self,
        key: &str,
    ) -> Result<Option<T>, crate::error::ToolError> {
        let data = self.inner.read().await;
        match data.get(key) {
            Some(value) => {
                let typed = serde_json::from_value(value.clone()).map_err(|e| {
                    crate::error::ToolError::internal(format!(
                        "failed to deserialize state value: {e}"
                    ))
                })?;
                Ok(Some(typed))
            }
            None => Ok(None),
        }
    }

    pub async fn get_raw(&self, key: &str) -> Option<Value> {
        self.inner.read().await.get(key).cloned()
    }

    pub async fn set<T: Serialize>(
        &self,
        key: &str,
        value: T,
    ) -> Result<(), crate::error::ToolError> {
        let json_value = serde_json::to_value(value).map_err(|e| {
            crate::error::ToolError::internal(format!("failed to serialize state value: {e}"))
        })?;
        self.inner.write().await.insert(key.to_string(), json_value);
        Ok(())
    }

    pub async fn remove(&self, key: &str) -> Option<Value> {
        self.inner.write().await.remove(key)
    }

    pub async fn keys(&self) -> Vec<String> {
        self.inner.read().await.keys().cloned().collect()
    }
}

/// Typed state shared across all handlers.
///
/// The JSON `State` is fine for data that has to be persisted or inspected, but a server that
/// owns domain state (a scene, a database handle, a renderer) does not want to round trip
/// through JSON on every call. This holds values of any type, keyed by their type, so a tool
/// can reach the state the server owns.
#[derive(Debug, Clone, Default)]
pub struct TypedState {
    inner: Arc<std::sync::RwLock<HashMap<TypeId, Arc<dyn Any + Send + Sync>>>>,
}

impl TypedState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Stores a value, replacing any previous value of the same type.
    pub fn insert<T: Any + Send + Sync>(&self, value: T) {
        let id = TypeId::of::<T>();
        if let Ok(mut guard) = self.inner.write() {
            guard.insert(id, Arc::new(value));
        }
    }

    /// Reads the value of the given type, if the server stored one.
    pub fn get<T: Any + Send + Sync>(&self) -> Option<Arc<T>> {
        let id = TypeId::of::<T>();
        let guard = self.inner.read().ok()?;
        guard
            .get(&id)
            .and_then(|value| Arc::clone(value).downcast::<T>().ok())
    }
}

/// Per-request metadata extracted from the MCP request context.
#[derive(Debug, Clone, Default)]
pub struct RequestInfo {
    pub progress_token: Option<String>,
    pub request_id: Option<rmcp::model::RequestId>,
}

impl RequestInfo {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_progress_token(mut self, token: impl Into<String>) -> Self {
        self.progress_token = Some(token.into());
        self
    }

    pub fn with_request_id(mut self, id: rmcp::model::RequestId) -> Self {
        self.request_id = Some(id);
        self
    }
}

/// Shared context passed to every tool/resource/prompt handler.
///
/// It provides optional persistent storage (`session`), volatile in-memory
/// state (`state`), per-request metadata (`request`), and optional tool-call
/// hooks (`hooks`).
#[derive(Debug, Clone, Default)]
pub struct Context {
    #[cfg(feature = "session")]
    session: Option<Session>,
    state: State,
    typed: TypedState,
    request: RequestInfo,
    progress: Option<crate::progress::ProgressTracker>,
    hooks: crate::hooks::ToolHooks,
}

impl Context {
    pub fn new() -> Self {
        Self::default()
    }

    #[cfg(feature = "session")]
    pub fn with_session(mut self, session: Session) -> Self {
        self.session = Some(session);
        self
    }

    pub fn with_state(mut self, state: State) -> Self {
        self.state = state;
        self
    }

    /// Attaches a typed value to the shared state.
    ///
    /// This is how a server shares its domain state with its tools: the tool receives the
    /// `Context` and asks for the value by type. The value is keyed by its type, so there is
    /// one slot per type.
    pub fn with_typed<T: Any + Send + Sync>(self, value: T) -> Self {
        self.typed.insert(value);
        self
    }

    /// Reads the typed value of the given type, if the server attached one.
    pub fn typed<T: Any + Send + Sync>(&self) -> Option<Arc<T>> {
        self.typed.get::<T>()
    }

    pub fn with_request(mut self, request: RequestInfo) -> Self {
        self.request = request;
        self
    }

    pub fn with_progress_tracker(mut self, tracker: crate::progress::ProgressTracker) -> Self {
        self.progress = Some(tracker);
        self
    }

    /// Attach tool-call hooks to this context.
    pub fn with_hooks(mut self, hooks: crate::hooks::ToolHooks) -> Self {
        self.hooks = hooks;
        self
    }

    /// Access the configured tool-call hooks.
    pub fn hooks(&self) -> &crate::hooks::ToolHooks {
        &self.hooks
    }

    #[cfg(feature = "session")]
    pub fn session(&self) -> Option<&Session> {
        self.session.as_ref()
    }

    #[cfg(feature = "session")]
    pub fn into_session(self) -> Option<Session> {
        self.session
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn request(&self) -> &RequestInfo {
        &self.request
    }

    pub fn is_cancelled(&self) -> bool {
        self.progress
            .as_ref()
            .is_some_and(|tracker| tracker.is_cancelled())
    }

    pub async fn report_progress(
        &self,
        progress: f64,
        total: Option<f64>,
        message: Option<String>,
    ) -> Result<(), crate::error::ServerError> {
        match self.progress.as_ref() {
            Some(tracker) => tracker.report(progress, total, message).await,
            None => Err(crate::error::ServerError::Io(
                "no progress token available for this request".to_string(),
            )),
        }
    }

    /// Build a Context from an MCP `RequestContext`, merging it with an existing server context.
    pub fn from_request_context(
        rmcp_context: &rmcp::service::RequestContext<rmcp::RoleServer>,
        ctx: Context,
    ) -> Context {
        let mut request_info = RequestInfo::new();
        let mut ctx = ctx;
        if let Some(token) = rmcp_context.meta.get_progress_token() {
            request_info = request_info.with_progress_token(format!("{token:?}"));
            let tracker = crate::progress::ProgressTracker::new(
                rmcp_context.ct.clone(),
                rmcp_context.peer.clone(),
                token,
            );
            ctx = ctx.with_progress_tracker(tracker);
        }
        request_info = request_info.with_request_id(rmcp_context.id.clone());
        ctx.with_request(request_info)
    }
}

#[cfg(all(test, feature = "session"))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn state_set_get_roundtrip() {
        let ctx = Context::new();
        ctx.state().set("counter", 42).await.unwrap();
        let value: i32 = ctx.state().get("counter").await.unwrap().unwrap();
        assert_eq!(value, 42);
    }

    #[tokio::test]
    async fn state_remove_key() {
        let ctx = Context::new();
        ctx.state().set("x", 1).await.unwrap();
        assert_eq!(ctx.state().remove("x").await, Some(serde_json::json!(1)));
        assert_eq!(ctx.state().get::<i32>("x").await.unwrap(), None);
    }
}
