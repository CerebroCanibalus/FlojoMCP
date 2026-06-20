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

struct PromptArgs {
    name: syn::LitStr,
    description: Option<syn::LitStr>,
}

impl syn::parse::Parse for PromptArgs {
    fn parse(input: syn::parse::ParseStream) -> syn::Result<Self> {
        let mut name = None;
        let mut description = None;

        while !input.is_empty() {
            let ident: syn::Ident = input.parse()?;
            input.parse::<syn::Token![=]>()?;
            match ident.to_string().as_str() {
                "name" => name = Some(input.parse()?),
                "description" => description = Some(input.parse()?),
                _ => {
                    return Err(syn::Error::new_spanned(
                        ident,
                        "unknown attribute; expected `name` or `description`",
                    ));
                }
            }
            if input.peek(syn::Token![,]) {
                input.parse::<syn::Token![,]>()?;
            }
        }

        let name = name.ok_or_else(|| syn::Error::new(input.span(), "missing `name`"))?;

        Ok(Self { name, description })
    }
}

pub fn prompt_macro(args: TokenStream, input: TokenStream) -> TokenStream {
    let args = parse_macro_input!(args as PromptArgs);
    let func = parse_macro_input!(input as ItemFn);

    if func.sig.asyncness.is_none() {
        return syn::Error::new_spanned(&func.sig, "`#[prompt]` functions must be async")
            .to_compile_error()
            .into();
    }

    let func_name = &func.sig.ident;
    let prompt_struct_name = format_ident!("__FlojoPrompt_{}", func_name);
    let params_struct_name = format_ident!("__FlojoPrompt_{}_Params", func_name);

    let prompt_name = &args.name.value();
    let description_tokens = match args.description {
        Some(desc) => {
            let value = desc.value();
            quote! { Some(#value) }
        }
        None => quote! { None },
    };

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
                            "`#[prompt]` only supports simple identifier parameters",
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
                return syn::Error::new_spanned(input, "`#[prompt]` functions cannot take `self`")
                    .to_compile_error()
                    .into();
            }
        }
    }

    let flojo_name = flojo_crate_name();
    let flojo = format_ident!("{}", flojo_name);
    let serde_crate = format!("{flojo_name}::serde");

    let expanded = quote! {
        #func

        #[allow(non_camel_case_types, dead_code)]
        #[derive(#flojo::serde::Deserialize)]
        #[serde(crate = #serde_crate)]
        struct #params_struct_name {
            #(
                #field_names: #field_types,
            )*
        }

        #[allow(non_camel_case_types)]
        struct #prompt_struct_name;

        impl #flojo::prompt::FlojoPrompt for #prompt_struct_name {
            fn name(&self) -> &'static str {
                #prompt_name
            }

            fn description(&self) -> Option<&'static str> {
                #description_tokens
            }

            fn get(&self, args: #flojo::serde_json::Value, ctx: #flojo::Context) -> #flojo::prompt::FlojoPromptFuture {
                ::std::boxed::Box::pin(async move {
                    let params: #params_struct_name = #flojo::serde_json::from_value(args)
                        .map_err(|e| #flojo::ToolError::invalid_params(format!("invalid arguments: {e}")).to_error_data())?;
                    let messages = #func_name(#(#call_args),*)
                        .await
                        .map_err(|e| e.to_error_data())?;
                    Ok(#flojo::rmcp::model::GetPromptResult::new(messages))
                })
            }
        }

        #flojo::inventory::submit! {
            #flojo::prompt::PromptRegistration {
                factory: || ::std::boxed::Box::new(#prompt_struct_name),
            }
        }
    };

    expanded.into()
}
