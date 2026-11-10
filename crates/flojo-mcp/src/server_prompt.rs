use rmcp::model::{
    GetPromptRequestParams, GetPromptResponse, GetPromptResult, ListPromptsResult,
    PaginatedRequestParams, Prompt,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData as McpError, RoleServer};
use serde_json::{Map, Value};
use tracing::Instrument;

use crate::context::Context;
use crate::prompt::{collect_prompt_infos, collect_prompts};

pub async fn list_prompts(
    _request: Option<PaginatedRequestParams>,
    _context: RequestContext<RoleServer>,
) -> Result<ListPromptsResult, McpError> {
    Ok(ListPromptsResult::with_all_items(list_prompts_core()))
}

pub async fn get_prompt(
    request: GetPromptRequestParams,
    context: RequestContext<RoleServer>,
    server: &impl crate::server::FlojoServer,
) -> Result<GetPromptResponse, McpError> {
    let ctx = Context::from_request_context(&context, server.context());
    let result = get_prompt_core(
        request.name.to_string(),
        request.arguments.unwrap_or_default(),
        ctx,
    )
    .await?;
    // rmcp 3.x wraps the result in a response that can also carry a long running task.
    Ok(GetPromptResponse::from(result))
}

pub fn list_prompts_core() -> Vec<Prompt> {
    collect_prompt_infos()
}

pub async fn get_prompt_core(
    name: String,
    args: Map<String, Value>,
    ctx: Context,
) -> Result<GetPromptResult, McpError> {
    let span = tracing::info_span!("flojo.prompt.get", prompt.name = %name);
    async {
        let prompts = collect_prompts();
        let prompt = prompts
            .into_iter()
            .find(|p| p.name() == name)
            .ok_or_else(|| {
                tracing::warn!(prompt.name = %name, "prompt not found");
                McpError::invalid_params(format!("prompt not found: {name}"), None)
            })?;

        prompt.get(Value::Object(args), ctx).await
    }
    .instrument(span)
    .await
}
