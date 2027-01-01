/// One core error type the shims can read a kind, an HTTP status and a retry delay from.
#[derive(serde::Serialize)]
struct JniErrorContext {
    snake: String,
    rust_path: String,
    variants: Vec<JniErrorVariantContext>,
    status_expr: String,
    retry_after_expr: String,
    is_transient_expr: String,
    error_type_expr: String,
}

#[derive(serde::Serialize)]
struct JniErrorVariantContext {
    name: String,
    pattern: String,
}

/// The expression that reads the HTTP status of `e`, or `-1` when the error has no `status_code`
/// method. A status of `0` means the variant has no HTTP status.
fn jni_error_status_expr(error: &crate::core::ir::ErrorDef) -> String {
    let has_status = error.methods.iter().any(|method| {
        method.name == "status_code"
            && !method.is_static
            && !method.is_async
            && method.params.is_empty()
            && matches!(method.return_type, TypeRef::Primitive(PrimitiveType::U16))
    });
    if has_status {
        "match e.status_code() { 0 => -1, status => i32::from(status) }".to_string()
    } else {
        "-1".to_string()
    }
}

/// The expression that reads `retry_after` of `e` in whole milliseconds, or `-1` when the error
/// has no such method or the delay is absent.
fn jni_error_retry_after_expr(error: &crate::core::ir::ErrorDef) -> String {
    let shape = error
        .methods
        .iter()
        .filter(|method| method.name == "retry_after" && !method.is_static && !method.is_async)
        .filter(|method| method.params.is_empty())
        .find_map(|method| crate::codegen::error_gen::duration_shape(&method.return_type));
    match shape {
        Some(crate::codegen::error_gen::DurationShape::Optional) => {
            "e.retry_after().map_or(-1, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))".to_string()
        }
        Some(crate::codegen::error_gen::DurationShape::Bare) => {
            "i64::try_from(e.retry_after().as_millis()).unwrap_or(i64::MAX)".to_string()
        }
        None => "-1".to_string(),
    }
}

/// The introspection method `name` of `error` with the return type `ty`.
fn has_error_method(error: &crate::core::ir::ErrorDef, name: &str, ty: &TypeRef) -> bool {
    error.methods.iter().any(|method| {
        method.name == name
            && !method.is_static
            && !method.is_async
            && method.params.is_empty()
            && method.return_type == *ty
    })
}

/// The expression that reads `is_transient` of `e` as 0 or 1, or `-1` when the error has no such
/// method.
fn jni_error_is_transient_expr(error: &crate::core::ir::ErrorDef) -> String {
    if has_error_method(error, "is_transient", &TypeRef::Primitive(PrimitiveType::Bool)) {
        "i32::from(e.is_transient())".to_string()
    } else {
        "-1".to_string()
    }
}

/// The expression that reads `error_type` of `e`.
fn jni_error_type_expr(error: &crate::core::ir::ErrorDef) -> String {
    if has_error_method(error, "error_type", &TypeRef::String) {
        "Some(e.error_type().to_string())".to_string()
    } else {
        "None".to_string()
    }
}

/// The path the shims name `error` by.
fn jni_error_rust_path(error: &crate::core::ir::ErrorDef, core_import: &str) -> String {
    if error.rust_path.is_empty() {
        format!("{core_import}::{}", error.name)
    } else {
        error.rust_path.replace('-', "_")
    }
}

/// The crate identifiers the generated shims name core error types through, so the JNI
/// manifest can declare each one as a direct dependency.
pub(crate) fn jni_error_source_crates(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
) -> std::collections::BTreeSet<String> {
    let core_import = core_use_path(config);
    api.errors
        .iter()
        .filter(|error| !error.binding_excluded)
        .filter_map(|error| {
            let rust_path = jni_error_rust_path(error, &core_import);
            rust_path.split_once("::").map(|(krate, _)| krate.to_string())
        })
        .collect()
}

fn jni_error_contexts(api: &ApiSurface, core_import: &str) -> Vec<JniErrorContext> {
    api.errors
        .iter()
        .filter(|error| !error.binding_excluded)
        .map(|error| {
            let rust_path = jni_error_rust_path(error, core_import);
            JniErrorContext {
                snake: heck::ToSnakeCase::to_snake_case(error.name.as_str()),
                variants: error
                    .variants
                    .iter()
                    .map(|variant| JniErrorVariantContext {
                        name: variant.name.clone(),
                        pattern: crate::codegen::error_gen::error_variant_wildcard_pattern(&rust_path, variant),
                    })
                    .collect(),
                status_expr: jni_error_status_expr(error),
                retry_after_expr: jni_error_retry_after_expr(error),
                is_transient_expr: jni_error_is_transient_expr(error),
                error_type_expr: jni_error_type_expr(error),
                rust_path,
            }
        })
        .collect()
}

fn emit_runtime_helpers(out: &mut String, api: &ApiSurface, config: &ResolvedCrateConfig) {
    let core_import = core_use_path(config);
    let errors = jni_error_contexts(api, &core_import);
    let preserve_exceptions = jni_preserves_host_exceptions(config);
    let source_error_paths = if preserve_exceptions {
        jni_source_error_paths(config, &core_import, &errors)
    } else {
        std::collections::BTreeSet::new()
    };
    out.push_str(&template_env::render(
        "runtime_helpers.rs.jinja",
        crate::alef_context! {
            errors => errors,
            preserve_exceptions => preserve_exceptions,
            source_error_paths => source_error_paths,
        },
    ));
    out.push_str(&crate::codegen::wide_stack_block_on_helper());
    if jni_trait_bridges(config).next().is_some() || !api.services.is_empty() {
        out.push_str(&crate::codegen::worker_offload::helper_source());
    }
}

fn jni_source_error_paths(
    config: &ResolvedCrateConfig,
    core_import: &str,
    errors: &[JniErrorContext],
) -> std::collections::BTreeSet<String> {
    let error_type = config.error_type_name();
    let mut paths: std::collections::BTreeSet<_> = errors.iter().map(|error| error.rust_path.clone()).collect();
    if error_type.split_once('<').is_some_and(|(outer, inner)| {
        matches!(
            outer.trim().trim_start_matches("::"),
            "Box" | "std::boxed::Box" | "alloc::boxed::Box"
        ) && inner.trim_start().starts_with("dyn ")
    }) {
        return paths;
    }
    let bridge_error = if error_type.contains("::") || error_type.contains('<') {
        error_type
    } else {
        format!("{core_import}::{error_type}")
    };
    paths.insert(bridge_error);
    paths
}
