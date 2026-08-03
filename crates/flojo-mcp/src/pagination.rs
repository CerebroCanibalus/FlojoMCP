//! Pagination and truncation helpers for large results.
//!
//! MCP tools frequently return large payloads (scene trees, logs, database
//! dumps). These helpers give agents control over response size:
//!
//! - [`truncate_json`] caps a `serde_json::Value` at a byte budget, trimming
//!   long strings and dropping tail elements while preserving structure.
//! - [`PageableResult`] is a self-describing paginated envelope.
//! - [`summarize_tree`] renders a node tree as a compact ASCII outline.

use serde::Serialize;
use serde_json::Value;

/// Result of truncating a JSON value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TruncatedValue {
    /// The truncated value.
    pub value: Value,
    /// Whether truncation actually trimmed anything.
    pub truncated: bool,
    /// Byte length of the original serialized value.
    pub original_bytes: usize,
    /// Byte length of the truncated serialized value.
    pub truncated_bytes: usize,
}

/// Byte size of a serialized JSON value.
pub fn json_bytes(value: &Value) -> usize {
    value.to_string().len()
}

/// Truncate a string to `max_chars`, appending an ellipsis when cut.
pub fn truncate_string(s: &str, max_chars: usize) -> (String, bool) {
    if s.chars().count() <= max_chars {
        (s.to_string(), false)
    } else {
        let truncated: String = s.chars().take(max_chars).collect();
        (format!("{truncated}..."), true)
    }
}

/// Truncate a JSON value to fit within roughly `max_bytes` when serialized.
///
/// Strategy (preserving structure):
/// 1. Long strings are trimmed to a per-string budget.
/// 2. Array/object tail elements are dropped until the value fits.
/// 3. `max_bytes = 0` means "no limit" (pass-through).
pub fn truncate_json(value: Value, max_bytes: usize) -> TruncatedValue {
    let original_bytes = json_bytes(&value);
    if max_bytes == 0 || original_bytes <= max_bytes {
        return TruncatedValue {
            value,
            truncated: false,
            original_bytes,
            truncated_bytes: original_bytes,
        };
    }

    // First pass: trim long strings so we don't have to re-walk for byte size.
    let string_budget = (max_bytes / 8).max(64);
    let trimmed = trim_strings(value, string_budget);

    if json_bytes(&trimmed) <= max_bytes {
        let truncated_bytes = json_bytes(&trimmed);
        return TruncatedValue {
            value: trimmed,
            truncated: true,
            original_bytes,
            truncated_bytes,
        };
    }

    // Second pass: drop tail elements from containers until we fit.
    let final_value = trim_tail(trimmed, max_bytes);
    TruncatedValue {
        truncated_bytes: json_bytes(&final_value),
        truncated: true,
        original_bytes,
        value: final_value,
    }
}

/// Recursively trim long strings in a JSON value to `max_chars`.
fn trim_strings(value: Value, max_chars: usize) -> Value {
    match value {
        Value::String(s) => {
            let (trimmed, _) = truncate_string(&s, max_chars);
            Value::String(trimmed)
        }
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .map(|v| trim_strings(v, max_chars))
                .collect(),
        ),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(k, v)| (k, trim_strings(v, max_chars)))
                .collect(),
        ),
        other => other,
    }
}

/// Recursively drop tail elements from arrays/objects until the value fits in
/// `max_bytes`. Prefers dropping array tails (scene children, logs) over
/// object fields.
fn trim_tail(value: Value, max_bytes: usize) -> Value {
    if json_bytes(&value) <= max_bytes {
        return value;
    }
    match value {
        Value::Array(items) => {
            let mut i = items.len();
            loop {
                if i == 0 {
                    return Value::Array(Vec::new());
                }
                i -= 1;
                let candidate: Vec<Value> = items[..i]
                    .iter()
                    .map(|v| trim_tail(v.clone(), max_bytes))
                    .collect();
                let mut next = Value::Array(candidate);
                if i < items.len() {
                    next.as_array_mut()
                        .expect("array")
                        .push(Value::String("[...]".into()));
                }
                if json_bytes(&next) <= max_bytes {
                    return next;
                }
            }
        }
        Value::Object(map) => {
            let mut next = serde_json::Map::new();
            for (k, v) in map {
                let trimmed = trim_tail(v, max_bytes);
                let trial: serde_json::Map<String, Value> = next.clone();
                let mut trial_map = trial;
                trial_map.insert(k.clone(), trimmed.clone());
                let trial_value = Value::Object(trial_map);
                if json_bytes(&trial_value) <= max_bytes {
                    next.insert(k, trimmed);
                } else if next.is_empty() {
                    next.insert(k, trimmed);
                    break;
                } else {
                    break;
                }
            }
            Value::Object(next)
        }
        other => other,
    }
}

/// A self-describing paginated result envelope.
///
/// Serializes as:
/// ```json
/// {
///   "items": [...],
///   "page": {"offset": 0, "limit": 50, "total": 137, "hasMore": true}
/// }
/// ```
#[derive(Debug, Clone, Serialize)]
pub struct PageableResult<T: Serialize> {
    pub items: Vec<T>,
    pub page: PageInfo,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageInfo {
    pub offset: usize,
    pub limit: usize,
    pub total: usize,
    pub has_more: bool,
}

impl<T: Serialize + Clone> PageableResult<T> {
    /// Paginate a full collection.
    pub fn from_slice(items: &[T], offset: usize, limit: usize) -> Self {
        let total = items.len();
        let end = (offset + limit).min(total);
        let page_items = if offset >= total {
            Vec::new()
        } else {
            items[offset..end].to_vec()
        };
        Self {
            items: page_items,
            page: PageInfo {
                offset,
                limit,
                total,
                has_more: end < total,
            },
        }
    }

    /// Paginate an owned collection.
    pub fn from_vec(items: Vec<T>, offset: usize, limit: usize) -> Self {
        Self::from_slice(&items, offset, limit)
    }
}

/// A node in a tree that can be summarized (e.g. a Godot scene node).
#[derive(Debug, Clone)]
pub struct TreeNode {
    pub name: String,
    pub kind: Option<String>,
    pub children: Vec<TreeNode>,
}

impl TreeNode {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            kind: None,
            children: Vec::new(),
        }
    }

    pub fn with_kind(name: impl Into<String>, kind: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            kind: Some(kind.into()),
            children: Vec::new(),
        }
    }

    pub fn push(&mut self, child: TreeNode) {
        self.children.push(child);
    }
}

/// Render a tree as a compact ASCII outline.
///
/// - `max_depth`: how deep to descend (1 = root only).
/// - `max_children`: how many children to show per node before collapsing.
/// - `collapsed` is appended to nodes with hidden children.
pub fn summarize_tree(root: &TreeNode, max_depth: usize, max_children: usize) -> String {
    let mut out = String::new();
    render_node(root, 0, max_depth, max_children, &mut out);
    out
}

fn render_node(
    node: &TreeNode,
    depth: usize,
    max_depth: usize,
    max_children: usize,
    out: &mut String,
) {
    let indent = "  ".repeat(depth);
    let label = match &node.kind {
        Some(kind) => format!("{} [{}]", node.name, kind),
        None => node.name.clone(),
    };
    if depth >= max_depth {
        out.push_str(&format!("{indent}{label} ({})\n", node.children.len()));
        return;
    }

    if node.children.is_empty() {
        out.push_str(&format!("{indent}{label}\n"));
        return;
    }

    let shown = node.children.len().min(max_children);
    let hidden = node.children.len().saturating_sub(shown);
    out.push_str(&format!("{indent}{label}\n"));
    for child in &node.children[..shown] {
        render_node(child, depth + 1, max_depth, max_children, out);
    }
    if hidden > 0 {
        out.push_str(&format!("{}  ... (+{hidden} more)\n", indent));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn truncate_string_cuts_long_input() {
        let (trimmed, cut) = truncate_string("abcdefghij", 5);
        assert!(cut);
        assert!(trimmed.starts_with("abcde"));
        assert!(trimmed.ends_with("..."));
    }

    #[test]
    fn truncate_string_short_passthrough() {
        let (trimmed, cut) = truncate_string("abc", 10);
        assert!(!cut);
        assert_eq!(trimmed, "abc");
    }

    #[test]
    fn truncate_json_small_value_passthrough() {
        let value = json!({"a": 1, "b": [1, 2, 3]});
        let result = truncate_json(value.clone(), 0);
        assert!(!result.truncated);
        assert_eq!(result.value, value);
    }

    #[test]
    fn truncate_json_trim_long_string() {
        let long = "x".repeat(500);
        let value = json!({"msg": long, "keep": 42});
        let result = truncate_json(value, 128);
        assert!(result.truncated);
        assert_eq!(result.value["keep"], 42);
        let msg = result.value["msg"].as_str().unwrap();
        assert!(msg.len() < 500);
    }

    #[test]
    fn truncate_json_drops_array_tail() {
        let value: Value = (0..100).map(|i| json!(i)).collect();
        let result = truncate_json(value, 200);
        assert!(result.truncated);
        let arr = result.value.as_array().unwrap();
        assert!(arr.len() < 100);
    }

    #[test]
    fn pageable_result_paginates_correctly() {
        let items: Vec<i32> = (0..10).collect();
        let page = PageableResult::from_slice(&items, 0, 3);
        assert_eq!(page.items, vec![0, 1, 2]);
        assert_eq!(page.page.total, 10);
        assert!(page.page.has_more);
    }

    #[test]
    fn pageable_result_empty_offset() {
        let items: Vec<i32> = vec![1, 2, 3];
        let page = PageableResult::from_slice(&items, 5, 2);
        assert!(page.items.is_empty());
        assert!(!page.page.has_more);
    }

    #[test]
    fn pageable_result_serializes_with_page_info() {
        let items = vec![json!({"x": 1})];
        let page = PageableResult::from_vec(items, 0, 10);
        let value = serde_json::to_value(&page).unwrap();
        assert_eq!(value["page"]["total"], 1);
        assert_eq!(value["page"]["hasMore"], false);
    }

    #[test]
    fn summarize_tree_basic() {
        let mut root = TreeNode::with_kind("Level", "Node2D");
        let mut player = TreeNode::with_kind("Player", "CharacterBody2D");
        player.push(TreeNode::with_kind("Sprite", "Sprite2D"));
        root.push(player);
        root.push(TreeNode::with_kind("Camera", "Camera2D"));

        let text = summarize_tree(&root, 10, 10);
        assert!(text.contains("Level [Node2D]"));
        assert!(text.contains("Player [CharacterBody2D]"));
        assert!(text.contains("Sprite [Sprite2D]"));
    }

    #[test]
    fn summarize_tree_collapses_children() {
        let mut root = TreeNode::new("Root");
        for i in 0..10 {
            root.push(TreeNode::new(format!("Child{i}")));
        }
        let text = summarize_tree(&root, 2, 3);
        assert!(text.contains("+7 more"), "got: {text}");
    }

    #[test]
    fn summarize_tree_depth_limit_counts_children() {
        let mut root = TreeNode::new("Root");
        let mut a = TreeNode::new("A");
        a.push(TreeNode::new("B"));
        root.push(a);
        let text = summarize_tree(&root, 1, 10);
        assert!(text.contains("A (1)"), "got: {text}");
        assert!(!text.contains("B"));
    }
}
