pub mod context;
pub mod error;
pub mod http;
pub mod progress;
pub mod prompt;
pub mod resource;
pub mod runtime;
pub mod server;
pub mod server_prompt;
pub mod server_resource;
pub mod tester;
pub mod tool;
pub mod transport;
pub mod validation;

#[cfg(feature = "session")]
pub mod session;

pub use async_trait;
pub use inventory;
pub use rmcp;
pub use schemars;
pub use serde;
pub use serde_json;
pub use tokio_util::sync::CancellationToken;

pub mod prelude {
    pub use crate::CancellationToken;
    pub use crate::context::{Context, RequestInfo, State};
    pub use crate::error::{ServerError, ToolError};
    #[cfg(feature = "rate-limit")]
    pub use crate::http::{HttpOptions, RateLimitConfig};
    pub use crate::prompt::{assistant_message, user_message};
    pub use crate::resource::text_resource;
    pub use crate::runtime::{flojo_run_stdio, flojo_run_stdio_ndjson};
    #[cfg(feature = "http")]
    pub use crate::runtime::{
        flojo_run_http, flojo_run_http_with_options, flojo_run_http_with_shutdown,
    };
    pub use crate::server::FlojoServer;
    #[cfg(feature = "session")]
    pub use crate::session::Session;
    pub use crate::tester::FlojoTester;
    pub use crate::tool::{FlojoTool, ToolRegistration};
    pub use flojo_macros::{flojo_mcp, prompt, resource, tool};
}

pub use context::{Context, RequestInfo, State};
pub use error::{ServerError, ToolError};
pub use prompt::{assistant_message, user_message};
pub use resource::text_resource;
pub use runtime::{flojo_run_stdio, flojo_run_stdio_ndjson};
#[cfg(feature = "http")]
pub use runtime::{flojo_run_http, flojo_run_http_with_shutdown};
pub use server::FlojoServer;
#[cfg(feature = "session")]
pub use session::Session;
pub use tester::FlojoTester;
pub use tool::{FlojoTool, ToolRegistration};
