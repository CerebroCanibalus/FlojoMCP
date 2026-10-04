use proc_macro::TokenStream;
use proc_macro_crate::{FoundCrate, crate_name};
use quote::{format_ident, quote};
use syn::{FnArg, ItemFn, Pat, PatType, Type, parse_macro_input};

fn flojo_crate_name() -> String {
    match crate_name("flojo-mcp").expect("flojo-mcp should be present in Cargo.toml") {
        FoundCrate::Itself => "crate".to_string(),
        FoundCrate::Name(name) => name,
    }
}

fn is_context_type(ty: &Type) -> bool {
    match ty {
        Type::Reference(type_ref) => is_context_path(&type_ref.elem),
        _ => is_context_path(ty),
    }
}

fn is_context_path(ty: &Type) -> bool {
    if let Type::Path(type_path) = ty {
        if let Some(last) = type_path.path.segments.last() {
            return last.ident == "Context";
        }
    }
    false
}

struct ToolArgs {
    name: Option<syn::LitStr>,
    description: Option<syn::LitStr>,
    read_only_hint: Option<syn::LitBool>,
    destructive_hint: Option<syn::LitBool>,
    idempotent_hint: Option<syn::LitBool>,
    open_world_hint: Option<syn::LitBool>,
}

impl syn::parse::Parse for ToolArgs {
    fn parse(input: syn::parse::ParseStream) -> syn::Result<Self> {
        let mut args = ToolArgs {
            name: None,
            description: None,
            read_only_hint: None,
            destructive_hint: None,
            idempotent_hint: None,
            open_world_hint: None,
        };

        while !input.is_empty() {
            let ident: syn::Ident = input.parse()?;
            input.parse::<syn::Token![=]>()?;
            match ident.to_string().as_str() {
                "name" => args.name = Some(input.parse()?),
                "description" => args.description = Some(input.parse()?),
                "read_only_hint" => args.read_only_hint = Some(input.parse()?),
                "destructive_hint" => args.destructive_hint = Some(input.parse()?),
                "idempotent_hint" => args.idempotent_hint = Some(input.parse()?),
                "open_world_hint" => args.open_world_hint = Some(input.parse()?),
                _ => {
                    return Err(syn::Error::new_spanned(
                        ident,
                        "unknown attribute; expected `name`, `description`, `read_only_hint`, `destructive_hint`, `idempotent_hint` or `open_world_hint`",
                    ));
                }
            }
            if input.peek(syn::Token![,]) {
                input.parse::<syn::Token![,]>()?;
            }
        }

        Ok(args)
    }
}

pub fn tool_macro(args: TokenStream, input: TokenStream) -> TokenStream {
    let args = parse_macro_input!(args as ToolArgs);
    let func = parse_macro_input!(input as ItemFn);

    if func.sig.asyncness.is_none() {
        return syn::Error::new_spanned(&func.sig, "`#[tool]` functions must be async")
            .to_compile_error()
            .into();
    }

    let func_name = &func.sig.ident;
    let tool_struct_name = format_ident!("__FlojoTool_{}", func_name);
    let params_struct_name = format_ident!("__FlojoTool_{}_Params", func_name);

    let tool_name = args
        .name
        .as_ref()
        .map(|l| l.value())
        .unwrap_or_else(|| func_name.to_string());

    let description_tokens = match args.description {
        Some(desc) => {
            let value = desc.value();
            quote! { Some(#value) }
        }
        None => quote! { None },
    };

    // Collect declared hints first; the tokens are assembled once the flojo
    // crate identifier is known.
    let mut annotation_calls = Vec::new();
    if let Some(value) = args.read_only_hint {
        annotation_calls.push(quote! { annotations = annotations.read_only(#value); });
    }
    if let Some(value) = args.destructive_hint {
        annotation_calls.push(quote! { annotations = annotations.destructive(#value); });
    }
    if let Some(value) = args.idempotent_hint {
        annotation_calls.push(quote! { annotations = annotations.idempotent(#value); });
    }
    if let Some(value) = args.open_world_hint {
        annotation_calls.push(quote! { annotations = annotations.open_world(#value); });
    }

    let mut field_names = Vec::new();
    let mut field_types = Vec::new();
    let mut call_args = Vec::new();

    for input in &func.sig.inputs {
        match input {
            FnArg::Typed(PatType { pat, ty, .. }) => {
                let name = match pat.as_ref() {
                    Pat::Ident(ident) => &ident.ident,
                    _ => {
                        return syn::Error::new_spanned(
                            pat,
                            "`#[tool]` only supports simple identifier parameters",
                        )
                        .to_compile_error()
                        .into();
                    }
                };
                if is_context_type(ty) {
                    if matches!(ty.as_ref(), Type::Reference(_)) {
                        call_args.push(quote! { &ctx });
                    } else {
                        call_args.push(quote! { ctx.clone() });
                    }
                } else {
                    field_names.push(name.clone());
                    field_types.push(ty.clone());
                    call_args.push(quote! { params.#name });
                }
            }
            FnArg::Receiver(_) => {
                return syn::Error::new_spanned(input, "`#[tool]` functions cannot take `self`")
                    .to_compile_error()
                    .into();
            }
        }
    }

    let flojo_name = flojo_crate_name();
    let flojo = format_ident!("{}", flojo_name);
    let serde_crate = format!("{flojo_name}::serde");
    let schemars_crate = format!("{flojo_name}::schemars");

    // Tools that declare no hints keep the previous payload shape.
    let annotations_tokens = if annotation_calls.is_empty() {
        quote! { None }
    } else {
        quote! {
            {
                let mut annotations = #flojo::rmcp::model::ToolAnnotations::new();
                #(#annotation_calls)*
                Some(annotations)
            }
        }
    };

    let expanded = quote! {
        #func

        #[allow(non_camel_case_types, dead_code)]
        #[derive(#flojo::serde::Deserialize, #flojo::schemars::JsonSchema)]
        #[serde(crate = #serde_crate)]
        #[schemars(crate = #schemars_crate)]
        struct #params_struct_name {
            #(
                #field_names: #field_types,
            )*
        }

        #[allow(non_camel_case_types)]
        struct #tool_struct_name;

        impl #flojo::FlojoTool for #tool_struct_name {
            fn name(&self) -> &'static str {
                #tool_name
            }

            fn description(&self) -> Option<&'static str> {
                #description_tokens
            }

            fn annotations(&self) -> Option<#flojo::rmcp::model::ToolAnnotations> {
                #annotations_tokens
            }

            fn input_schema(&self) -> #flojo::rmcp::model::JsonObject {
                let schema = #flojo::schemars::schema_for!(#params_struct_name);
                let value = #flojo::serde_json::to_value(schema).unwrap_or_default();
                value.as_object().cloned().unwrap_or_default()
            }

            fn call(&self, args: #flojo::serde_json::Value, ctx: #flojo::Context) -> #flojo::tool::FlojoToolFuture {
                ::std::boxed::Box::pin(async move {
                    let params: #params_struct_name = #flojo::serde_json::from_value(args)
                        .map_err(|e| #flojo::ToolError::invalid_params(format!("invalid arguments: {e}")).to_error_data())?;
                    let result = #func_name(#(#call_args),*)
                        .await
                        .map_err(|e| e.to_error_data())?;
                    let value = #flojo::serde_json::to_value(result)
                        .map_err(|e| #flojo::ToolError::internal(format!("failed to serialize result: {e}")).to_error_data())?;
                    #flojo::tool::value_to_result(value)
                })
            }
        }

        #flojo::inventory::submit! {
            #flojo::tool::ToolRegistration {
                factory: || ::std::boxed::Box::new(#tool_struct_name),
            }
        }
    };

    expanded.into()
}
