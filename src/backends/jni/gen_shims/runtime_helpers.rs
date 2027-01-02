/// One core error type the shims can read a kind, an HTTP status and a retry delay from.
#[derive(serde::Serialize)]
struct JniErrorFieldArm {
    pattern: String,
    inserts: Vec<String>,
}

#[derive(serde::Serialize)]
struct JniErrorContext {
    snake: String,
    rust_path: String,
    variants: Vec<JniErrorVariantContext>,
    status_expr: String,
    retry_after_expr: String,
    is_transient_expr: String,
    error_type_expr: String,
    name: String,
    field_arms: Vec<JniErrorFieldArm>,
    /// Statements that add the values of the methods the exception constructor does not take.
    method_inserts: Vec<String>,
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

fn writes_long_values(errors: &[JniErrorContext]) -> bool {
    errors
        .iter()
        .flat_map(|error| &error.field_arms)
        .flat_map(|arm| &arm.inserts)
        .any(|insert| insert.contains("jni_long_value("))
}

/// Whether the shims serialize an error field through `serde`, which the JNI manifest then has
/// to declare.
pub(crate) fn jni_errors_need_serde(api: &ApiSurface, config: &ResolvedCrateConfig) -> bool {
    writes_long_values(&jni_error_contexts(api, &core_use_path(config)))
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
    let serde_types = crate::codegen::error_gen::serde_type_names(api);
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
                name: error.name.clone(),
                method_inserts: jni_error_method_inserts(error),
                field_arms: error
                    .variants
                    .iter()
                    .filter_map(|variant| jni_error_field_arm(&rust_path, variant, &serde_types))
                    .collect(),
                rust_path,
            }
        })
        .collect()
}

/// Whether the values of `ty` can hold a number larger than a Kotlin `Long`. What a named type
/// holds is not looked up, so it counts.
fn is_wider_than_long(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Primitive(PrimitiveType::U64 | PrimitiveType::Usize) | TypeRef::Named(_) => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => is_wider_than_long(inner),
        TypeRef::Map(key, value) => is_wider_than_long(key) || is_wider_than_long(value),
        _ => false,
    }
}

/// The statement per extra method that writes its value under `@<name>`, which no field is named.
fn jni_error_method_inserts(error: &crate::core::ir::ErrorDef) -> Vec<String> {
    use crate::codegen::error_gen::LastErrorFieldKind;

    crate::codegen::error_gen::jni_extra_error_methods(error)
        .into_iter()
        .map(|(method, kind)| {
            let call = format!("e.{}()", crate::core::keywords::rust_raw_ident(&method.name));
            let millis = "u64::try_from(d.as_millis()).unwrap_or(u64::MAX).min(i64::MAX as u64)";
            let value = match kind {
                LastErrorFieldKind::Scalar(PrimitiveType::U64) => format!("{call}.min(i64::MAX as u64)"),
                LastErrorFieldKind::Scalar(_) => call,
                LastErrorFieldKind::Text => format!("{call}.to_string()"),
                LastErrorFieldKind::DurationMillis if matches!(method.return_type, TypeRef::Optional(_)) => {
                    format!("{call}.map(|d| {millis})")
                }
                LastErrorFieldKind::DurationMillis => format!("{{ let d = {call}; {millis} }}"),
            };
            format!(
                "fields.insert(\"@{}\".to_string(), serde_json::Value::from({value}));",
                method.name
            )
        })
        .collect()
}

/// The `match` arm that writes the fields of `variant` the Kotlin error class takes, or `None`
/// when none crosses.
fn jni_error_field_arm(
    rust_path: &str,
    variant: &crate::core::ir::ErrorVariant,
    serde_types: &ahash::AHashSet<&str>,
) -> Option<JniErrorFieldArm> {
    use crate::codegen::error_gen::CarriedField;

    let is_tuple = crate::codegen::conversions::is_tuple_variant(&variant.fields);
    let mut bindings = Vec::new();
    let mut inserts = Vec::new();
    let mut bound = 0;
    for (index, field) in variant.fields.iter().enumerate() {
        let Some(carried) = crate::codegen::error_gen::carried_error_field(variant, field, serde_types) else {
            continue;
        };
        let local = format!("f{index}");
        let key = &field.name;
        let optional = field.optional || matches!(field.ty, TypeRef::Optional(_));
        if carried == CarriedField::Source {
            let source = "std::error::Error::source(e).map(|s| s.to_string())";
            // `#[error(transparent)]` forwards `source()` past the wrapped error, whose text is
            // the error's own. ~keep
            let value = match variant.is_transparent {
                _ if optional => source.to_string(),
                false => format!("{source}.unwrap_or_else(|| e.to_string())"),
                true => "e.to_string()".to_string(),
            };
            inserts.push(format!(
                "fields.insert({key:?}.to_string(), serde_json::Value::from({value}));"
            ));
            continue;
        }
        if is_tuple {
            bindings.extend((bound..index).map(|_| "_".to_string()));
            bound = index + 1;
            bindings.push(local.clone());
        } else {
            let name = crate::core::keywords::rust_raw_ident(&field.name);
            bindings.push(format!("{name}: {local}"));
        }
        let millis = "u64::try_from(d.as_millis()).unwrap_or(u64::MAX)";
        inserts.push(match carried {
            CarriedField::Duration if optional => {
                format!(
                    "fields.insert({key:?}.to_string(), serde_json::Value::from({local}.as_ref().map(|d| {millis})));"
                )
            }
            CarriedField::Duration => {
                format!("{{ let d = {local}; fields.insert({key:?}.to_string(), serde_json::Value::from({millis})); }}")
            }
            _ => {
                let shared_elements = field.vec_inner_core_wrapper == crate::core::ir::CoreWrapper::Arc;
                let elements = "iter().map(|v| &**v).collect::<Vec<_>>()";
                let value = match field.core_wrapper {
                    _ if shared_elements && field.optional => format!("{local}.as_ref().map(|l| l.{elements})"),
                    _ if shared_elements => format!("{local}.{elements}"),
                    // `Option<Arc<T>>` is an optional field; `Arc<Option<T>>` is not. ~keep
                    crate::core::ir::CoreWrapper::Arc if field.optional => format!("{local}.as_deref()"),
                    crate::core::ir::CoreWrapper::Arc => format!("&**{local}"),
                    _ => local.clone(),
                };
                // A Kotlin `Long` stops at `i64::MAX`, and a larger number would lose the typed
                // class. ~keep
                let to_value = if is_wider_than_long(&field.ty) {
                    "jni_long_value"
                } else {
                    "serde_json::to_value"
                };
                let borrow = if is_wider_than_long(&field.ty) && !value.starts_with('&') {
                    "&"
                } else {
                    ""
                };
                format!(
                    "if let Ok(value) = {to_value}({borrow}{value}) {{ fields.insert({key:?}.to_string(), value); }}"
                )
            }
        });
    }
    if inserts.is_empty() {
        return None;
    }
    bindings.push("..".to_string());
    let name = &variant.name;
    let pattern = if is_tuple {
        format!("{rust_path}::{name}({})", bindings.join(", "))
    } else {
        format!("{rust_path}::{name} {{ {} }}", bindings.join(", "))
    };
    Some(JniErrorFieldArm { pattern, inserts })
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
    let long_value = writes_long_values(&errors).then_some(include_str!("../templates/long_value.rs"));
    out.push_str(&template_env::render(
        "runtime_helpers.rs.jinja",
        crate::alef_context! {
            long_value => long_value,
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
