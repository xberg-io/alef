use crate::backends::rustler::gen_bindings::helpers::{
    doc_first_with_deprecation, elixir_enum_return_pipe, elixir_safe_param_name,
};
use crate::backends::rustler::gen_bindings::public_api_args::{
    json_encode_param_indices, method_deserialization_introduces_result, nif_arg,
};
use crate::backends::rustler::template_env;
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{ApiSurface, MethodDef, TypeDef, TypeRef};
use ahash::{AHashMap, AHashSet};
use heck::ToSnakeCase;

/// The per-crate naming/filter context `append_top_level_opaque_methods` needs, visible to its
/// external caller in `public_api.rs` so it can build this once instead of passing five loose
/// values positionally. ~keep
pub(super) struct TopLevelOpaqueMethodsContext<'a> {
    pub(super) exclude_types: &'a AHashSet<&'a str>,
    pub(super) opaque_types: &'a AHashSet<String>,
    pub(super) default_types: &'a AHashSet<String>,
    pub(super) term_decoded_types: &'a AHashSet<String>,
    pub(super) native_mod: &'a str,
    pub(super) app_module: &'a str,
    pub(super) return_enums: &'a AHashSet<String>,
}

pub(super) fn append_top_level_opaque_methods(
    content: &mut String,
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    exclude_functions: &AHashSet<String>,
    context: &TopLevelOpaqueMethodsContext<'_>,
) {
    let type_names: AHashSet<&str> = api
        .types
        .iter()
        .filter(|typ| typ.is_opaque && !typ.is_trait && !context.exclude_types.contains(typ.name.as_str()))
        .map(|typ| typ.name.as_str())
        .collect();
    let streaming_methods: AHashSet<String> = config
        .adapters
        .iter()
        .filter(|adapter| matches!(adapter.pattern, crate::core::config::AdapterPattern::Streaming))
        .filter_map(|adapter| {
            adapter
                .owner_type
                .as_deref()
                .map(|owner| format!("{owner}.{}", adapter.name))
        })
        .collect();

    let method_context = OpaqueMethodEmitContext {
        opaque_types: context.opaque_types,
        default_types: context.default_types,
        term_decoded_types: context.term_decoded_types,
        native_mod: context.native_mod,
        app_module: context.app_module,
        return_enums: context.return_enums,
    };
    for opaque_type in api.types.iter().filter(|typ| type_names.contains(typ.name.as_str())) {
        append_type_methods(
            content,
            opaque_type,
            &streaming_methods,
            exclude_functions,
            &method_context,
        );
    }
}

/// Groups the naming/emission context shared by [`append_type_methods`] and
/// [`append_method_wrapper`] that would otherwise push them over the parameter-count lint. Local
/// to this file: constructed once per crate by [`append_top_level_opaque_methods`] from its own
/// (unchanged) parameter list. ~keep
struct OpaqueMethodEmitContext<'a> {
    opaque_types: &'a AHashSet<String>,
    default_types: &'a AHashSet<String>,
    term_decoded_types: &'a AHashSet<String>,
    native_mod: &'a str,
    app_module: &'a str,
    return_enums: &'a AHashSet<String>,
}

fn append_type_methods(
    content: &mut String,
    opaque_type: &TypeDef,
    streaming_methods: &AHashSet<String>,
    exclude_functions: &AHashSet<String>,
    context: &OpaqueMethodEmitContext<'_>,
) {
    for method in opaque_type
        .methods
        .iter()
        .filter(|method| !exclude_functions.contains(method.name.as_str()))
        .filter(|method| !streaming_methods.contains(&format!("{}.{}", opaque_type.name, method.name)))
    {
        append_method_wrapper(content, opaque_type, method, context);
    }
}

fn append_method_wrapper(
    content: &mut String,
    opaque_type: &TypeDef,
    method: &MethodDef,
    context: &OpaqueMethodEmitContext<'_>,
) {
    let type_lower = opaque_type.name.to_lowercase();
    let method_name = method.name.to_snake_case();
    let nif_function = if method.is_async && !method.name.ends_with("_async") {
        format!("{type_lower}_{method_name}_async")
    } else {
        format!("{type_lower}_{method_name}")
    };
    let (definition_arguments, call_arguments) = method_arguments(
        method,
        context.opaque_types,
        context.default_types,
        context.term_decoded_types,
    );
    let (doc_first, deprecated) = doc_first_with_deprecation(&method.doc, &method.version);
    let returns_self = matches!(&method.return_type, TypeRef::Named(name) if name == &opaque_type.name);
    let unwrap_result =
        method_deserialization_introduces_result(method, true, context.opaque_types, context.default_types);
    let pipe = elixir_enum_return_pipe(
        &method.return_type,
        !unwrap_result && (method.is_async || method.error_type.is_some()),
        context.app_module,
        context.return_enums,
    );
    content.push_str(&template_env::render(
        "elixir_top_level_opaque_method_wrapper.ex.jinja",
        crate::alef_context! {
            doc_first => &doc_first,
            deprecated => &deprecated,
            func_name => &nif_function,
            def_args => &definition_arguments.join(", "),
            call_args => &call_arguments.join(", "),
            native_mod => context.native_mod,
            unwrap_result => unwrap_result,
            preserve_result => method.is_async || method.error_type.is_some(),
            returns_self => returns_self,
            has_receiver => method.receiver.is_some(),
            app_module => context.app_module,
            type_name => &opaque_type.name,
            pipe => pipe,
        },
    ));
    content.push('\n');
}

fn method_arguments(
    method: &MethodDef,
    opaque_types: &AHashSet<String>,
    default_types: &AHashSet<String>,
    term_decoded_types: &AHashSet<String>,
) -> (Vec<String>, Vec<String>) {
    let mut definitions = Vec::new();
    let mut calls = Vec::new();
    if method.receiver.is_some() {
        definitions.push("obj".to_string());
        calls.push("obj".to_string());
    }
    let json_params = json_encode_param_indices(&method.params, opaque_types, default_types, false, term_decoded_types);
    let tagged_params = AHashMap::new();
    for (index, parameter) in method.params.iter().enumerate() {
        let safe_name = elixir_safe_param_name(&parameter.name);
        definitions.push(safe_name.clone());
        if matches!(&parameter.ty, TypeRef::Named(name) if opaque_types.contains(name)) {
            calls.push(format!(
                "(if is_struct({safe_name}), do: {safe_name}.ref, else: {safe_name})"
            ));
        } else {
            calls.push(nif_arg(index, &safe_name, &json_params, &tagged_params));
        }
    }
    (definitions, calls)
}
