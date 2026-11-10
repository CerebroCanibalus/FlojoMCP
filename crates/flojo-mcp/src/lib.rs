pub mod context;
pub mod error;
pub mod hooks;
pub mod http;
pub mod pagination;
pub mod progress;
pub mod prompt;
pub mod resource;
pub mod runtime;
pub mod server;
pub mod server_prompt;
pub mod server_resource;
pub mod tester;
pub mod tool;
pub mod transport_cl;
pub mod types;
pub mod validation;

#[cfg(feature = "ws-server")]
pub mod ws;

#[cfg(feature = "session")]
pub mod session;
#[cfg(feature = "session")]
pub mod session_manager;

pub use async_trait;
pub use inventory;
pub use rmcp;
pub use schemars;
pub use serde;
pub use serde_json;
pub use tokio_util::sync::CancellationToken;

pub mod prelude {
    pub use crate::CancellationToken;
    pub use crate::context::{Context, RequestInfo, State, TypedState};
    pub use crate::error::{ServerError, ToolError};
    pub use crate::hooks::{ToolCallInfo, ToolHooks, estimate_tokens, tokens_estimate};
    #[cfg(feature = "rate-limit")]
    pub use crate::http::{HttpOptions, RateLimitConfig};
    pub use crate::pagination::{
        PageInfo, PageableResult, TreeNode, json_bytes, summarize_tree, truncate_json,
        truncate_string,
    };
    pub use crate::prompt::{assistant_message, user_message};
    pub use crate::resource::text_resource;
    pub use crate::runtime::flojo_run_stdio;
    pub use crate::runtime::flojo_run_stdio_cl;
    #[cfg(feature = "http")]
    pub use crate::runtime::{
        flojo_run_http, flojo_run_http_with_options, flojo_run_http_with_shutdown,
    };
    pub use crate::server::FlojoServer;
    #[cfg(feature = "session")]
    pub use crate::session::Session;
    #[cfg(feature = "session")]
    pub use crate::session_manager::{DEFAULT_SESSION_FILE, SessionManager, session_path};
    pub use crate::tester::FlojoTester;
    pub use crate::tool::{
        FlojoTool, ToolRegistration, content_result, image_content, text_content,
    };
    pub use crate::types::{
        // Bounding boxes
        AABB,
        Basis,
        // Color
        Color,
        GodotArray,
        GodotDict,
        // Variant types
        GodotVariant,
        Plane,
        // Quaternion & Plane
        Quaternion,
        // Rectangles
        Rect2,
        Rect2i,
        // Transforms
        Transform2D,
        Transform3D,
        // Vectors
        Vector2,
        Vector2i,
        Vector3,
        Vector3i,
    };
    #[cfg(feature = "ws-server")]
    pub use crate::ws::{WsError, flojo_run_ws, flojo_run_ws_with_shutdown};
    pub use flojo_macros::{flojo_mcp, prompt, resource, tool};
}

pub use context::{Context, RequestInfo, State};
pub use error::{ServerError, ToolError};
pub use hooks::{ToolCallInfo, ToolHooks, estimate_tokens, tokens_estimate};
pub use pagination::{
    PageInfo, PageableResult, TreeNode, json_bytes, summarize_tree, truncate_json, truncate_string,
};
pub use prompt::{assistant_message, user_message};
pub use resource::text_resource;
pub use runtime::flojo_run_stdio;
pub use runtime::flojo_run_stdio_cl;
#[cfg(feature = "http")]
pub use runtime::{flojo_run_http, flojo_run_http_with_shutdown};
pub use server::FlojoServer;
#[cfg(feature = "session")]
pub use session::Session;
#[cfg(feature = "session")]
pub use session_manager::{DEFAULT_SESSION_FILE, SessionManager, session_path};
pub use tester::FlojoTester;
pub use tool::{FlojoTool, ToolRegistration, content_result, image_content, text_content};
#[cfg(feature = "ws-server")]
pub use ws::{WsError, flojo_run_ws, flojo_run_ws_with_shutdown};
