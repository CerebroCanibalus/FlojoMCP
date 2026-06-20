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

struct ResourceArgs {
    uri: syn::LitStr,
    name: Option<syn::LitStr>,
    description: Option<syn::LitStr>,
    mime_type: Option<syn::LitStr>,
}

impl syn::parse::Parse for ResourceArgs {
    fn parse(input: syn::parse::ParseStream) -> syn::Result<Self> {
        let mut uri = None;
        let mut name = None;
        let mut description = None;
        let mut mime_type = None;

        while !input.is_empty() {
            let ident: syn::Ident = input.parse()?;
            input.parse::<syn::Token![=]>()?;
            match ident.to_string().as_str() {
                "uri" => uri = Some(input.parse()?),
                "name" => name = Some(input.parse()?),
                "description" => description = Some(input.parse()?),
                "mime_type" => mime_type = Some(input.parse()?),
                _ => {
                    return Err(syn::Error::new_spanned(
                        ident,
                        "unknown attribute; expected `uri`, `name`, `description`, or `mime_type`",
                    ));
                }
            }
            if input.peek(syn::Token![,]) {
                input.parse::<syn::Token![,]>()?;
            }
        }

        let uri = uri.ok_or_else(|| syn::Error::new(input.span(), "missing `uri`"))?;

        Ok(Self {
            uri,
            name,
            description,
            mime_type,
        })
    }
}

pub fn resource_macro(args: TokenStream, input: TokenStream) -> TokenStream {
    let args = parse_macro_input!(args as ResourceArgs);
    let func = parse_macro_input!(input as ItemFn);

    if func.sig.asyncness.is_none() {
        return syn::Error::new_spanned(&func.sig, "`#[resource]` functions must be async")
            .to_compile_error()
            .into();
    }

    let func_name = &func.sig.ident;
    let resource_struct_name = format_ident!("__FlojoResource_{}", func_name);

    let uri = &args.uri.value();
    let is_template = uri.contains('{');
    let resource_name = args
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
    let mime_type_tokens = match args.mime_type {
        Some(mt) => {
            let value = mt.value();
            quote! { Some(#value) }
        }
        None => quote! { None },
    };

    let flojo_name = flojo_crate_name();
    let flojo = format_ident!("{}", flojo_name);

    let mut call_args = Vec::new();
    for input in &func.sig.inputs {
        match input {
            FnArg::Typed(PatType { pat, ty, .. }) => {
                let name = match pat.as_ref() {
                    Pat::Ident(ident) => &ident.ident,
                    _ => {
                        return syn::Error::new_spanned(
                            pat,
                            "`#[resource]` only supports simple identifier parameters",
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
                    call_args.push(quote! { #name });
                }
            }
            FnArg::Receiver(_) => {
                return syn::Error::new_spanned(
                    input,
                    "`#[resource]` functions cannot take `self`",
                )
                .to_compile_error()
                .into();
            }
        }
    }

    let expanded = quote! {
        #func

        #[allow(non_camel_case_types)]
        struct #resource_struct_name;

        impl #flojo::resource::FlojoResource for #resource_struct_name {
            fn info(&self) -> #flojo::resource::ResourceInfo {
                #flojo::resource::ResourceInfo {
                    uri: #uri,
                    name: #resource_name,
                    description: #description_tokens,
                    mime_type: #mime_type_tokens,
                    is_template: #is_template,
                }
            }

            fn read(&self, uri: String, _params: Option<#flojo::serde_json::Value>, ctx: #flojo::Context) -> #flojo::resource::FlojoResourceFuture {
                ::std::boxed::Box::pin(async move {
                    let result = #func_name(#(#call_args),*).await.map_err(|e| e.to_error_data())?;
                    Ok(result)
                })
            }
        }

        #flojo::inventory::submit! {
            #flojo::resource::ResourceRegistration {
                factory: || ::std::boxed::Box::new(#resource_struct_name),
            }
        }
    };

    expanded.into()
}
