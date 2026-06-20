use rmcp::model::{
    CallToolRequestParams, CallToolResult, Implementation, ListToolsResult, PaginatedRequestParams,
    ServerCapabilities, ServerInfo, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer};
use serde_json::Value;
use tracing::Instrument;

use crate::context::Context;
use crate::resource::has_resources;
use crate::tool::{collect_tool_infos, collect_tools};
use crate::validation::validate_against_schema;

pub trait FlojoServer: Clone + Send + Sync + rmcp::ServerHandler + 'static {
    fn name() -> &'static str;
    fn version() -> &'static str;
    fn instructions() -> Option<&'static str>;
    fn context(&self) -> Context;
}

pub fn server_info(
    name: &'static str,
    version: &'static str,
    instructions: Option<&'static str>,
) -> ServerInfo {
    let capabilities = if has_resources() {
        ServerCapabilities::builder()
            .enable_tools()
            .enable_resources()
            .build()
    } else {
        ServerCapabilities::builder().enable_tools().build()
    };
    let info = ServerInfo::new(capabilities).with_server_info(Implementation::new(name, version));
    match instructions {
        Some(inst) => info.with_instructions(inst),
        None => info,
    }
}

pub async fn list_tools(
    _request: Option<PaginatedRequestParams>,
    _context: RequestContext<RoleServer>,
) -> Result<ListToolsResult, ErrorData> {
    Ok(ListToolsResult::with_all_items(list_tools_core()))
}

pub async fn call_tool(
    request: CallToolRequestParams,
    context: RequestContext<RoleServer>,
    server: &impl FlojoServer,
) -> Result<CallToolResult, ErrorData> {
    let ctx = Context::from_request_context(&context, server.context());
    call_tool_core(
        request.name.to_string(),
        request.arguments.unwrap_or_default(),
        ctx,
    )
    .await
}

pub fn list_tools_core() -> Vec<Tool> {
    collect_tool_infos()
}

pub async fn call_tool_core(
    name: String,
    args: serde_json::Map<String, Value>,
    ctx: Context,
) -> Result<CallToolResult, ErrorData> {
    let span = tracing::info_span!("flojo.tool.call", tool.name = %name);
    async {
        let tools = collect_tools();
        let tool = tools
            .into_iter()
            .find(|tool| tool.name() == name)
            .ok_or_else(|| {
                tracing::warn!(tool.name = %name, "tool not found");
                ErrorData::new(
                    rmcp::model::ErrorCode::INVALID_PARAMS,
                    format!("tool not found: {name}"),
                    None,
                )
            })?;

        let args_value = Value::Object(args);
        validate_against_schema(&args_value, &tool.input_schema())?;

        tool.call(args_value, ctx).await
    }
    .instrument(span)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone)]
    #[allow(dead_code)]
    struct DummyServer;

    impl FlojoServer for DummyServer {
        fn name() -> &'static str {
            "dummy"
        }
        fn version() -> &'static str {
            "1.0.0"
        }
        fn instructions() -> Option<&'static str> {
            None
        }
        fn context(&self) -> Context {
            Context::new()
        }
    }

    impl rmcp::ServerHandler for DummyServer {
        fn get_info(&self) -> ServerInfo {
            server_info(Self::name(), Self::version(), Self::instructions())
        }
    }

    #[test]
    fn server_info_has_tools_capability() {
        let info = server_info("test", "1.0.0", None);
        assert!(info.capabilities.tools.is_some());
    }
}
