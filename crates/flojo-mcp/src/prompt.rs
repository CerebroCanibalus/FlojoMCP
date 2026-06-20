use std::future::Future;
use std::pin::Pin;

use rmcp::model::{ErrorData, GetPromptResult, Prompt, PromptMessage, PromptMessageRole};

use crate::context::Context;

pub type FlojoPromptFuture =
    Pin<Box<dyn Future<Output = Result<GetPromptResult, ErrorData>> + Send + 'static>>;

pub trait FlojoPrompt: Send + Sync + 'static {
    fn name(&self) -> &'static str;
    fn description(&self) -> Option<&'static str>;
    fn get(&self, args: serde_json::Value, ctx: Context) -> FlojoPromptFuture;
}

pub struct PromptRegistration {
    pub factory: fn() -> Box<dyn FlojoPrompt>,
}

inventory::collect!(PromptRegistration);

pub fn collect_prompts() -> Vec<Box<dyn FlojoPrompt>> {
    inventory::iter::<PromptRegistration>
        .into_iter()
        .map(|reg| (reg.factory)())
        .collect()
}

pub fn collect_prompt_infos() -> Vec<Prompt> {
    collect_prompts()
        .into_iter()
        .map(|prompt| {
            Prompt::new(
                prompt.name(),
                Some(prompt.description().unwrap_or("")),
                None,
            )
        })
        .collect()
}

pub fn has_prompts() -> bool {
    !inventory::iter::<PromptRegistration>
        .into_iter()
        .collect::<Vec<_>>()
        .is_empty()
}

pub fn user_message(text: impl Into<String>) -> PromptMessage {
    PromptMessage::new_text(PromptMessageRole::User, text)
}

pub fn assistant_message(text: impl Into<String>) -> PromptMessage {
    PromptMessage::new_text(PromptMessageRole::Assistant, text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Context;

    #[test]
    fn user_and_assistant_messages_have_correct_roles() {
        let user = user_message("hi");
        let assistant = assistant_message("hello");
        assert!(matches!(user.role, PromptMessageRole::User));
        assert!(matches!(assistant.role, PromptMessageRole::Assistant));
    }

    #[test]
    fn collect_prompt_infos_builds_prompts() {
        struct DummyPrompt;
        impl FlojoPrompt for DummyPrompt {
            fn name(&self) -> &'static str {
                "dummy"
            }
            fn description(&self) -> Option<&'static str> {
                Some("A dummy prompt")
            }
            fn get(&self, _args: serde_json::Value, _ctx: Context) -> FlojoPromptFuture {
                Box::pin(async move { Ok(GetPromptResult::new(vec![user_message("ok")])) })
            }
        }

        let prompts: Vec<Box<dyn FlojoPrompt>> = vec![Box::new(DummyPrompt)];
        let infos: Vec<Prompt> = prompts
            .into_iter()
            .map(|prompt| {
                Prompt::new(
                    prompt.name(),
                    Some(prompt.description().unwrap_or("")),
                    None,
                )
            })
            .collect();
        assert_eq!(infos.len(), 1);
        assert_eq!(infos[0].name, "dummy");
    }
}
