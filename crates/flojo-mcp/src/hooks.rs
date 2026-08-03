//! Tool-call hooks and token estimation.
//!
//! Hooks give servers observability and control over tool execution without
//! touching individual tools:
//!
//! - [`ToolHooks`] with optional pre/post callbacks.
//! - [`estimate_tokens`] / [`tokens_estimate`] — cheap token budget estimates
//!   for result payloads (used by visual tools and truncation strategies).

use serde::Serialize;
use serde_json::Value;
use std::sync::Arc;

use crate::error::ServerError;

/// Metadata passed to pre/post hooks for a single tool call.
#[derive(Debug, Clone)]
pub struct ToolCallInfo {
    /// Tool name.
    pub name: String,
    /// Raw arguments (unvalidated).
    pub arguments: Value,
    /// Elapsed time of the tool call in milliseconds (post-hook only).
    pub elapsed_ms: Option<u64>,
    /// Estimated tokens of the tool result (post-hook only).
    pub result_tokens: Option<usize>,
    /// Whether the call failed (post-hook only).
    pub failed: bool,
}

/// Pre-hook: runs before a tool executes. Returning an error aborts the call.
pub type PreHook = Arc<dyn Fn(&ToolCallInfo) -> Result<(), ServerError> + Send + Sync + 'static>;

/// Post-hook: runs after a tool completes (success or error). Cannot abort.
pub type PostHook = Arc<dyn Fn(&ToolCallInfo) + Send + Sync + 'static>;

/// Hooks for tool calls. All optional; servers enable what they need.
#[derive(Clone, Default)]
pub struct ToolHooks {
    pre: Vec<PreHook>,
    post: Vec<PostHook>,
}

impl std::fmt::Debug for ToolHooks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolHooks")
            .field("pre_hooks", &self.pre.len())
            .field("post_hooks", &self.post.len())
            .finish()
    }
}

impl ToolHooks {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a pre-hook. Multiple pre-hooks run in registration order; the
    /// first error aborts the tool call.
    pub fn on_call<F>(mut self, hook: F) -> Self
    where
        F: Fn(&ToolCallInfo) -> Result<(), ServerError> + Send + Sync + 'static,
    {
        self.pre.push(Arc::new(hook));
        self
    }

    /// Register a post-hook (logging, metrics, token accounting).
    pub fn on_result<F>(mut self, hook: F) -> Self
    where
        F: Fn(&ToolCallInfo) + Send + Sync + 'static,
    {
        self.post.push(Arc::new(hook));
        self
    }

    /// Run pre-hooks; returns the first error if any.
    pub(crate) fn run_pre(&self, info: &ToolCallInfo) -> Result<(), ServerError> {
        for hook in &self.pre {
            hook(info)?;
        }
        Ok(())
    }

    /// Run post-hooks (never fails).
    pub(crate) fn run_post(&self, info: &ToolCallInfo) {
        for hook in &self.post {
            hook(info);
        }
    }
}

/// Estimate the token count of a JSON value.
///
/// Heuristic: ~4 characters per token (common approximation), with a JSON
/// structural overhead of 1 token per object/array boundary. Good enough for
/// budget decisions; not an exact tokenizer.
pub fn estimate_tokens(value: &Value) -> usize {
    let chars = value.to_string().len();
    let chars_tokens = chars / 4;
    let structural = count_boundaries(value);
    chars_tokens + structural
}

/// Estimate tokens for a serializable value.
pub fn tokens_estimate<T: Serialize>(value: &T) -> usize {
    match serde_json::to_value(value) {
        Ok(v) => estimate_tokens(&v),
        Err(_) => 0,
    }
}

fn count_boundaries(value: &Value) -> usize {
    match value {
        Value::Array(items) => 1 + items.iter().map(count_boundaries).sum::<usize>(),
        Value::Object(map) => {
            let entries = map
                .iter()
                .map(|(k, v)| k.len() / 4 + count_boundaries(v))
                .sum::<usize>();
            1 + entries
        }
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn hooks_pre_aborts_call() {
        let hooks = ToolHooks::new().on_call(|info| {
            if info.name == "forbidden" {
                Err(ServerError::Io("blocked".into()))
            } else {
                Ok(())
            }
        });

        let ok_info = ToolCallInfo {
            name: "allowed".into(),
            arguments: json!({}),
            elapsed_ms: None,
            result_tokens: None,
            failed: false,
        };
        assert!(hooks.run_pre(&ok_info).is_ok());

        let bad_info = ToolCallInfo {
            name: "forbidden".into(),
            arguments: json!({}),
            elapsed_ms: None,
            result_tokens: None,
            failed: false,
        };
        assert!(hooks.run_pre(&bad_info).is_err());
    }

    #[test]
    fn hooks_post_runs_for_success() {
        let called = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = called.clone();
        let hooks = ToolHooks::new().on_result(move |info| {
            if info.name == "tracked" && info.elapsed_ms.is_some() {
                flag.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        });

        let info = ToolCallInfo {
            name: "tracked".into(),
            arguments: json!({}),
            elapsed_ms: Some(12),
            result_tokens: Some(50),
            failed: false,
        };
        hooks.run_post(&info);
        assert!(called.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[test]
    fn estimate_tokens_scales_with_size() {
        let small = json!({"a": 1});
        let large = json!({"payload": vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10]});
        assert!(estimate_tokens(&large) > estimate_tokens(&small));
    }

    #[test]
    fn estimate_tokens_small_object_nonzero() {
        let value = json!({"x": 1});
        assert!(estimate_tokens(&value) >= 2);
    }

    #[test]
    fn tokens_estimate_serializable() {
        #[derive(Serialize)]
        struct S {
            name: String,
        }
        let s = S {
            name: "hola".to_string(),
        };
        assert!(tokens_estimate(&s) > 0);
    }
}
