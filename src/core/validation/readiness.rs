use super::{ValidationCode, ValidationDiagnostic};
use crate::core::config::Language;
use crate::core::ir::{
    ApiSurface, EnumDef, FunctionDef, HandlerContractDef, MethodDef, ReceiverKind, ServiceDef, TypeRef,
};
use ahash::AHashSet;

pub(super) fn backend_readiness_diagnostics(
    api: &ApiSurface,
    bridged_trait_names: &AHashSet<&str>,
    resolved_languages: Option<&[Language]>,
) -> Vec<ValidationDiagnostic> {
    let known_names = known_type_names(api);
    let mut trait_known_names = known_names.clone();
    trait_known_names.extend(substitutable_type_names(api));
    let opaque = OpaqueTypes::new(api, resolved_languages);
    // Service and handler contract code has its own emitters, which bind no borrowed arguments. ~keep
    let service_opaque = OpaqueTypes::new(api, None);
    let mut diagnostics = Vec::new();

    for function in &api.functions {
        if function.binding_excluded {
            continue;
        }
        let item_path = format!("function {}", function.name);
        collect_function_diagnostics(api, &known_names, &opaque, &item_path, function, &mut diagnostics);
    }

    for typ in &api.types {
        if typ.binding_excluded {
            continue;
        }
        collect_serde_container_conversion_diagnostics(api, typ, resolved_languages, &mut diagnostics);
        let method_known_names = if typ.is_trait && bridged_trait_names.contains(typ.name.as_str()) {
            &trait_known_names
        } else {
            &known_names
        };
        for method in &typ.methods {
            if method.binding_excluded {
                continue;
            }
            let item_path = format!("method {}.{}", typ.name, method.name);
            collect_method_diagnostics(
                api,
                method_known_names,
                &opaque,
                &item_path,
                method,
                typ.is_opaque,
                &mut diagnostics,
            );
        }
        for field in &typ.fields {
            if field.binding_excluded {
                continue;
            }
            collect_type_ref_diagnostics(
                api,
                &known_names,
                &format!("field {}.{}", typ.name, field.name),
                &field.ty,
                &mut diagnostics,
            );
        }
    }
    for enum_def in &api.enums {
        if enum_def.binding_excluded {
            continue;
        }
        for variant in &enum_def.variants {
            if variant.binding_excluded {
                continue;
            }
            for field in &variant.fields {
                if field.binding_excluded {
                    continue;
                }
                collect_type_ref_diagnostics(
                    api,
                    &known_names,
                    &format!("enum variant {}.{}", enum_def.name, variant.name),
                    &field.ty,
                    &mut diagnostics,
                );
            }
        }
    }
    for error_def in &api.errors {
        if error_def.binding_excluded {
            continue;
        }
        for method in &error_def.methods {
            if method.binding_excluded {
                continue;
            }
            let item_path = format!("error method {}.{}", error_def.name, method.name);
            collect_method_diagnostics(api, &known_names, &opaque, &item_path, method, false, &mut diagnostics);
        }
        for variant in &error_def.variants {
            for field in &variant.fields {
                if field.binding_excluded {
                    continue;
                }
                collect_type_ref_diagnostics(
                    api,
                    &known_names,
                    &format!("error variant {}.{}", error_def.name, variant.name),
                    &field.ty,
                    &mut diagnostics,
                );
            }
        }
    }
    for service in &api.services {
        collect_service_diagnostics(api, &known_names, &service_opaque, service, &mut diagnostics);
    }
    for contract in &api.handler_contracts {
        collect_handler_contract_diagnostics(api, &known_names, &service_opaque, contract, &mut diagnostics);
    }

    diagnostics
}

fn known_type_names(api: &ApiSurface) -> AHashSet<&str> {
    api.types
        .iter()
        .map(|typ| typ.name.as_str())
        .chain(api.enums.iter().map(|item| item.name.as_str()))
        .chain(api.errors.iter().map(|item| item.name.as_str()))
        .collect()
}

/// Names of types that backends are expected to substitute at trait-bridge code-emit
/// time. Trait methods are allowed to reference these even though they no longer appear
/// in `api.types`, because the per-backend `trait_bridge.rs` swaps the reference for an
/// opaque JSON carrier (e.g. `json.RawMessage` in Go, `serde_json::Value` in Rust shims).
/// Free functions and fields can't be substituted that way, so they still hit
/// `unknown_named_type`.
fn substitutable_type_names(api: &ApiSurface) -> AHashSet<&str> {
    api.excluded_type_paths
        .keys()
        .map(String::as_str)
        .chain(api.types.iter().filter(|t| t.binding_excluded).map(|t| t.name.as_str()))
        .collect()
}

fn opaque_type_names(api: &ApiSurface) -> AHashSet<&str> {
    api.types
        .iter()
        .filter(|typ| typ.is_opaque)
        .map(|typ| typ.name.as_str())
        .collect()
}

/// Languages whose backend re-derives its own local Rust binding struct (via
/// `codegen::generators::structs.rs`'s `#[derive(serde::Serialize, serde::Deserialize)]`)
/// rather than round-tripping the core type's own `Serialize`/`Deserialize` directly.
///
/// `SerdeContainerConversionUnsupported` only affects these six: the FFI-derived backends
/// (Go/Java/C#/Dart/Swift/Kotlin/Zig/Jni) call `serde_json::from_str::<CoreType>` /
/// `serde_json::to_string(&CoreType)` against the real core type in
/// `backends/ffi/templates/type_{from,to}_json.jinja` -- confirmed by reading those templates
/// -- whose `Serialize`/`Deserialize` already honours the container conversion because it is
/// genuine compiled code in the consumer's own crate, not something alef re-derives. ~keep
const LANGUAGES_WITH_LOCAL_SERDE_DTO: [Language; 6] = [
    Language::Python,
    Language::Node,
    Language::Ruby,
    Language::Wasm,
    Language::Elixir,
    Language::R,
];

/// Flag a struct whose serde container attributes give it a wire shape at least one
/// in-scope backend's re-derived binding DTO cannot reproduce.
///
/// A container-level `#[serde(from/into/try_from = "...")]` routes the *real* wire shape
/// through a hand-written `From`/`TryFrom` impl alef cannot see (commonly a tuple/array for a
/// value type, not an object); `#[serde(transparent)]` collapses the wire shape to the
/// struct's single field with no wrapping object at all. `resolved_languages` scopes this to
/// a `Warning`, not an `Error`: a consumer targeting only FFI-derived backends has no actual
/// defect, and aborting their build on a diagnostic that names no real problem for their
/// output is worse than the silent bug it replaces. `None` means the caller does not yet know
/// the resolved language set (e.g. a test, or a validation pass run before language
/// resolution) -- fire unconditionally rather than risk silently hiding a real gap. ~keep
fn collect_serde_container_conversion_diagnostics(
    api: &ApiSurface,
    typ: &crate::core::ir::TypeDef,
    resolved_languages: Option<&[Language]>,
    diagnostics: &mut Vec<ValidationDiagnostic>,
) {
    let conversion = &typ.serde_container_conversion;
    if !conversion.is_present() {
        return;
    }
    let mut attrs = Vec::new();
    if let Some(path) = &conversion.from {
        attrs.push(format!("from = \"{path}\""));
    }
    if let Some(path) = &conversion.into {
        attrs.push(format!("into = \"{path}\""));
    }
    if let Some(path) = &conversion.try_from {
        attrs.push(format!("try_from = \"{path}\""));
    }
    if conversion.transparent {
        attrs.push("transparent".to_string());
    }
    let affected =
        resolved_languages.is_none_or(|langs| langs.iter().any(|lang| LANGUAGES_WITH_LOCAL_SERDE_DTO.contains(lang)));
    if !affected {
        return;
    }
    diagnostics.push(ValidationDiagnostic::warning(
        ValidationCode::SerdeContainerConversionUnsupported,
        api.crate_name.clone(),
        None,
        Some(format!("type {}", typ.name)),
        format!(
            "struct carries #[serde({})]; JSON will not round-trip on backends that re-derive their \
             own binding struct (pyo3, napi, magnus, wasm, rustler, extendr). FFI-derived backends \
             (Go, Java, C#, Dart, Swift, Kotlin, Zig) are unaffected",
            attrs.join(", ")
        ),
        "on the affected backends, exclude the type from generated bindings or hand-write its JSON bridge",
    ));
}

fn collect_function_diagnostics(
    api: &ApiSurface,
    known_names: &AHashSet<&str>,
    opaque: &OpaqueTypes<'_>,
    item_path: &str,
    function: &FunctionDef,
    diagnostics: &mut Vec<ValidationDiagnostic>,
) {
    if function.sanitized {
        diagnostics.push(ValidationDiagnostic::error(
            ValidationCode::BackendStubPath,
            api.crate_name.clone(),
            Some(item_path.to_string()),
            "function signature was sanitized and may require backend stub generation",
            "exclude the item, configure an opaque/trait bridge, or expose a binding-safe DTO",
        ));
    }
    let delegates_borrows = !function.returns_ref && !function.returns_cow;
    if fallback_body_would_require_opaque_return(
        function.sanitized,
        &function.params,
        &function.return_type,
        &opaque.names,
        opaque.borrowable(delegates_borrows, &function.return_type),
    ) {
        diagnostics.push(opaque_stub_path_diagnostic(api, item_path, &function.return_type));
    }
    for param in &function.params {
        collect_type_ref_diagnostics(
            api,
            known_names,
            &format!("{item_path} param {}", param.name),
            &param.ty,
            diagnostics,
        );
    }
    collect_type_ref_diagnostics(api, known_names, item_path, &function.return_type, diagnostics);
}

fn collect_method_diagnostics(
    api: &ApiSurface,
    known_names: &AHashSet<&str>,
    opaque: &OpaqueTypes<'_>,
    item_path: &str,
    method: &MethodDef,
    receiver_type_is_opaque: bool,
    diagnostics: &mut Vec<ValidationDiagnostic>,
) {
    if method.sanitized {
        diagnostics.push(ValidationDiagnostic::error(
            ValidationCode::BackendStubPath,
            api.crate_name.clone(),
            Some(item_path.to_string()),
            "method signature was sanitized and may require backend stub generation",
            "exclude the item, configure an opaque/trait bridge, or expose a binding-safe DTO",
        ));
    }
    let non_delegatable_ref_mut = matches!(method.receiver, Some(ReceiverKind::RefMut))
        && method.trait_source.is_none()
        && !receiver_type_is_opaque;
    // Associated functions, and `&self` methods of an opaque type, bind each borrowed struct or enum
    // to an owned local. Other receivers have no delegating body. ~keep
    let delegating_receiver = match method.receiver {
        None => true,
        Some(ReceiverKind::Ref) => receiver_type_is_opaque && method.trait_source.is_none(),
        Some(_) => false,
    };
    let delegates_borrows = delegating_receiver && !method.returns_ref && !method.returns_cow;
    if (non_delegatable_ref_mut && returns_opaque(&method.return_type, &opaque.names))
        || fallback_body_would_require_opaque_return(
            method.sanitized,
            &method.params,
            &method.return_type,
            &opaque.names,
            opaque.borrowable(delegates_borrows, &method.return_type),
        )
    {
        diagnostics.push(opaque_stub_path_diagnostic(api, item_path, &method.return_type));
    }
    for param in &method.params {
        collect_type_ref_diagnostics(
            api,
            known_names,
            &format!("{item_path} param {}", param.name),
            &param.ty,
            diagnostics,
        );
    }
    collect_type_ref_diagnostics(api, known_names, item_path, &method.return_type, diagnostics);
}

fn fallback_body_would_require_opaque_return(
    sanitized: bool,
    params: &[crate::core::ir::ParamDef],
    return_type: &TypeRef,
    opaque_names: &AHashSet<&str>,
    borrowable: Option<&AHashSet<String>>,
) -> bool {
    returns_opaque(return_type, opaque_names)
        && (sanitized
            || params.iter().enumerate().any(|(index, param)| {
                // A required argument after an optional one is bound with `unwrap_or_default`. ~keep
                let promoted = crate::codegen::shared::is_promoted_optional(params, index);
                param.sanitized
                    || (is_named_ref_param(param, opaque_names)
                        && (promoted || !borrowable.is_some_and(|names| is_borrowable_dto(param, names))))
            }))
}

fn is_borrowable_dto(param: &crate::core::ir::ParamDef, dtos: &AHashSet<String>) -> bool {
    // A `&mut` argument would lose its mutations with the owned local. ~keep
    // A `&'static` argument cannot borrow the call's owned local either. ~keep
    let is_static = param
        .original_type
        .as_deref()
        .is_some_and(|source| source.contains("'static"));
    !is_static && !param.is_mut && matches!(&param.ty, TypeRef::Named(name) if dtos.contains(name))
}

/// Whether the binding can turn its Python value of `enum_def` into the core value without loss.
fn is_borrowable_enum(enum_def: &EnumDef) -> bool {
    if enum_def.binding_excluded || enum_def.variants.is_empty() {
        return false;
    }
    if crate::codegen::generators::enum_has_data_variants(enum_def) {
        // The wrapper of a core enum without `Clone` shares it, so no owned copy exists. ~keep
        enum_def.is_clone
    } else {
        // A variant whose payload was stripped would be rebuilt from a default. ~keep
        !enum_def
            .variants
            .iter()
            .any(|variant| variant.originally_had_data_fields)
    }
}

/// The opaque types, and what a signature returning one may borrow from: structs and enums the
/// binding can convert to an owned core value, provided the returned value cannot keep the borrow.
struct OpaqueTypes<'a> {
    names: AHashSet<&'a str>,
    /// Empty unless every resolved language is Python, the one backend this is built and run for.
    borrowable_dtos: AHashSet<String>,
    /// Types with a lifetime parameter, which may hold on to an argument.
    borrowing_types: AHashSet<&'a str>,
}

impl<'a> OpaqueTypes<'a> {
    fn new(api: &'a ApiSurface, resolved_languages: Option<&[Language]>) -> Self {
        let python_only = resolved_languages
            .is_some_and(|languages| !languages.is_empty() && languages.iter().all(|l| *l == Language::Python));
        let borrowable_dtos = if python_only {
            let convertible = crate::codegen::conversions::convertible_types(api);
            let structs = api
                .types
                .iter()
                .filter(|typ| !typ.is_opaque && !typ.is_trait && convertible.contains(&typ.name))
                .map(|typ| typ.name.clone());
            let enums = api
                .enums
                .iter()
                .filter(|e| is_borrowable_enum(e))
                .map(|e| e.name.clone());
            structs.chain(enums).collect()
        } else {
            AHashSet::new()
        };
        let borrowing_types = api
            .types
            .iter()
            .filter(|typ| typ.has_lifetime_params)
            .map(|typ| typ.name.as_str())
            .collect();
        Self {
            names: opaque_type_names(api),
            borrowable_dtos,
            borrowing_types,
        }
    }

    fn borrowable(&self, delegates: bool, return_type: &TypeRef) -> Option<&AHashSet<String>> {
        (delegates && !returns_opaque(return_type, &self.borrowing_types)).then_some(&self.borrowable_dtos)
    }
}

fn is_named_ref_param(param: &crate::core::ir::ParamDef, opaque_names: &AHashSet<&str>) -> bool {
    // A string slice is lent from the owned vector by every call-argument builder. ~keep
    if !param.is_ref || crate::codegen::str_slices::is_str_slice(param) {
        return false;
    }
    match &param.ty {
        TypeRef::Named(name) => !opaque_names.contains(name.as_str()),
        TypeRef::Vec(inner) => matches!(inner.as_ref(), TypeRef::String | TypeRef::Char),
        _ => false,
    }
}

fn returns_opaque(ty: &TypeRef, opaque_names: &AHashSet<&str>) -> bool {
    match ty {
        TypeRef::Named(name) => opaque_names.contains(name.as_str()),
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => returns_opaque(inner, opaque_names),
        TypeRef::Map(key, value) => returns_opaque(key, opaque_names) || returns_opaque(value, opaque_names),
        _ => false,
    }
}

fn opaque_stub_path_diagnostic(api: &ApiSurface, item_path: &str, return_type: &TypeRef) -> ValidationDiagnostic {
    ValidationDiagnostic::error(
        ValidationCode::BackendStubPath,
        api.crate_name.clone(),
        Some(item_path.to_string()),
        format!(
            "non-delegatable signature returns opaque type `{}`",
            type_ref_label(return_type)
        ),
        "exclude the item, add an adapter body, or change the API to return a binding-safe type",
    )
}

fn type_ref_label(ty: &TypeRef) -> String {
    match ty {
        TypeRef::Named(name) => name.clone(),
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => type_ref_label(inner),
        TypeRef::Map(_, value) => type_ref_label(value),
        _ => format!("{ty:?}"),
    }
}

fn collect_service_diagnostics(
    api: &ApiSurface,
    known_names: &AHashSet<&str>,
    opaque: &OpaqueTypes<'_>,
    service: &ServiceDef,
    diagnostics: &mut Vec<ValidationDiagnostic>,
) {
    collect_method_diagnostics(
        api,
        known_names,
        opaque,
        &format!("service {} constructor", service.name),
        &service.constructor,
        false,
        diagnostics,
    );
    for configurator in &service.configurators {
        collect_method_diagnostics(
            api,
            known_names,
            opaque,
            &format!("service {} configurator {}", service.name, configurator.name),
            configurator,
            false,
            diagnostics,
        );
    }
    for registration in &service.registrations {
        let item_path = format!("service {} registration {}", service.name, registration.method);
        for param in &registration.metadata_params {
            collect_type_ref_diagnostics(
                api,
                known_names,
                &format!("{item_path} metadata param {}", param.name),
                &param.ty,
                diagnostics,
            );
        }
        collect_type_ref_diagnostics(api, known_names, &item_path, &registration.return_type, diagnostics);
        for variant in &registration.variants {
            for param in &variant.signature_params {
                collect_type_ref_diagnostics(
                    api,
                    known_names,
                    &format!("{item_path} variant {} param {}", variant.name, param.name),
                    &param.ty,
                    diagnostics,
                );
            }
            if let Some(wrapper_call) = &variant.wrapper_call {
                for arg in &wrapper_call.args {
                    if let crate::core::ir::WrapperConstructorArg::Free { param } = arg {
                        collect_type_ref_diagnostics(
                            api,
                            known_names,
                            &format!("{item_path} variant {} wrapper param {}", variant.name, param.name),
                            &param.ty,
                            diagnostics,
                        );
                    }
                }
            }
        }
    }
    for entrypoint in &service.entrypoints {
        let item_path = format!("service {} entrypoint {}", service.name, entrypoint.method);
        for param in &entrypoint.params {
            collect_type_ref_diagnostics(
                api,
                known_names,
                &format!("{item_path} param {}", param.name),
                &param.ty,
                diagnostics,
            );
        }
        collect_type_ref_diagnostics(api, known_names, &item_path, &entrypoint.return_type, diagnostics);
    }
}

fn collect_handler_contract_diagnostics(
    api: &ApiSurface,
    known_names: &AHashSet<&str>,
    opaque: &OpaqueTypes<'_>,
    contract: &HandlerContractDef,
    diagnostics: &mut Vec<ValidationDiagnostic>,
) {
    collect_method_diagnostics(
        api,
        known_names,
        opaque,
        &format!("handler contract {} dispatch", contract.trait_name),
        &contract.dispatch,
        false,
        diagnostics,
    );
    for method in &contract.optional_methods {
        collect_method_diagnostics(
            api,
            known_names,
            opaque,
            &format!(
                "handler contract {} optional method {}",
                contract.trait_name, method.name
            ),
            method,
            false,
            diagnostics,
        );
    }
    for (label, maybe_type) in [
        ("wire request", contract.wire_request_type.as_deref()),
        ("wire response", contract.wire_response_type.as_deref()),
    ] {
        if let Some(type_name) = maybe_type {
            collect_type_ref_diagnostics(
                api,
                known_names,
                &format!("handler contract {} {label}", contract.trait_name),
                &TypeRef::Named(type_name.to_string()),
                diagnostics,
            );
        }
    }
}

fn collect_type_ref_diagnostics(
    api: &ApiSurface,
    known_names: &AHashSet<&str>,
    item_path: &str,
    ty: &TypeRef,
    diagnostics: &mut Vec<ValidationDiagnostic>,
) {
    match ty {
        TypeRef::Named(name) if name == "Value" || name == "JsonValue" => {
            diagnostics.push(ValidationDiagnostic::error(
                ValidationCode::JsonValueResolutionAmbiguous,
                api.crate_name.clone(),
                Some(item_path.to_string()),
                format!("bare `{name}` cannot prove it is serde_json::Value"),
                "import or expose serde_json::Value with a resolved path, or configure the type explicitly",
            ))
        }
        TypeRef::Named(name) if !known_names.contains(name.as_str()) => {
            diagnostics.push(ValidationDiagnostic::error(
                ValidationCode::UnknownNamedType,
                api.crate_name.clone(),
                Some(item_path.to_string()),
                format!("named type `{name}` is not present in the extracted API surface"),
                "include the type in the public API, configure it as opaque/excluded, or add a bridge rule",
            ));
        }
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => {
            collect_type_ref_diagnostics(api, known_names, item_path, inner, diagnostics);
        }
        TypeRef::Map(key, value) => {
            collect_type_ref_diagnostics(api, known_names, item_path, key, diagnostics);
            collect_type_ref_diagnostics(api, known_names, item_path, value, diagnostics);
        }
        _ => {}
    }
}
