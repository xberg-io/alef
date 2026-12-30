use crate::codegen::naming::{node_type_name, to_node_name};
use heck::{ToPascalCase, ToSnakeCase};

/// napi-rs drives every `async fn` on its own Tokio runtime, whose threads have the default 2 MiB
/// stack, so a deep consumer future aborts the Node process. Install one with 16 MiB threads.
pub(in crate::backends::napi::gen_bindings) fn gen_async_runtime_init() -> String {
    crate::backends::napi::template_env::render("async_runtime_init.rs.jinja", crate::alef_context! {})
}

/// Helper for calls on `Arc<std::sync::Mutex<_>>` handles, whose futures are not `Send`.
pub(in crate::backends::napi::gen_bindings) fn gen_run_local_helper() -> String {
    crate::backends::napi::template_env::render("run_local_helper.rs.jinja", crate::alef_context! {})
}

/// The wrapper's parameter type and the core type it converts into. A primitive has no `Js` class.
fn param_types(param_type: &str, core_crate: &str) -> (String, String) {
    let primitive = match param_type {
        "bool" | "i8" | "i16" | "i32" | "u8" | "u16" | "u32" | "f32" | "f64" | "String" => Some(param_type),
        "i64" => Some("AlefNapiInt64"),
        "u64" => Some("AlefNapiUint64"),
        "usize" => Some("AlefNapiUsize"),
        _ => None,
    };
    match primitive {
        Some(wrapper) => (wrapper.to_string(), param_type.to_string()),
        None if param_type.contains("::") => (format!("Js{param_type}"), param_type.to_string()),
        None => (format!("Js{param_type}"), format!("{core_crate}::{param_type}")),
    }
}

/// The 64-bit wrappers are newtypes over the core type; everything else converts.
fn core_conversion(name: &str, wrapper: &str, core_type: &str) -> String {
    let value = if wrapper.starts_with("AlefNapi") {
        format!("{name}.0")
    } else {
        format!("{name}.into()")
    };
    format!("    let core_{name}: {core_type} = {value};")
}

/// Rust parameters, core conversions and core call arguments of an adapter's wrapper.
fn adapter_params(
    adapter: &crate::core::config::AdapterConfig,
    core_crate: &str,
    types: &[crate::core::ir::TypeDef],
    enums: &[crate::core::ir::EnumDef],
) -> (Vec<String>, Vec<String>, String) {
    let owner_type = adapter.owner_type.as_deref().unwrap_or_default();
    let js_owner_type = format!("Js{owner_type}");

    if adapter.request_type.is_some() && adapter.params.len() == 1 {
        let param = &adapter.params[0];
        let param_ty_name = &param.ty;
        let ir_type = types.iter().find(|t| &t.name == param_ty_name);

        if let Some(ty_def) = ir_type {
            if ty_def.has_default {
                if let Some(first_field) = ty_def.fields.first() {
                    let field_name = &first_field.name;
                    let unwrapped_type = match &first_field.ty {
                        crate::core::ir::TypeRef::Optional(inner) => inner.as_ref(),
                        other => other,
                    };
                    let field_js_type = match unwrapped_type {
                        crate::core::ir::TypeRef::String => "String",
                        crate::core::ir::TypeRef::Bytes => "JsBytes",
                        crate::core::ir::TypeRef::Vec(inner) => match inner.as_ref() {
                            crate::core::ir::TypeRef::String => "Vec<String>",
                            crate::core::ir::TypeRef::Primitive(p) => {
                                use crate::core::ir::PrimitiveType;
                                match p {
                                    PrimitiveType::I32 => "Vec<i32>",
                                    PrimitiveType::I64 => "Vec<AlefNapiInt64>",
                                    PrimitiveType::F64 => "Vec<f64>",
                                    PrimitiveType::Bool => "Vec<bool>",
                                    PrimitiveType::U8 => "Vec<u8>",
                                    PrimitiveType::U64 => "Vec<AlefNapiUint64>",
                                    _ => "Vec<String>",
                                }
                            }
                            _ => "Vec<String>",
                        },
                        crate::core::ir::TypeRef::Primitive(p) => {
                            use crate::core::ir::PrimitiveType;
                            match p {
                                PrimitiveType::I32 => "i32",
                                PrimitiveType::I64 => "AlefNapiInt64",
                                PrimitiveType::F64 => "f64",
                                PrimitiveType::Bool => "bool",
                                PrimitiveType::U8 => "u8",
                                PrimitiveType::U32 => "u32",
                                PrimitiveType::U64 => "AlefNapiUint64",
                                PrimitiveType::Usize => "AlefNapiUsize",
                                _ => "String",
                            }
                        }
                        _ => "String",
                    };

                    let param_parts = vec![
                        format!("engine: &{js_owner_type}"),
                        format!("{field_name}: {field_js_type}"),
                    ];

                    let js_struct_name = format!("Js{param_ty_name}");
                    let is_field_optional_in_js =
                        crate::backends::napi::napi_field_is_optional(first_field, ty_def, enums)
                            && !matches!(&first_field.ty, crate::core::ir::TypeRef::Optional(_));
                    let wrapped_field_value = if is_field_optional_in_js {
                        format!("Some({})", field_name)
                    } else {
                        field_name.clone()
                    };
                    let core_var_name = format!("core_{}", param_ty_name.to_snake_case());
                    let default_spread = if ty_def.fields.len() > 1 {
                        ", ..Default::default()"
                    } else {
                        ""
                    };
                    let param_conversions = vec![format!(
                        "    let {core_var_name}: {core_crate}::{param_ty_name} = {js_struct_name} {{ {field_name}: {wrapped_field_value}{default_spread} }}.into();",
                        core_var_name = core_var_name,
                        param_ty_name = param_ty_name,
                        js_struct_name = js_struct_name,
                        field_name = field_name,
                        core_crate = core_crate,
                        default_spread = default_spread,
                    )];

                    let core_params = core_var_name;

                    (param_parts, param_conversions, core_params)
                } else {
                    let mut param_parts = vec![format!("engine: &{js_owner_type}")];
                    let mut param_conversions = Vec::new();
                    for param in &adapter.params {
                        let param_name = &param.name;
                        let param_type = &param.ty;
                        let (js_type, core_type) = param_types(param_type, core_crate);
                        param_parts.push(format!("{param_name}: {js_type}"));
                        param_conversions.push(core_conversion(param_name, &js_type, &core_type));
                    }
                    let core_params_list = adapter
                        .params
                        .iter()
                        .map(|p| format!("core_{}", p.name))
                        .collect::<Vec<_>>()
                        .join(", ");
                    (param_parts, param_conversions, core_params_list)
                }
            } else {
                let mut param_parts = vec![format!("engine: &{js_owner_type}")];
                let mut param_conversions = Vec::new();
                for param in &adapter.params {
                    let param_name = &param.name;
                    let param_type = &param.ty;
                    let (js_type, core_type) = param_types(param_type, core_crate);
                    param_parts.push(format!("{param_name}: {js_type}"));
                    param_conversions.push(core_conversion(param_name, &js_type, &core_type));
                }
                let core_params_list = adapter
                    .params
                    .iter()
                    .map(|p| format!("core_{}", p.name))
                    .collect::<Vec<_>>()
                    .join(", ");
                (param_parts, param_conversions, core_params_list)
            }
        } else {
            let mut param_parts = vec![format!("engine: &{js_owner_type}")];
            let mut param_conversions = Vec::new();
            for param in &adapter.params {
                let param_name = &param.name;
                let param_type = &param.ty;
                let (js_type, core_type) = param_types(param_type, core_crate);
                param_parts.push(format!("{param_name}: {js_type}"));
                param_conversions.push(core_conversion(param_name, &js_type, &core_type));
            }
            let core_params_list = adapter
                .params
                .iter()
                .map(|p| format!("core_{}", p.name))
                .collect::<Vec<_>>()
                .join(", ");
            (param_parts, param_conversions, core_params_list)
        }
    } else {
        let mut param_parts = vec![format!("engine: &{js_owner_type}")];
        let mut param_conversions = Vec::new();

        for param in &adapter.params {
            let param_name = &param.name;
            let param_type = &param.ty;
            let (js_type, core_type) = param_types(param_type, core_crate);
            param_parts.push(format!("{param_name}: {js_type}"));
            param_conversions.push(core_conversion(param_name, &js_type, &core_type));
        }

        let core_params_list = adapter
            .params
            .iter()
            .map(|p| format!("core_{}", p.name))
            .collect::<Vec<_>>()
            .join(", ");

        (param_parts, param_conversions, core_params_list)
    }
}

/// `index.d.ts` declarations of the module-level functions [`gen_adapter_wrapper`] exports.
pub(in crate::backends::napi::gen_bindings) fn gen_adapter_declarations(
    adapters: &[crate::core::config::AdapterConfig],
    types: &[crate::core::ir::TypeDef],
    enums: &[crate::core::ir::EnumDef],
    bigint: bool,
) -> String {
    adapters
        .iter()
        .filter(|adapter| {
            matches!(adapter.pattern, crate::core::config::AdapterPattern::Streaming) && adapter.owner_type.is_some()
        })
        .map(|adapter| {
            // Only the parameter list is used, which does not depend on the core crate name.
            let (params, _, _) = adapter_params(adapter, "core", types, enums);
            let params: Vec<String> = params
                .iter()
                .filter_map(|param| param.split_once(": "))
                .map(|(name, ty)| format!("{}: {}", to_node_name(name), declared_type(ty, bigint)))
                .collect();
            format!(
                "\nexport declare function {}({}): Promise<{}Iterator>;\n",
                to_node_name(&adapter.name),
                params.join(", "),
                adapter.name.to_pascal_case()
            )
        })
        .collect()
}

/// The TypeScript spelling of a Rust wrapper parameter type chosen by [`adapter_params`].
fn declared_type(rust: &str, bigint: bool) -> String {
    if let Some(item) = rust.strip_prefix("Vec<").and_then(|inner| inner.strip_suffix('>')) {
        return format!("Array<{}>", declared_type(item, bigint));
    }
    match rust.trim_start_matches('&') {
        "String" => "string".to_string(),
        "bool" => "boolean".to_string(),
        "JsBytes" => "Uint8Array".to_string(),
        "i8" | "i16" | "i32" | "u8" | "u16" | "u32" | "f32" | "f64" | "AlefNapiInt64" | "AlefNapiUsize" => {
            "number".to_string()
        }
        "AlefNapiUint64" if bigint => "bigint".to_string(),
        "AlefNapiUint64" => "number".to_string(),
        named => node_type_name(named.strip_prefix("Js").unwrap_or(named)).to_string(),
    }
}

/// Emit a module-level wrapper function for an adapter (streaming method).
pub(in crate::backends::napi::gen_bindings) fn gen_adapter_wrapper(
    adapter: &crate::core::config::AdapterConfig,
    core_crate: &str,
    types: &[crate::core::ir::TypeDef],
    enums: &[crate::core::ir::EnumDef],
    inputs: Option<&crate::backends::napi::gen_bindings::containers::ContainerContext>,
) -> anyhow::Result<String> {
    use crate::core::config::AdapterPattern;

    let adapter_name = &adapter.name;
    let js_name = to_node_name(adapter_name);
    let owner_type = adapter.owner_type.as_deref().unwrap_or_else(|| {
        panic!(
            "napi adapter `{adapter_name}`: streaming adapter requires `owner_type` in `[[adapters]]` config (the Rust handle type that owns the streaming method)"
        )
    });

    let (param_parts, param_conversions, core_params_list) = adapter_params(adapter, core_crate, types, enums);

    let param_conversions = param_conversions
        .into_iter()
        .map(|conversion| {
            let affected = adapter.params.iter().find(|parameter| {
                let name = parameter.ty.rsplit("::").next().unwrap_or(&parameter.ty);
                inputs.is_some_and(|inputs| inputs.is_fallible(&crate::core::ir::TypeRef::Named(name.to_string())))
                    && (conversion.contains(&format!("core_{}:", parameter.name))
                        || conversion.contains(&format!("core_{}:", name.to_snake_case())))
            });
            match affected {
                Some(parameter) => conversion.replace(
                    ".into();",
                    &format!(
                        ".try_into(){}?;",
                        crate::backends::napi::gen_bindings::inputs::invalid_input(&parameter.ty)
                    ),
                ),
                None => conversion,
            }
        })
        .collect::<Vec<_>>();

    Ok(match &adapter.pattern {
        AdapterPattern::Streaming => {
            let item_type_name = adapter.item_type.as_deref().unwrap_or("Item");
            let return_iterator_type = format!("{}Iterator", adapter_name.to_pascal_case());

            let conversions_code = if param_conversions.is_empty() {
                String::new()
            } else {
                format!("{}\n", param_conversions.join("\n"))
            };

            let locked = types
                .iter()
                .any(|t| t.name == owner_type && crate::codegen::generators::type_needs_mutex(t));
            let method_call_inner = if locked {
                crate::adapters::rust_callable::locked_receiver_call(&adapter.core_path, "inner", &core_params_list)?
            } else {
                crate::adapters::rust_callable::receiver_call(&adapter.core_path, "inner", "&inner", &core_params_list)?
            };

            // See `src/adapters/streaming.rs`'s pyo3/napi bodies for why `tx.closed()` is raced
            // against `stream.next()`: it stops pulling from `stream` as soon as the JS-side
            // consumer drops the async iterator, instead of only noticing on the next send. The
            // race cannot drop a produced item — `StreamExt::next` either returns `Pending`
            // (nothing produced, safe to drop) or `Ready` (already claimed by `select!`).

            crate::backends::napi::template_env::render(
                "streaming_adapter_wrapper.rs.jinja",
                crate::alef_context! {
                    js_name => &js_name,
                    adapter_name => adapter_name,
                    params_str => param_parts.join(", "),
                    iterator_type => &return_iterator_type,
                    conversions_code => &conversions_code,
                    core_call => &method_call_inner,
                    item_type_name => item_type_name,
                },
            )
        }
        _ => String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::config::{AdapterConfig, AdapterParam, AdapterPattern};

    fn streaming_adapter() -> AdapterConfig {
        AdapterConfig {
            name: "list_items".to_string(),
            pattern: AdapterPattern::Streaming,
            core_path: "list_items".to_string(),
            params: vec![AdapterParam {
                name: "cursor".to_string(),
                ty: "String".to_string(),
                optional: false,
            }],
            returns: None,
            error_type: None,
            owner_type: Some("Client".to_string()),
            item_type: Some("Item".to_string()),
            gil_release: false,
            trait_name: None,
            trait_method: None,
            detect_async: false,
            request_type: None,
            skip_languages: vec![],
        }
    }

    /// Regression test for the napi module-level streaming wrapper (the "second copy" of the
    /// napi streaming forwarder, distinct from `src/adapters/streaming.rs`'s `gen_node_body`).
    /// Before the fix, this wrapper only noticed a closed consumer on the next `tx.send`, so a
    /// JS-side `for await` loop that broke early left the forwarder pulling one more upstream
    /// item. It must instead race `tx.closed()` against `stream.next()` and break immediately.
    #[test]
    fn streaming_wrapper_selects_on_consumer_close() {
        let adapter = streaming_adapter();

        let body = gen_adapter_wrapper(&adapter, "my_crate", &[], &[], None).expect("valid adapter");

        assert!(
            body.contains("_ = tx.closed() => break,"),
            "streaming wrapper must race the sender's `closed()` future against `stream.next()` \
             so a dropped JS consumer stops the forwarder without waiting for another item. Got: {body}"
        );
        assert!(
            body.contains("tokio::select! {"),
            "streaming wrapper must select between consumer close and the next stream item. Got: {body}"
        );
        assert!(
            body.contains("drop(stream);"),
            "streaming wrapper must drop the core stream as soon as the forward loop exits. Got: {body}"
        );
    }
}
