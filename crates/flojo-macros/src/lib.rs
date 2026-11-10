use proc_macro::TokenStream;
use proc_macro_crate::{FoundCrate, crate_name};
use quote::{format_ident, quote};
use syn::{ItemStruct, parse_macro_input};

mod prompt;
mod resource;
mod tool;

fn flojo_crate_name() -> String {
    match crate_name("flojo-mcp").expect("flojo-mcp should be present in Cargo.toml") {
        FoundCrate::Itself => "crate".to_string(),
        FoundCrate::Name(name) => name,
    }
}

#[proc_macro_attribute]
pub fn tool(args: TokenStream, input: TokenStream) -> TokenStream {
    tool::tool_macro(args, input)
}

#[proc_macro_attribute]
pub fn resource(args: TokenStream, input: TokenStream) -> TokenStream {
    resource::resource_macro(args, input)
}

#[proc_macro_attribute]
pub fn prompt(args: TokenStream, input: TokenStream) -> TokenStream {
    prompt::prompt_macro(args, input)
}

struct FlojoMcpArgs {
    name: syn::LitStr,
    version: syn::LitStr,
    instructions: Option<syn::LitStr>,
}

impl syn::parse::Parse for FlojoMcpArgs {
    fn parse(input: syn::parse::ParseStream) -> syn::Result<Self> {
        let mut name = None;
        let mut version = None;
        let mut instructions = None;

        while !input.is_empty() {
            let ident: syn::Ident = input.parse()?;
            input.parse::<syn::Token![=]>()?;
            match ident.to_string().as_str() {
                "name" => name = Some(input.parse()?),
                "version" => version = Some(input.parse()?),
                "instructions" => instructions = Some(input.parse()?),
                _ => {
                    return Err(syn::Error::new_spanned(
                        ident,
                        "unknown attribute; expected `name`, `version`, or `instructions`",
                    ));
                }
            }
            if input.peek(syn::Token![,]) {
                input.parse::<syn::Token![,]>()?;
            }
        }

        let name = name.ok_or_else(|| syn::Error::new(input.span(), "missing `name`"))?;
        let version = version.ok_or_else(|| syn::Error::new(input.span(), "missing `version`"))?;

        Ok(Self {
            name,
            version,
            instructions,
        })
    }
}

#[proc_macro_attribute]
pub fn flojo_mcp(args: TokenStream, input: TokenStream) -> TokenStream {
    let args = parse_macro_input!(args as FlojoMcpArgs);
    let item = parse_macro_input!(input as ItemStruct);

    let struct_name = &item.ident;
    let struct_vis = &item.vis; // preserve pub/private visibility

    // A server usually owns some domain state: a scene, a database handle, a config. The
    // macro keeps those fields and adds the shared `context` next to them, so a server does
    // not have to hide its state in a global just to satisfy the framework.
    let fields = match &item.fields {
        syn::Fields::Named(named) => named.named.iter().collect::<Vec<_>>(),
        syn::Fields::Unit => Vec::new(),
        syn::Fields::Unnamed(_) => {
            return syn::Error::new_spanned(
                item,
                "`#[flojo_mcp]` supports unit structs and structs with named fields, \
                 but not tuple structs",
            )
            .to_compile_error()
            .into();
        }
    };

    let field_names: Vec<&syn::Ident> = fields
        .iter()
        .map(|f| f.ident.as_ref().expect("named field"))
        .collect();
    let field_types: Vec<&syn::Type> = fields.iter().map(|f| &f.ty).collect();

    let name = &args.name.value();
    let version = &args.version.value();
    let instructions = args.instructions.as_ref().map(|l| l.value());

    let instructions_tokens = if let Some(inst) = instructions {
        quote! { Some(#inst) }
    } else {
        quote! { None }
    };

    let flojo_name = flojo_crate_name();
    let flojo = format_ident!("{}", flojo_name);

    // `quote!` allows a single interpolated variable per repetition, so the parameter list
    // is built beforehand.
    let params: Vec<proc_macro2::TokenStream> = field_names
        .iter()
        .zip(field_types.iter())
        .map(|(field_name, field_type)| {
            quote! { #field_name: #field_type }
        })
        .collect();

    // The defaults for `Default::default()` are built beforehand for the same reason: a
    // repetition needs an interpolated variable to know its length.
    let defaults: Vec<proc_macro2::TokenStream> = field_names
        .iter()
        .map(|_| quote! { ::core::default::Default::default() })
        .collect();
    let _ = &defaults;

    // `Default` only makes sense for a unit struct: a server with state cannot invent it.
    let default_impl = if fields.is_empty() {
        quote! {
            impl Default for #struct_name {
                fn default() -> Self {
                    Self::new()
                }
            }
        }
    } else {
        quote! {}
    };

    let expanded = quote! {
        #[derive(Clone)]
        #struct_vis struct #struct_name {
            #(#fields,)*
            pub context: #flojo::Context,
        }

        impl #struct_name {
            /// Builds the server with its own state.
            ///
            /// Every field is also published to the shared context under its own type, so a
            /// tool can reach the state the server owns with `ctx.typed::<T>()`.
            pub fn new(#(#params),*) -> Self {
                let mut context = #flojo::Context::default();
                #(context = context.with_typed(#field_names.clone());)*
                Self {
                    #(#field_names,)*
                    context,
                }
            }
        }

        #default_impl

        impl #flojo::FlojoServer for #struct_name {
            fn name() -> &'static str {
                #name
            }

            fn version() -> &'static str {
                #version
            }

            fn instructions() -> Option<&'static str> {
                #instructions_tokens
            }

            fn context(&self) -> #flojo::Context {
                self.context.clone()
            }
        }

        impl #flojo::rmcp::ServerHandler for #struct_name {
            fn get_info(&self) -> #flojo::rmcp::model::ServerConfig {
                #flojo::server::server_info(
                    <#struct_name as #flojo::FlojoServer>::name(),
                    <#struct_name as #flojo::FlojoServer>::version(),
                    <#struct_name as #flojo::FlojoServer>::instructions(),
                )
            }

            fn list_tools(
                &self,
                request: Option<#flojo::rmcp::model::PaginatedRequestParams>,
                context: #flojo::rmcp::service::RequestContext<#flojo::rmcp::RoleServer>,
            ) -> impl ::std::future::Future<Output = Result<#flojo::rmcp::model::ListToolsResult, #flojo::rmcp::model::ErrorData>>
                + #flojo::rmcp::service::MaybeSendFuture
                + '_
            {
                #flojo::server::list_tools(request, context)
            }

            fn call_tool(
                &self,
                request: #flojo::rmcp::model::CallToolRequestParams,
                context: #flojo::rmcp::service::RequestContext<#flojo::rmcp::RoleServer>,
            ) -> impl ::std::future::Future<Output = Result<#flojo::rmcp::model::CallToolResponse, #flojo::rmcp::model::ErrorData>>
                + #flojo::rmcp::service::MaybeSendFuture
                + '_
            {
                #flojo::server::call_tool(request, context, self)
            }

            fn list_resources(
                &self,
                request: Option<#flojo::rmcp::model::PaginatedRequestParams>,
                context: #flojo::rmcp::service::RequestContext<#flojo::rmcp::RoleServer>,
            ) -> impl ::std::future::Future<Output = Result<#flojo::rmcp::model::ListResourcesResult, #flojo::rmcp::model::ErrorData>>
                + #flojo::rmcp::service::MaybeSendFuture
                + '_
            {
                #flojo::server_resource::list_resources(request, context)
            }

            fn list_resource_templates(
                &self,
                request: Option<#flojo::rmcp::model::PaginatedRequestParams>,
                context: #flojo::rmcp::service::RequestContext<#flojo::rmcp::RoleServer>,
            ) -> impl ::std::future::Future<Output = Result<#flojo::rmcp::model::ListResourceTemplatesResult, #flojo::rmcp::model::ErrorData>>
                + #flojo::rmcp::service::MaybeSendFuture
                + '_
            {
                #flojo::server_resource::list_resource_templates(request, context)
            }

            fn read_resource(
                &self,
                request: #flojo::rmcp::model::ReadResourceRequestParams,
                context: #flojo::rmcp::service::RequestContext<#flojo::rmcp::RoleServer>,
            ) -> impl ::std::future::Future<Output = Result<#flojo::rmcp::model::ReadResourceResponse, #flojo::rmcp::model::ErrorData>>
                + #flojo::rmcp::service::MaybeSendFuture
                + '_
            {
                #flojo::server_resource::read_resource(request, context, self)
            }

            fn list_prompts(
                &self,
                request: Option<#flojo::rmcp::model::PaginatedRequestParams>,
                context: #flojo::rmcp::service::RequestContext<#flojo::rmcp::RoleServer>,
            ) -> impl ::std::future::Future<Output = Result<#flojo::rmcp::model::ListPromptsResult, #flojo::rmcp::model::ErrorData>>
                + #flojo::rmcp::service::MaybeSendFuture
                + '_
            {
                #flojo::server_prompt::list_prompts(request, context)
            }

            fn get_prompt(
                &self,
                request: #flojo::rmcp::model::GetPromptRequestParams,
                context: #flojo::rmcp::service::RequestContext<#flojo::rmcp::RoleServer>,
            ) -> impl ::std::future::Future<Output = Result<#flojo::rmcp::model::GetPromptResponse, #flojo::rmcp::model::ErrorData>>
                + #flojo::rmcp::service::MaybeSendFuture
                + '_
            {
                #flojo::server_prompt::get_prompt(request, context, self)
            }
        }
    };

    expanded.into()
}
