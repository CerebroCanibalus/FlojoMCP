use rmcp::model::{
    ContentBlock, ErrorData, GetPromptResult, Prompt, ReadResourceResult, Resource,
    ResourceContents, ResourceTemplate, Role, Tool,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::context::Context;
use crate::server::{FlojoServer, call_tool_core, list_tools_core};
use crate::server_prompt::{get_prompt_core, list_prompts_core};
use crate::server_resource::{
    list_resource_templates_core, list_resources_core, read_resource_core,
};

pub struct FlojoTester<S> {
    server: S,
    context: Context,
}

impl<S: FlojoServer> FlojoTester<S> {
    pub fn new(server: S) -> Self {
        Self {
            context: server.context(),
            server,
        }
    }

    pub fn with_context(server: S, context: Context) -> Self {
        Self { server, context }
    }

    pub fn server(&self) -> &S {
        &self.server
    }

    pub fn into_server(self) -> S {
        self.server
    }

    pub fn context(&self) -> &Context {
        &self.context
    }

    pub async fn list_tools(&self) -> Result<Vec<Tool>, ErrorData> {
        Ok(list_tools_core())
    }

    pub async fn call(&self, name: &str, args: impl Serialize) -> Result<Value, ErrorData> {
        let args = value_to_object(serde_json::to_value(args).map_err(|e| {
            ErrorData::internal_error(format!("failed to serialize tool arguments: {e}"), None)
        })?);
        let result = call_tool_core(name.to_string(), args, self.context.clone()).await?;
        call_tool_result_to_value(result)
    }

    pub async fn call_typed<T: DeserializeOwned>(
        &self,
        name: &str,
        args: impl Serialize,
    ) -> Result<T, ErrorData> {
        let value = self.call(name, args).await?;
        serde_json::from_value(value).map_err(|e| {
            ErrorData::internal_error(format!("failed to deserialize tool result: {e}"), None)
        })
    }

    pub async fn list_resources(&self) -> Result<Vec<Resource>, ErrorData> {
        Ok(list_resources_core())
    }

    pub async fn list_resource_templates(&self) -> Result<Vec<ResourceTemplate>, ErrorData> {
        Ok(list_resource_templates_core())
    }

    pub async fn read_resource(&self, uri: &str) -> Result<String, ErrorData> {
        let result = read_resource_core(uri.to_string(), self.context.clone()).await?;
        read_resource_result_to_text(result)
    }

    pub async fn list_prompts(&self) -> Result<Vec<Prompt>, ErrorData> {
        Ok(list_prompts_core())
    }

    pub async fn get_prompt(
        &self,
        name: &str,
        args: impl Serialize,
    ) -> Result<GetPromptResult, ErrorData> {
        let args = value_to_object(serde_json::to_value(args).map_err(|e| {
            ErrorData::internal_error(format!("failed to serialize prompt arguments: {e}"), None)
        })?);
        get_prompt_core(name.to_string(), args, self.context.clone()).await
    }

    pub async fn get_prompt_text(
        &self,
        name: &str,
        args: impl Serialize,
    ) -> Result<Vec<(Role, String)>, ErrorData> {
        let result = self.get_prompt(name, args).await?;
        result
            .messages
            .into_iter()
            .map(|msg| {
                let text = match msg.content {
                    ContentBlock::Text(text) => Ok(text.text),
                    ContentBlock::Resource(resource) => Ok(resource.get_text()),
                    _ => Err(ErrorData::internal_error(
                        "unsupported prompt message content type",
                        None,
                    )),
                }?;
                Ok((msg.role, text))
            })
            .collect()
    }
}

fn value_to_object(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

fn call_tool_result_to_value(result: rmcp::model::CallToolResult) -> Result<Value, ErrorData> {
    if let Some(value) = result.structured_content {
        return Ok(value);
    }

    let first = result.content.into_iter().next().ok_or_else(|| {
        ErrorData::internal_error("tool returned empty content and no structured result", None)
    })?;

    let text = match &first {
        ContentBlock::Text(text) => text.text.clone(),
        _ => {
            return Err(ErrorData::internal_error(
                "tool returned non-text content and no structured result",
                None,
            ));
        }
    };

    serde_json::from_str(&text)
        .map_err(|e| ErrorData::internal_error(format!("tool returned non-JSON text: {e}"), None))
}

fn read_resource_result_to_text(result: ReadResourceResult) -> Result<String, ErrorData> {
    let first = result
        .contents
        .into_iter()
        .next()
        .ok_or_else(|| ErrorData::internal_error("resource returned empty contents", None))?;

    match first {
        ResourceContents::TextResourceContents { text, .. } => Ok(text),
        ResourceContents::BlobResourceContents { .. } => Err(ErrorData::internal_error(
            "resource returned binary content; use read_resource_raw",
            None,
        )),
        // `ResourceContents` is `non_exhaustive`: new variants may appear.
        _ => Err(ErrorData::internal_error(
            "resource returned an unsupported content type",
            None,
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prelude::*;
    use serde_json::json;

    #[flojo_mcp(name = "test-server", version = "1.0.0")]
    struct TestServer;

    #[tool(description = "Add two numbers")]
    async fn add(a: i32, b: i32) -> Result<i32, ToolError> {
        Ok(a + b)
    }

    #[tool(description = "Increment shared counter")]
    async fn increment(ctx: &Context, amount: i32) -> Result<i32, ToolError> {
        let current: i32 = ctx.state().get("counter").await?.unwrap_or(0);
        let next = current + amount;
        ctx.state().set("counter", next).await?;
        Ok(next)
    }

    #[tool(description = "Greet someone")]
    async fn greet(name: String) -> Result<String, ToolError> {
        Ok(format!("Hello, {name}!"))
    }

    #[tool(
        description = "Annotate this tool for the host",
        read_only_hint = true,
        destructive_hint = false,
        idempotent_hint = true,
        open_world_hint = true
    )]
    async fn annotated(query: String) -> Result<String, ToolError> {
        Ok(query)
    }

    #[tool(description = "A tool that declares no hints")]
    async fn bare() -> Result<(), ToolError> {
        Ok(())
    }

    #[resource(uri = "data://users/{id}", name = "User profile")]
    async fn user_profile(uri: String) -> Result<ReadResourceResult, ToolError> {
        let id = uri.strip_prefix("data://users/").unwrap_or(&uri);
        Ok(text_resource(format!("Profile for user {id}"), uri))
    }

    #[prompt(name = "welcome", description = "Welcome a user")]
    async fn welcome(name: String) -> Result<Vec<rmcp::model::PromptMessage>, ToolError> {
        Ok(vec![
            rmcp::model::PromptMessage::new_text(Role::User, format!("Hi, I'm {name}")),
            rmcp::model::PromptMessage::new_text(
                Role::Assistant,
                format!("Welcome to FlojoMCP, {name}!"),
            ),
        ])
    }

    #[tokio::test]
    async fn list_tools_includes_registered_tools() {
        let tester = FlojoTester::new(TestServer::new());
        let tools = tester.list_tools().await.unwrap();
        let names: Vec<_> = tools.iter().map(|t| t.name.to_string()).collect();
        assert!(names.contains(&"add".to_string()));
        assert!(names.contains(&"increment".to_string()));
        assert!(names.contains(&"greet".to_string()));
    }

    #[tokio::test]
    async fn tool_annotations_reach_the_host() {
        let tester = FlojoTester::new(TestServer::new());
        let tools = tester.list_tools().await.unwrap();

        let annotated = tools
            .iter()
            .find(|tool| tool.name == "annotated")
            .expect("annotated tool must be listed");
        let annotations = annotated.annotations.as_ref().expect("annotations");
        assert_eq!(annotations.read_only_hint, Some(true));
        assert_eq!(annotations.destructive_hint, Some(false));
        assert_eq!(annotations.idempotent_hint, Some(true));
        assert_eq!(annotations.open_world_hint, Some(true));
    }

    #[tokio::test]
    async fn tools_without_hints_keep_the_previous_payload() {
        let tester = FlojoTester::new(TestServer::new());
        let tools = tester.list_tools().await.unwrap();

        let bare = tools
            .iter()
            .find(|tool| tool.name == "bare")
            .expect("bare tool must be listed");
        assert!(
            bare.annotations.is_none(),
            "declared tools must stay byte-compatible when they declare no hints"
        );

        let add = tools
            .iter()
            .find(|tool| tool.name == "add")
            .expect("add tool must be listed");
        assert!(
            add.annotations.is_none(),
            "existing tools must keep their shape without an annotations key"
        );
    }

    #[tokio::test]
    async fn call_typed_returns_deserialized_result() {
        let tester = FlojoTester::new(TestServer::new());
        let result: i32 = tester
            .call_typed("add", json!({"a": 2, "b": 3}))
            .await
            .unwrap();
        assert_eq!(result, 5);
    }

    #[tokio::test]
    async fn call_returns_json_value() {
        let tester = FlojoTester::new(TestServer::new());
        let value = tester.call("greet", json!({"name": "Ada"})).await.unwrap();
        assert_eq!(value, "Hello, Ada!");
    }

    #[tokio::test]
    async fn call_missing_tool_returns_error() {
        let tester = FlojoTester::new(TestServer::new());
        let err = tester.call("missing", json!({})).await.unwrap_err();
        assert!(err.message.contains("tool not found"));
    }

    #[tokio::test]
    async fn read_resource_resolves_template() {
        let tester = FlojoTester::new(TestServer::new());
        let text = tester.read_resource("data://users/42").await.unwrap();
        assert_eq!(text, "Profile for user 42");
    }

    #[tokio::test]
    async fn list_prompts_includes_registered_prompts() {
        let tester = FlojoTester::new(TestServer::new());
        let prompts = tester.list_prompts().await.unwrap();
        assert!(prompts.iter().any(|p| p.name == "welcome"));
    }

    #[tokio::test]
    async fn get_prompt_text_returns_messages() {
        let tester = FlojoTester::new(TestServer::new());
        let messages = tester
            .get_prompt_text("welcome", json!({"name": "Grace"}))
            .await
            .unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].1, "Hi, I'm Grace");
        assert_eq!(messages[1].1, "Welcome to FlojoMCP, Grace!");
    }

    #[tokio::test]
    async fn context_state_is_shared_across_tool_calls() {
        let tester = FlojoTester::new(TestServer::new());
        let first: i32 = tester
            .call_typed("increment", json!({"amount": 3}))
            .await
            .unwrap();
        assert_eq!(first, 3);
        let second: i32 = tester
            .call_typed("increment", json!({"amount": 2}))
            .await
            .unwrap();
        assert_eq!(second, 5);
    }

    /// A server that owns domain state, the common case for a real one.
    #[flojo_mcp(name = "stateful-server", version = "1.0.0")]
    struct StatefulServer {
        counter: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    }

    #[tool(description = "Add to the counter the server owns")]
    async fn add_to_counter(ctx: &Context, amount: i32) -> Result<i32, ToolError> {
        // The tool reaches the state the server owns through the context.
        let counter = ctx
            .typed::<std::sync::Arc<std::sync::atomic::AtomicUsize>>()
            .ok_or_else(|| ToolError::internal("the server did not publish its state"))?;
        let previous = counter.fetch_add(amount as usize, std::sync::atomic::Ordering::SeqCst);
        Ok((previous + amount as usize) as i32)
    }

    #[tokio::test]
    async fn a_tool_can_reach_the_state_the_server_owns() {
        let counter = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(10));
        let server = StatefulServer::new(counter.clone());
        let tester = FlojoTester::new(server);
        let result: i32 = tester
            .call_typed("add_to_counter", json!({"amount": 5}))
            .await
            .unwrap();
        assert_eq!(result, 15);
        // The state is shared: the second call sees the first one's effect.
        let again: i32 = tester
            .call_typed("add_to_counter", json!({"amount": 5}))
            .await
            .unwrap();
        assert_eq!(again, 20);
        // And the server itself holds the same state.
        assert_eq!(counter.load(std::sync::atomic::Ordering::SeqCst), 20);
    }
}
