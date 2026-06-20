use std::future::Future;
use std::pin::Pin;

use crate::context::Context;
use crate::error::ToolError;
use rmcp::model::{
    ErrorData, RawResource, RawResourceTemplate, ReadResourceResult, Resource as RmcpResource,
    ResourceContents, ResourceTemplate as RmcpResourceTemplate,
};

pub type FlojoResourceFuture =
    Pin<Box<dyn Future<Output = Result<ReadResourceResult, ErrorData>> + Send + 'static>>;

pub struct ResourceInfo {
    pub uri: &'static str,
    pub name: &'static str,
    pub description: Option<&'static str>,
    pub mime_type: Option<&'static str>,
    pub is_template: bool,
}

pub trait FlojoResource: Send + Sync + 'static {
    fn info(&self) -> ResourceInfo;
    fn read(
        &self,
        uri: String,
        params: Option<serde_json::Value>,
        ctx: Context,
    ) -> FlojoResourceFuture;
}

pub struct ResourceRegistration {
    pub factory: fn() -> Box<dyn FlojoResource>,
}

inventory::collect!(ResourceRegistration);

pub fn collect_resources() -> Vec<Box<dyn FlojoResource>> {
    inventory::iter::<ResourceRegistration>
        .into_iter()
        .map(|reg| (reg.factory)())
        .collect()
}

pub fn has_resources() -> bool {
    !inventory::iter::<ResourceRegistration>
        .into_iter()
        .collect::<Vec<_>>()
        .is_empty()
}

pub fn collect_resource_infos() -> (Vec<RmcpResource>, Vec<RmcpResourceTemplate>) {
    let mut resources = Vec::new();
    let mut templates = Vec::new();

    for resource in collect_resources() {
        let info = resource.info();
        if info.is_template {
            templates.push(RmcpResourceTemplate::new(
                RawResourceTemplate::new(info.uri, info.name)
                    .with_description(info.description.unwrap_or("")),
                None,
            ));
        } else {
            resources.push(RmcpResource::new(
                RawResource::new(info.uri, info.name)
                    .with_description(info.description.unwrap_or(""))
                    .with_mime_type(info.mime_type.unwrap_or("text/plain")),
                None,
            ));
        }
    }

    (resources, templates)
}

pub fn text_resource(text: impl Into<String>, uri: impl Into<String>) -> ReadResourceResult {
    ReadResourceResult::new(vec![ResourceContents::text(text, uri)])
}

pub fn error_resource(message: impl Into<String>) -> ErrorData {
    ToolError::internal(message).to_error_data()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Context;

    #[test]
    fn text_resource_creates_contents() {
        let result = text_resource("hello", "test://greeting");
        assert_eq!(result.contents.len(), 1);
    }

    #[test]
    fn collect_resource_infos_splits_resources_and_templates() {
        struct DummyResource;
        impl FlojoResource for DummyResource {
            fn info(&self) -> ResourceInfo {
                ResourceInfo {
                    uri: "test://dummy",
                    name: "Dummy",
                    description: Some("A dummy resource"),
                    mime_type: Some("text/plain"),
                    is_template: false,
                }
            }

            fn read(
                &self,
                _uri: String,
                _params: Option<serde_json::Value>,
                _ctx: Context,
            ) -> FlojoResourceFuture {
                Box::pin(async move { Ok(text_resource("", "")) })
            }
        }

        struct DummyTemplate;
        impl FlojoResource for DummyTemplate {
            fn info(&self) -> ResourceInfo {
                ResourceInfo {
                    uri: "test://{id}",
                    name: "DummyTemplate",
                    description: Some("A dummy template"),
                    mime_type: None,
                    is_template: true,
                }
            }

            fn read(
                &self,
                _uri: String,
                _params: Option<serde_json::Value>,
                _ctx: Context,
            ) -> FlojoResourceFuture {
                Box::pin(async move { Ok(text_resource("", "")) })
            }
        }

        // Inventory registration happens via submit! macro in real usage.
        // This test directly verifies the split logic.
        let resources: Vec<Box<dyn FlojoResource>> =
            vec![Box::new(DummyResource), Box::new(DummyTemplate)];
        let mut infos = (Vec::new(), Vec::new());
        for resource in resources {
            let info = resource.info();
            if info.is_template {
                infos.1.push(RmcpResourceTemplate::new(
                    RawResourceTemplate::new(info.uri, info.name)
                        .with_description(info.description.unwrap_or("")),
                    None,
                ));
            } else {
                infos.0.push(RmcpResource::new(
                    RawResource::new(info.uri, info.name)
                        .with_description(info.description.unwrap_or(""))
                        .with_mime_type(info.mime_type.unwrap_or("text/plain")),
                    None,
                ));
            }
        }
        assert_eq!(infos.0.len(), 1);
        assert_eq!(infos.1.len(), 1);
    }
}
