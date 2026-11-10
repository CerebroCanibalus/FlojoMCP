use rmcp::model::{
    ListResourceTemplatesResult, ListResourcesResult, PaginatedRequestParams,
    ReadResourceRequestParams, ReadResourceResponse, ReadResourceResult, Resource,
    ResourceTemplate,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData as McpError, RoleServer};
use tracing::Instrument;

use crate::context::Context;
use crate::resource::{collect_resource_infos, collect_resources};

pub async fn list_resources(
    _request: Option<PaginatedRequestParams>,
    _context: RequestContext<RoleServer>,
) -> Result<ListResourcesResult, McpError> {
    Ok(ListResourcesResult::with_all_items(list_resources_core()))
}

pub async fn list_resource_templates(
    _request: Option<PaginatedRequestParams>,
    _context: RequestContext<RoleServer>,
) -> Result<ListResourceTemplatesResult, McpError> {
    Ok(ListResourceTemplatesResult::with_all_items(
        list_resource_templates_core(),
    ))
}

pub async fn read_resource(
    request: ReadResourceRequestParams,
    context: RequestContext<RoleServer>,
    server: &impl crate::server::FlojoServer,
) -> Result<ReadResourceResponse, McpError> {
    let ctx = Context::from_request_context(&context, server.context());
    let result = read_resource_core(request.uri.to_string(), ctx).await?;
    // rmcp 3.x wraps the result in a response that can also carry a long running task.
    Ok(ReadResourceResponse::from(result))
}

pub fn list_resources_core() -> Vec<Resource> {
    let (resources, _) = collect_resource_infos();
    resources
}

pub fn list_resource_templates_core() -> Vec<ResourceTemplate> {
    let (_, templates) = collect_resource_infos();
    templates
}

pub async fn read_resource_core(uri: String, ctx: Context) -> Result<ReadResourceResult, McpError> {
    let span = tracing::info_span!("flojo.resource.read", resource.uri = %uri);
    async {
        let resources = collect_resources();

        let resource = resources
            .into_iter()
            .find(|r| {
                let info = r.info();
                info.uri == uri || (info.is_template && match_template(info.uri, &uri))
            })
            .ok_or_else(|| {
                tracing::warn!(resource.uri = %uri, "resource not found");
                McpError::resource_not_found(format!("resource not found: {uri}"), None)
            })?;

        resource.read(uri, None, ctx).await
    }
    .instrument(span)
    .await
}

fn match_template(template: &str, uri: &str) -> bool {
    let template_parts: Vec<&str> = template.split('/').collect();
    let uri_parts: Vec<&str> = uri.split('/').collect();

    if template_parts.len() != uri_parts.len() {
        return false;
    }

    template_parts
        .iter()
        .zip(uri_parts.iter())
        .all(|(t, u)| t.starts_with('{') && t.ends_with('}') || t == u)
}
