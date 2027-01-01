use super::*;

pub(in crate::e2e::codegen::typescript::test_file) fn is_typescript_primitive_element_type(element_type: &str) -> bool {
    matches!(
        element_type,
        "string"
            | "String"
            | "&str"
            | "number"
            | "float"
            | "f32"
            | "f64"
            | "int"
            | "integer"
            | "i8"
            | "i16"
            | "i32"
            | "i64"
            | "i128"
            | "isize"
            | "u8"
            | "u16"
            | "u32"
            | "u64"
            | "u128"
            | "usize"
            | "boolean"
            | "bool"
            | "bytes"
            | "Uint8Array"
    )
}

/// Resolve the function name for a call config, applying node-specific overrides.
pub(in crate::e2e::codegen::typescript) fn resolve_node_function_name(
    call_config: &crate::e2e::config::CallConfig,
) -> String {
    call_config
        .overrides
        .get("node")
        .and_then(|o| o.function.clone())
        .unwrap_or_else(|| underscore_camel_case(&call_config.function))
}

/// Resolve the function name for a call config in one of the JavaScript-shaped bindings.
///
/// This renderer serves both node and wasm, which import from different packages and may
/// therefore spell the same call differently. Reading node's override for a wasm snippet emits
/// node's spelling, and emits an empty identifier outright for a call that keeps its identity
/// only in per-language overrides — `function = ""` at the base is a legitimate shape. Node
/// remains the fallback because the two bindings agree on a name far more often than not.
pub(in crate::e2e::codegen::typescript) fn resolve_js_function_name(
    lang: &str,
    call_config: &crate::e2e::config::CallConfig,
) -> String {
    call_config
        .overrides
        .get(lang)
        .and_then(|value| value.function.as_deref())
        .filter(|function| !function.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| resolve_node_function_name(call_config))
}

/// Return the package-level helper function name to import for a method_result method,
/// or `None` if the method maps to a property access (no import needed).
pub(super) fn ts_method_helper_import(method_name: &str) -> Option<String> {
    match method_name {
        "has_error_nodes" => Some("treeHasErrorNodes".to_string()),
        "error_count" | "tree_error_count" => Some("treeErrorCount".to_string()),
        "tree_to_sexp" => Some("treeToSexp".to_string()),
        "contains_node_type" => Some("treeContainsNodeType".to_string()),
        "find_nodes_by_type" => Some("findNodesByType".to_string()),
        "run_query" => Some("runQuery".to_string()),
        _ => None,
    }
}

/// The `(unregister function, backend name)` of each backend `fixture`'s calls register and the
/// target can unregister. [`unexported_cleanups`] names the ones it cannot.
pub(in crate::e2e::codegen::typescript::test_file) fn registered_backends(
    fixture: &crate::e2e::fixture::Fixture,
    e2e_config: &crate::e2e::config::E2eConfig,
    config: &crate::core::config::ResolvedCrateConfig,
    lang: &str,
) -> Vec<(String, String)> {
    let mut backends = Vec::new();
    for (unregister_fn, name) in declared_backends(fixture, e2e_config, config, lang) {
        let backend = (underscore_camel_case(&unregister_fn), name);
        if !is_excluded_from_wasm(config, lang, &unregister_fn) && !backends.contains(&backend) {
            backends.push(backend);
        }
    }
    backends
}

/// The `unregister_fn` of each backend `fixture` registers whose cleanup cannot be emitted,
/// because the WASM build excludes the function.
pub(in crate::e2e::codegen::typescript::test_file) fn unexported_cleanups(
    fixture: &crate::e2e::fixture::Fixture,
    e2e_config: &crate::e2e::config::E2eConfig,
    config: &crate::core::config::ResolvedCrateConfig,
    lang: &str,
) -> std::collections::BTreeSet<String> {
    declared_backends(fixture, e2e_config, config, lang)
        .into_iter()
        .map(|(unregister_fn, _)| unregister_fn)
        .filter(|unregister_fn| is_excluded_from_wasm(config, lang, unregister_fn))
        .collect()
}

fn is_excluded_from_wasm(config: &crate::core::config::ResolvedCrateConfig, lang: &str, function: &str) -> bool {
    lang == "wasm"
        && config
            .wasm
            .as_ref()
            .is_some_and(|wasm| wasm.exclude_functions.iter().any(|name| name == function))
}

/// The `(unregister_fn, backend name)` of each backend `fixture`'s calls register.
fn declared_backends(
    fixture: &crate::e2e::fixture::Fixture,
    e2e_config: &crate::e2e::config::E2eConfig,
    config: &crate::core::config::ResolvedCrateConfig,
    lang: &str,
) -> Vec<(String, String)> {
    let language = if lang == "wasm" {
        crate::core::config::Language::Wasm
    } else {
        crate::core::config::Language::Node
    };
    let mut backends = Vec::new();
    for call_fixture in crate::e2e::codegen::follow_up::with_follow_up_steps(fixture) {
        let call = e2e_config.resolve_call_for_fixture(
            call_fixture.call.as_deref(),
            &call_fixture.id,
            &call_fixture.resolved_category(),
            &call_fixture.tags,
            &call_fixture.input,
        );
        for arg in call_fixture.resolved_args(call) {
            let unregister_fn = config
                .trait_bridges_for(language)
                .find(|bridge| arg.arg_type == "test_backend" && Some(&bridge.trait_name) == arg.trait_name.as_ref())
                .and_then(|bridge| bridge.unregister_fn.as_deref());
            if let Some(unregister_fn) = unregister_fn {
                let name = super::super::extract_backend_name_from_input(&call_fixture.input, &call_fixture.id);
                backends.push((unregister_fn.to_string(), name));
            }
        }
    }
    backends
}

/// Check whether any arg at index `idx` or later has a non-null value in `input`.
pub(in crate::e2e::codegen::typescript::test_file) fn has_later_arg_value(
    args: &[ArgMapping],
    from_idx: usize,
    fixture: &crate::e2e::fixture::Fixture,
) -> bool {
    args[from_idx..].iter().any(|arg| {
        !matches!(
            fixture.resolve_field_opt(&arg.field),
            None | Some(serde_json::Value::Null)
        )
    })
}

/// Check if any arg with bytes type has a string path value that needs file reading.
pub(in crate::e2e::codegen::typescript::test_file) fn has_bytes_file_reads(
    fixture: &crate::e2e::fixture::Fixture,
    args: &[ArgMapping],
) -> bool {
    args.iter().any(|arg| {
        if arg.arg_type != "bytes" {
            return false;
        }
        matches!(
            fixture.resolve_field_opt(&arg.field),
            Some(serde_json::Value::String(_))
        )
    })
}

/// Check if any arg is a test_backend (trait bridge), requiring async test function.
pub(in crate::e2e::codegen::typescript::test_file) fn has_trait_bridge_args(args: &[ArgMapping]) -> bool {
    args.iter().any(|arg| arg.arg_type == "test_backend")
}

pub(in crate::e2e::codegen::typescript::test_file) fn strip_setup_metadata(
    input: &serde_json::Value,
) -> serde_json::Value {
    // New fixture schema wraps the call input DTO under `extract_input` alongside a
    // sibling `mock_responses` array; unwrap it so the runtime input is the DTO.
    // Flat fixtures (input IS the DTO) have no `extract_input` key.
    let input = input.get("extract_input").unwrap_or(input);
    match input {
        serde_json::Value::Object(map) => {
            let mut cleaned = map.clone();
            cleaned.remove("setup");
            serde_json::Value::Object(cleaned)
        }
        other => other.clone(),
    }
}

pub(in crate::e2e::codegen::typescript::test_file) fn canonical_ts_type_name(
    lang: &str,
    type_name: &str,
    config: &crate::core::config::ResolvedCrateConfig,
) -> String {
    if lang == "node" {
        type_name
            .strip_prefix(&config.node_type_prefix())
            .unwrap_or(type_name)
            .to_string()
    } else {
        type_name.to_string()
    }
}

/// Build the qualified `enum_fields` key used for automatically inferred entries:
/// the owning IR struct name plus the field name. Qualifying by owner prevents two
/// same-named fields on unrelated structs (e.g. `TranscriptionConfig.model:
/// WhisperModel` and `LlmConfig.model: String`) from colliding in the single
/// `enum_fields` map threaded through snippet rendering — `infer_enum_fields` walks
/// the whole reachable type graph from a call's options/argument types into one
/// shared map, so a bare field name is not a safe key.
pub(in crate::e2e::codegen::typescript::test_file) fn enum_field_key(owner_type: &str, field: &str) -> String {
    format!("{owner_type}::{field}")
}

/// Resolve the enum type name for `field`, preferring an owner-qualified match
/// (populated by `infer_enum_fields`) over a bare-name match (populated by
/// alef.toml's `enum_fields` overrides, which predate the owner-qualified form and
/// are authored by a human scoped to one call/type context rather than inferred
/// automatically across the whole type graph).
///
/// `owner_type` is `None` when the caller has no IR-resolved owning type for
/// `field` at this point (e.g. array elements re-entering `node_value_expression`
/// with a synthetic empty field name) — only the bare-name form is consulted then.
pub(in crate::e2e::codegen::typescript::test_file) fn resolve_enum_type<'a>(
    enum_fields: &'a std::collections::HashMap<String, String>,
    owner_type: Option<&str>,
    field: &str,
    camel_field: &str,
) -> Option<&'a String> {
    if let Some(owner_type) = owner_type
        && let Some(enum_type) = enum_fields
            .get(enum_field_key(owner_type, field).as_str())
            .or_else(|| enum_fields.get(enum_field_key(owner_type, camel_field).as_str()))
    {
        return Some(enum_type);
    }
    enum_fields.get(field).or_else(|| enum_fields.get(camel_field))
}
