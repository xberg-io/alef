//! Kotlin JVM binding generator — orchestration and `KotlinBackend` impl.
//!
//! The `KotlinBackend` struct implements [`Backend`] and dispatches to the
//! appropriate target-specific emitter based on the configured [`KotlinTarget`].

mod components;
mod helpers;
pub mod jni_emitter;
pub mod literal_normalizer;
mod object_wrapper;
pub mod service_api;
mod shared;
mod traits;
mod typealiases;

use crate::backends::kotlin::naming::kotlin_target;
use crate::backends::kotlin::template_env;
use crate::core::backend::{Backend, BuildConfig, BuildDependency, Capabilities, GeneratedFile};
use crate::core::config::{AdapterPattern, KotlinFfiStyle, KotlinTarget, Language, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, EnumDef, ErrorDef, FunctionDef, MethodDef, ParamDef, TypeDef, TypeRef};
use crate::core::jni::bridge_class_name;
use std::collections::BTreeSet;
use std::path::PathBuf;

pub(crate) use object_wrapper::{default_constructible_type_names, kotlin_field_default};
pub use shared::{
    ValueMethodBridge, byte_array_jackson_module, duration_millis_jackson_module, escape_kotlin_ident,
    kotlin_field_name, kotlin_field_name_with_type, to_lower_camel, to_lower_camel_unescaped, to_pascal_case,
    to_screaming_snake,
};

pub fn emit_type_pub(ty: &TypeDef, out: &mut String, imports: &mut BTreeSet<String>) {
    object_wrapper::emit_type_with_imports(
        ty,
        out,
        imports,
        &std::collections::HashMap::new(),
        &std::collections::HashSet::new(),
        &std::collections::HashSet::new(),
        None,
    )
}

/// Like [`emit_type_pub`] but also threads an enum-name → default-variant map
/// so that fields whose declared type is a Named enum (e.g. `HeadingStyle`)
/// receive a constructor default like `= HeadingStyle.ATX`. The Jackson
/// Kotlin module otherwise raises `MissingKotlinParameterException` when the
/// wire JSON omits the key, which is the common case for partial-update
/// payloads sent from test fixtures (`mapper.readValue("{\"x\":true}",
/// ParseOptions::class.java)`).
pub fn emit_type_pub_with_enum_defaults(
    ty: &TypeDef,
    out: &mut String,
    imports: &mut BTreeSet<String>,
    enum_defaults: &std::collections::HashMap<String, String>,
) {
    object_wrapper::emit_type_with_imports(
        ty,
        out,
        imports,
        enum_defaults,
        &std::collections::HashSet::new(),
        &std::collections::HashSet::new(),
        None,
    )
}

/// Like [`emit_type_pub_with_enum_defaults`] but also threads the set of
/// sealed-class names (Rust enums with `serde_tag` or `serde_untagged`).
/// Fields whose declared type references one of these names receive a
/// `@field:JsonSerialize(\`as\` = …)` (or `contentAs` for collections)
/// annotation so Jackson dispatches the parent's custom serializer instead
/// of the variant's default POJO serializer.  See `emit_type_with_imports`
/// for the full rationale.
pub fn emit_type_pub_with_enum_defaults_and_sealed_classes(
    ty: &TypeDef,
    out: &mut String,
    imports: &mut BTreeSet<String>,
    enum_defaults: &std::collections::HashMap<String, String>,
    sealed_class_names: &std::collections::HashSet<String>,
) {
    object_wrapper::emit_type_with_imports(
        ty,
        out,
        imports,
        enum_defaults,
        sealed_class_names,
        &std::collections::HashSet::new(),
        None,
    )
}

/// Like [`emit_type_pub_with_enum_defaults_and_sealed_classes`] but also threads
/// the set of non-enum data class type names that have a Rust `Default` impl AND
/// whose Kotlin emission gives every constructor parameter a default value.
/// Fields whose declared type references such a name receive a constructor
/// default like `= PreprocessingOptions()` — preventing Jackson's Kotlin module
/// from raising `MissingKotlinParameterException` when the wire JSON omits the
/// nested struct.
///
/// `value_method_bridge` carries the JNI Bridge object that backs data-class
/// instance methods. Pass `None` for targets without one: the methods are then
/// omitted from the data class rather than emitted with a body that throws.
pub fn emit_type_pub_with_defaults_sealed_and_constructible(
    ty: &TypeDef,
    out: &mut String,
    imports: &mut BTreeSet<String>,
    enum_defaults: &std::collections::HashMap<String, String>,
    sealed_class_names: &std::collections::HashSet<String>,
    default_constructible_types: &std::collections::HashSet<String>,
    value_method_bridge: Option<ValueMethodBridge<'_>>,
) {
    object_wrapper::emit_type_with_imports(
        ty,
        out,
        imports,
        enum_defaults,
        sealed_class_names,
        default_constructible_types,
        value_method_bridge,
    )
}

pub fn emit_enum_pub(en: &EnumDef, out: &mut String, package: &str, text_types: &[String]) {
    object_wrapper::emit_enum(en, out, package, text_types)
}

/// Whether the emitted sealed class carries Jackson's declarative polymorphism
/// (`@JsonTypeInfo` + `@JsonSubTypes`) rather than a hand-written serializer pair.
///
/// Callers building the `sealed_class_names` set for [`emit_type_pub_with_enum_defaults_and_sealed_classes`]
/// must leave these out: the set exists only to pin a field's declared type at the custom
/// serializer, and a declarative type has none to pin.
pub fn enum_uses_declarative_polymorphism_pub(en: &EnumDef) -> bool {
    object_wrapper::enum_uses_declarative_polymorphism(en)
}

pub(crate) use object_wrapper::{
    NativeThrow, emit_error_class, emit_error_factory, error_factory_name, interpolate_error_message_template,
};

pub fn emit_error_type_pub(error: &ErrorDef, out: &mut String, imports: &mut BTreeSet<String>) {
    object_wrapper::emit_error_type_with_imports(error, out, imports)
}

/// Emit cleaned KDoc for a documentation string. Re-exported for sibling
/// crates (alef-backend-kotlin-android) so they can attach KDoc to their own
/// emitted declarations without depending on `alef-codegen` directly.
pub fn emit_kdoc_pub(out: &mut String, doc: &str, indent: &str) {
    helpers::emit_cleaned_kdoc(out, doc, indent);
}

fn effective_kotlin_exclude_types(config: &ResolvedCrateConfig, api: &ApiSurface) -> std::collections::HashSet<String> {
    let mut exclude_types: std::collections::HashSet<String> = config
        .ffi
        .as_ref()
        .map(|c| c.exclude_types.iter().cloned().collect())
        .unwrap_or_default();
    if let Some(kotlin) = &config.kotlin {
        exclude_types.extend(kotlin.exclude_types.iter().cloned());
    }
    if let Some(java) = &config.java {
        exclude_types.extend(java.exclude_types.iter().cloned());
    }
    exclude_types.extend(config.exclude.types.iter().cloned());
    exclude_types.extend(api.types.iter().filter(|t| t.binding_excluded).map(|t| t.name.clone()));
    exclude_types.extend(
        config
            .opaque_types
            .iter()
            .filter(|(_, path)| path.contains('<'))
            .map(|(name, _)| name.clone()),
    );
    exclude_types
}

/// The types the JNI crate leaves out, and those this binding does.
fn jni_unexported_types(config: &ResolvedCrateConfig) -> std::collections::HashSet<String> {
    let ffi = config.ffi.iter().flat_map(|c| &c.exclude_types);
    let android = config.kotlin_android.iter().flat_map(|c| &c.exclude_types);
    let kotlin = config.kotlin.iter().flat_map(|c| &c.exclude_types);
    ffi.chain(android).chain(kotlin).cloned().collect()
}

fn effective_kotlin_exclude_functions(config: &ResolvedCrateConfig) -> std::collections::HashSet<String> {
    let mut exclude_functions: std::collections::HashSet<String> = config
        .ffi
        .as_ref()
        .map(|c| c.exclude_functions.iter().cloned().collect())
        .unwrap_or_default();
    if let Some(kotlin) = &config.kotlin {
        exclude_functions.extend(kotlin.exclude_functions.iter().cloned());
    }
    exclude_functions
}

fn type_ref_references_excluded(ty: &TypeRef, exclude_types: &std::collections::HashSet<String>) -> bool {
    exclude_types.iter().any(|name| ty.references_named(name))
}

fn method_references_excluded(method: &MethodDef, exclude_types: &std::collections::HashSet<String>) -> bool {
    type_ref_references_excluded(&method.return_type, exclude_types)
        || method
            .params
            .iter()
            .any(|param| type_ref_references_excluded(&param.ty, exclude_types))
}

fn function_references_excluded(func: &FunctionDef, exclude_types: &std::collections::HashSet<String>) -> bool {
    type_ref_references_excluded(&func.return_type, exclude_types)
        || func
            .params
            .iter()
            .any(|param| type_ref_references_excluded(&param.ty, exclude_types))
}

/// Format a function parameter with its Kotlin type, collecting any needed imports.
pub fn format_param_pub(p: &ParamDef, imports: &mut BTreeSet<String>) -> String {
    object_wrapper::format_param_with_imports(p, imports)
}

/// Render a Kotlin type reference, collecting any needed imports.
pub fn kotlin_type_str_pub(ty: &TypeRef, optional: bool, imports: &mut BTreeSet<String>) -> String {
    object_wrapper::kotlin_type_with_string_imports(ty, optional, imports)
}

/// Emit a JVM function body (delegates to Bridge) inside an `object` block.
///
/// The empty `client_type_names` slice means callers from non-JVM emitters
/// (Android, MPP common-source) opt out of client-type wrapping. Returning a
/// client type from a flat function in those targets requires a backend-
/// specific surface that hasn't been wired up.
pub fn emit_function_jvm(f: &FunctionDef, out: &mut String, imports: &mut BTreeSet<String>, java_package: &str) {
    object_wrapper::emit_function(
        f,
        out,
        imports,
        java_package,
        &std::collections::HashSet::new(),
        &ahash::AHashSet::new(),
    )
}

/// Emit one Kotlin coroutine-wrapper file per opaque client type.
///
/// Returns an empty `Vec` when no type in the API surface has methods (flat-function
/// APIs like sample_core keep working unchanged). Otherwise, returns one
/// [`GeneratedFile`] per client type, each named after the wrapped type
/// (e.g. `Router.kt`, `GraphQLRouteConfig.kt`, `DefaultClient.kt`).
///
/// Splitting per type — instead of bundling unrelated wrappers into a single
/// `DefaultClient.kt` — prevents two failure modes that the bundled form invited:
///   1. Stale-orphan duplication: when the set of qualifying client types shrank
///      between alef versions (e.g. a type moved into `[crates.exclude]`), the
///      bundled `DefaultClient.kt` from the old run was overwritten in place but
///      any per-type files from older alef versions lingered with duplicate
///      `class Foo : AutoCloseable` declarations (compile error: "Redeclaration").
///   2. Misleading file naming: `DefaultClient.kt` containing `class Router` /
///      `class GraphQLRouteConfig` is unintuitive for IDE navigation and
///      file-grep workflows.
///
/// Each emitted Kotlin class wraps the sibling Java facade type (same simple
/// name) and re-exposes each instance method as a Kotlin `suspend` function
/// that hops onto `Dispatchers.IO` before the blocking JNI call. Streaming
/// adapters (pattern = `streaming`) whose `owner_type` matches a client type
/// are also emitted as plain (non-suspend) wrapper methods that return
/// `Flow<ChunkType>` — iteration uses `callbackFlow`, so the caller controls
/// the thread context.
pub fn emit_jvm_client_class(api: &ApiSurface, config: &ResolvedCrateConfig) -> Vec<GeneratedFile> {
    emit_jvm_client_class_with_package(api, config, None)
}

/// Variant of [`emit_jvm_client_class`] that lets callers override the
/// emitted Kotlin package. The kotlin/android backend uses this to thread
/// `[crates.kotlin_android] package` through instead of falling back to the
/// generic `[crates.kotlin] package` accessor (which would derive a
/// `com.github.<org>` fallback from the GitHub URL when the JVM-only Kotlin
/// crate config is absent).
pub fn emit_jvm_client_class_with_package(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    kotlin_package_override: Option<&str>,
) -> Vec<GeneratedFile> {
    let exclude_types = effective_kotlin_exclude_types(config, api);
    let is_client_type = |t: &&TypeDef| {
        t.is_opaque
            && !t.is_trait
            && !exclude_types.contains(&t.name)
            && t.methods
                .iter()
                .any(|m| !m.sanitized && !m.is_static && !method_references_excluded(m, &exclude_types))
    };
    let client_types: Vec<&TypeDef> = api.types.iter().filter(is_client_type).collect();
    if client_types.is_empty() {
        return Vec::new();
    }

    let java_package = config.java_package();
    let configured_kotlin_package = kotlin_package_override
        .map(str::to_string)
        .unwrap_or_else(|| config.kotlin_package());
    let package = if configured_kotlin_package == java_package {
        format!("{configured_kotlin_package}.kt")
    } else {
        configured_kotlin_package.clone()
    };

    let kotlin_root = config
        .output_for("kotlin")
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| "packages/kotlin".to_string());
    let kotlin_root_path = std::path::PathBuf::from(&kotlin_root);
    let package_path = package.replace('.', "/");

    let streaming_adapters: Vec<&crate::core::config::AdapterConfig> = config
        .adapters
        .iter()
        .filter(|a| matches!(a.pattern, AdapterPattern::Streaming))
        .filter(|a| !a.skip_languages.iter().any(|l| l == "kotlin"))
        .collect();

    let needs_java_pkg_imports = package != java_package;

    client_types
        .iter()
        .map(|ty| {
            emit_client_type_file(
                ty,
                &package,
                &java_package,
                &package_path,
                &kotlin_root_path,
                config,
                &exclude_types,
                &streaming_adapters,
                needs_java_pkg_imports,
            )
        })
        .collect()
}

/// Emit a single `<ClassName>.kt` file wrapping one opaque Java facade type.
#[allow(clippy::too_many_arguments)]
fn emit_client_type_file(
    ty: &TypeDef,
    package: &str,
    java_package: &str,
    package_path: &str,
    kotlin_root_path: &std::path::Path,
    config: &ResolvedCrateConfig,
    exclude_types: &std::collections::HashSet<String>,
    streaming_adapters: &[&crate::core::config::AdapterConfig],
    needs_java_pkg_imports: bool,
) -> GeneratedFile {
    let class_name = &ty.name;

    let mut imports: BTreeSet<String> = BTreeSet::new();

    let has_async = ty.methods.iter().any(|m| !m.sanitized && m.is_async);
    if has_async {
        imports.insert("import kotlinx.coroutines.Dispatchers".to_string());
        imports.insert("import kotlinx.coroutines.withContext".to_string());
    }

    let owned_streaming_adapters: Vec<&crate::core::config::AdapterConfig> = streaming_adapters
        .iter()
        .copied()
        .filter(|a| a.owner_type.as_deref() == Some(class_name.as_str()))
        .collect();
    if !owned_streaming_adapters.is_empty() {
        imports.insert("import kotlinx.coroutines.Dispatchers".to_string());
        imports.insert("import kotlinx.coroutines.flow.Flow".to_string());
        imports.insert("import kotlinx.coroutines.flow.flowOn".to_string());
    }

    let mut scan_imports: BTreeSet<String> = BTreeSet::new();
    for m in ty
        .methods
        .iter()
        .filter(|m| !m.sanitized && !m.is_static && !method_references_excluded(m, exclude_types))
    {
        kotlin_type_str_pub(&m.return_type, false, &mut scan_imports);
        for p in &m.params {
            format_param_pub(p, &mut scan_imports);
        }
    }
    imports.extend(scan_imports);

    if needs_java_pkg_imports {
        let mut user_types: BTreeSet<String> = BTreeSet::new();
        for m in ty
            .methods
            .iter()
            .filter(|m| !m.sanitized && !m.is_static && !method_references_excluded(m, exclude_types))
        {
            collect_user_types(&m.return_type, &mut user_types);
            for p in &m.params {
                collect_user_types(&p.ty, &mut user_types);
            }
        }
        for adapter in &owned_streaming_adapters {
            if let Some(item) = adapter.item_type.as_deref() {
                user_types.insert(item.to_string());
            }
            for p in &adapter.params {
                let simple = p.ty.rsplit("::").next().unwrap_or(&p.ty);
                if simple.chars().next().is_some_and(char::is_uppercase) {
                    user_types.insert(simple.to_string());
                }
            }
        }
        for ty_name in &user_types {
            imports.insert(format!("import {java_package}.{ty_name}"));
        }
    }

    let mut body = String::new();

    let java_fqn = format!("{java_package}.{class_name}");
    body.push_str(&template_env::render(
        "client_class_header.jinja",
        crate::alef_context! {
            java_fqn => java_fqn,
            class_name => class_name,
        },
    ));

    let needs_mapper = ty
        .methods
        .iter()
        .filter(|m| !m.sanitized && !m.is_static && !method_references_excluded(m, exclude_types))
        .any(|m| m.params.iter().any(|p| matches!(p.ty, TypeRef::Json)));
    if needs_mapper {
        body.push_str("    private companion object {\n");
        body.push_str("        private val MAPPER = com.fasterxml.jackson.databind.ObjectMapper()\n");
        body.push_str("    }\n\n");
    }

    let mut method_imports: BTreeSet<String> = BTreeSet::new();
    for method in ty
        .methods
        .iter()
        .filter(|m| !m.sanitized && !m.is_static && !method_references_excluded(m, exclude_types))
    {
        emit_client_method(method, &mut body, &mut method_imports);
    }

    for adapter in &owned_streaming_adapters {
        emit_streaming_client_method(adapter, &mut body);
    }

    body.push_str(&template_env::render(
        "client_close_method.jinja",
        crate::alef_context! {},
    ));
    body.push_str("}\n");

    let content = shared::assemble_kt_file(package, &imports, &body);

    let client_file_name = format!("{class_name}.kt");
    let path = if config.explicit_output.kotlin.is_some() {
        kotlin_root_path.join(&client_file_name)
    } else {
        kotlin_root_path
            .join("src/main/kotlin")
            .join(package_path)
            .join(&client_file_name)
    };

    GeneratedFile {
        path,
        content,
        generated_header: false,
    }
}

/// Emit a single method on a client class, delegating to `inner.<method>(args)`.
///
/// Async methods hop onto `Dispatchers.IO` before invoking the blocking JNI
/// call so the suspend function yields its calling thread for the duration of
/// the request. Unit-returning sync methods drop the `return` keyword.
/// The Kotlin expression `decode`, which reads JSON into the Rust type expression `rust_type`.
///
/// Jackson quotes the value it refuses, so for a type that holds a secret its exception is replaced.
pub(crate) fn redacted_decode(decode: &str, rust_type: &str) -> String {
    if !crate::codegen::secret_errors::is_secret_bearing(rust_type) {
        return decode.to_string();
    }
    format!(
        "try {{ {decode} }} catch (_: Exception) {{ throw com.fasterxml.jackson.databind.JsonMappingException(\
         null, \"Failed to decode JSON (details omitted: they can quote a secret)\") }}"
    )
}

fn emit_client_method(m: &MethodDef, out: &mut String, imports: &mut BTreeSet<String>) {
    if !m.doc.is_empty() {
        for line in m.doc.lines() {
            out.push_str(&template_env::render(
                "line_comment.jinja",
                crate::alef_context! {
                    indent => "    ",
                    line => line,
                },
            ));
        }
    }
    helpers::emit_deprecated_annotation(out, &m.version, "    ");
    let method_name = to_lower_camel(&m.name);
    let return_ty = kotlin_type_str_pub(&m.return_type, false, imports);
    let async_kw = if m.is_async { "suspend " } else { "" };

    let params_with_types: Vec<String> = m.params.iter().map(|p| format_param_pub(p, imports)).collect();
    let call_args: String = m
        .params
        .iter()
        .map(|p| {
            let name = to_lower_camel(&p.name);
            if matches!(p.ty, TypeRef::Json) {
                format!("MAPPER.writeValueAsString({name})")
            } else {
                name
            }
        })
        .collect::<Vec<_>>()
        .join(", ");

    let optional_suffix = if matches!(m.return_type, TypeRef::Optional(_)) {
        ".orElse(null)"
    } else {
        ""
    };
    out.push_str(&template_env::render(
        "kotlin_client_method.jinja",
        crate::alef_context! {
            async_kw => async_kw,
            method_name => method_name,
            params => params_with_types.join(", "),
            return_type => return_ty,
            call_args => call_args,
            optional_suffix => optional_suffix,
            async => m.is_async,
            unit_return => matches!(m.return_type, TypeRef::Unit),
        },
    ));
}

/// Walk a `TypeRef` and collect every `Named` simple-name into `out`.
///
/// Used by `emit_jvm_client_class_with_package` to derive explicit per-type
/// Kotlin imports for the Java DTO package when the emitted Kotlin file
/// lives in a different (typically sub-) package (e.g. `dev.sample_core.kt`
/// or `dev.sample_core.sample_worker.android`).
fn collect_user_types(ty: &TypeRef, out: &mut BTreeSet<String>) {
    match ty {
        TypeRef::Named(name) => {
            out.insert(name.clone());
        }
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => collect_user_types(inner, out),
        TypeRef::Map(k, v) => {
            collect_user_types(k, out);
            collect_user_types(v, out);
        }
        _ => {}
    }
}

/// Emit a `Flow<ChunkType>` method that drains the `Stream` of the wrapped Java method on the IO
/// dispatcher.
fn emit_streaming_client_method(adapter: &crate::core::config::AdapterConfig, out: &mut String) {
    let method_name = to_lower_camel(&adapter.name);
    let item_type = adapter.item_type.as_deref().unwrap_or("Any");
    let params: Vec<String> = adapter
        .params
        .iter()
        .map(|p| {
            let simple_ty = p.ty.rsplit("::").next().unwrap_or(&p.ty);
            let param_name = to_lower_camel(&p.name);
            format!("{param_name}: {simple_ty}")
        })
        .collect();

    let call_args = adapter
        .params
        .iter()
        .map(|p| to_lower_camel(&p.name))
        .collect::<Vec<_>>()
        .join(", ");

    out.push_str(&template_env::render(
        "kotlin_streaming_client_method.jinja",
        crate::alef_context! {
            method_name => method_name,
            params => params.join(", "),
            item_type => item_type,
            call_args => call_args,
        },
    ));
}

const BRIDGE_ALIAS: &str = "Bridge";

/// Whether the Kotlin package wraps the Java binding, whose `I<Trait>` interfaces and facade are
/// then how a JVM host registers a backend.
pub(crate) fn wraps_java_binding(config: &ResolvedCrateConfig) -> bool {
    config.kotlin.as_ref().and_then(|k| k.mode.as_deref()) != Some("kmp")
        && config.kotlin_ffi_style() != KotlinFfiStyle::Jni
        && config
            .kotlin
            .as_ref()
            .is_none_or(|k| matches!(k.target, KotlinTarget::Jvm))
}

pub struct KotlinBackend;

impl Backend for KotlinBackend {
    fn name(&self) -> &str {
        "kotlin"
    }

    fn language(&self) -> Language {
        Language::Kotlin
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            supports_async: true,
            supports_classes: true,
            supports_enums: true,
            supports_option: true,
            supports_result: true,
            supports_callbacks: false,
            supports_streaming: true,
            supports_service_api: true,
        }
    }

    fn generate_bindings(&self, api: &ApiSurface, config: &ResolvedCrateConfig) -> anyhow::Result<Vec<GeneratedFile>> {
        // Order the IR once, before anything reads it: every emission loop below concatenates
        // api.types/enums/functions/errors into a single generated file in Vec order. ~keep
        let _secrets = crate::codegen::secret_errors::record_secret_bearing_types(api);
        let sorted_api = crate::backends::ir_order::with_sorted_items(api);
        let api = &sorted_api;
        let mode = config.kotlin.as_ref().and_then(|k| k.mode.as_deref());
        if mode == Some("android") {
            anyhow::bail!(
                "`[crates.kotlin] mode = \"android\"` was removed in alef 0.16. \
                 Use `Language::KotlinAndroid` (slug `\"kotlin_android\"`) and the \
                 `alef-backend-kotlin-android` crate instead."
            );
        }
        // Kotlin emits one host member per IR item with no Rust-cfg gating of its own, so every
        // emission path below must first drop what this binding's feature set does not satisfy —
        // cfg-gated methods included. Filtering here rather than per-path keeps the four targets
        // (KMP, JNI, JVM, Native) from drifting apart. ~keep
        crate::codegen::cfg::warn_on_ffi_feature_drift(api, config, Language::Kotlin);
        let expanded_kotlin_features = crate::codegen::cfg::enabled_features_for_language(config, Language::Kotlin);
        let kotlin_features: std::collections::HashSet<&str> =
            expanded_kotlin_features.iter().map(String::as_str).collect();
        let cfg_filtered_api = api.with_cfg_filtered_deep(&kotlin_features);
        let api = &cfg_filtered_api;

        if mode == Some("kmp") {
            let mut files = crate::backends::kotlin::gen_mpp::emit(api, config)?;
            post_process_kotlin_files(&mut files);
            return Ok(files);
        }
        if config.kotlin_ffi_style() == KotlinFfiStyle::Jni {
            // The Android backend writes this source set from its own view of the API (its
            // exclusions, features and private accessors). Any file emitted here too would differ
            // from its one, and generation rejects that. ~keep
            if jni_emitter::android_owns_jni_sources(config) {
                return Ok(Vec::new());
            }
            let mut files = generate_jni(api, config)?;
            post_process_kotlin_files(&mut files);
            return Ok(files);
        }
        let mut files = match kotlin_target(config) {
            KotlinTarget::Jvm => generate_jvm(api, config)?,
            KotlinTarget::Native => crate::backends::kotlin::gen_native::emit(api, config)?,
            KotlinTarget::Multiplatform => crate::backends::kotlin::gen_mpp::emit(api, config)?,
        };
        post_process_kotlin_files(&mut files);
        Ok(files)
    }

    fn build_config(&self) -> Option<BuildConfig> {
        Some(BuildConfig {
            tool: "gradle",
            crate_suffix: "",
            build_dep: BuildDependency::Ffi,
            post_build: vec![],
        })
    }

    fn generate_service_api(
        &self,
        api: &ApiSurface,
        config: &ResolvedCrateConfig,
    ) -> anyhow::Result<Vec<GeneratedFile>> {
        // Order the IR once, before anything reads it: every emission loop below concatenates
        // api.types/enums/functions/errors into a single generated file in Vec order. ~keep
        let sorted_api = crate::backends::ir_order::with_sorted_items(api);
        let api = &sorted_api;
        service_api::generate(api, config)
    }
}

fn generate_jvm(api: &ApiSurface, config: &ResolvedCrateConfig) -> anyhow::Result<Vec<GeneratedFile>> {
    let java_package = config.java_package();
    let module_name = to_pascal_case(&config.name);
    let configured_kotlin_package = config.kotlin_package();
    let package = if configured_kotlin_package == java_package {
        format!("{configured_kotlin_package}.kt")
    } else {
        configured_kotlin_package
    };

    let exclude_functions = effective_kotlin_exclude_functions(config);
    let mut exclude_types = effective_kotlin_exclude_types(config, api);
    let configured_excluded_types = exclude_types.clone();

    let client_type_names: std::collections::HashSet<String> = api
        .types
        .iter()
        .filter(|t| {
            t.is_opaque
                && !t.is_trait
                && !exclude_types.contains(&t.name)
                && t.methods
                    .iter()
                    .any(|m| !m.sanitized && !m.is_static && !method_references_excluded(m, &exclude_types))
        })
        .map(|t| t.name.clone())
        .collect();
    exclude_types.extend(client_type_names.iter().cloned());

    let configured_trait_bridges: std::collections::HashSet<&str> = config
        .trait_bridges_for(Language::Kotlin)
        .map(|b| b.trait_name.as_str())
        .collect();

    let mut imports: BTreeSet<String> = BTreeSet::new();
    let mut body = String::new();

    let exclude_type_names: std::collections::HashSet<&str> = exclude_types.iter().map(String::as_str).collect();
    typealiases::emit_typealiases(
        api,
        &java_package,
        &exclude_type_names,
        &configured_trait_bridges,
        &mut body,
    );

    let trait_type_names: std::collections::HashSet<&str> = api
        .types
        .iter()
        .filter(|t| t.is_trait)
        .map(|t| t.name.as_str())
        .collect();
    let function_uses_trait = |f: &FunctionDef| -> bool {
        f.params
            .iter()
            .any(|p| traits::type_ref_uses_named(&p.ty, &trait_type_names))
    };

    let visible_functions: Vec<&FunctionDef> = api
        .functions
        .iter()
        .filter(|f| {
            !exclude_functions.contains(&f.name)
                && !function_uses_trait(f)
                && !function_references_excluded(f, &exclude_types)
        })
        .collect();

    // A `&mut T` DTO parameter on a unit-returning function cannot be bound as an owned
    // by-value parameter returning nothing: see `object_wrapper::emit_function`'s doc comment
    // (issue #380). Every `&mut` DTO shape the rewrite can't express is rejected here, before
    // any file is generated, rather than emitted as a binding that silently discards the
    // mutation. Uses the true opaque-type set (`is_opaque`), not `client_type_names`/
    // `exclude_type_names` below -- those mix in configured exclusions unrelated to opacity. ~keep
    let opaque_type_names: ahash::AHashSet<String> = api
        .types
        .iter()
        .filter(|t| t.is_opaque)
        .map(|t| t.name.clone())
        .collect();
    crate::codegen::mut_writeback::reject::KOTLIN.reject_dropped_writes(
        api,
        config,
        |name| exclude_functions.contains(name),
        |name| configured_excluded_types.contains(name),
    )?;
    for f in &visible_functions {
        crate::codegen::mut_writeback::reject_unsupported_writeback(
            &f.name,
            &f.params,
            &f.return_type,
            &opaque_type_names,
        )?;
    }

    if !visible_functions.is_empty() {
        imports.insert(format!("import {java_package}.{module_name} as {BRIDGE_ALIAS}"));
        if visible_functions.iter().any(|f| f.is_async) {
            imports.insert("import kotlinx.coroutines.Dispatchers".to_string());
            imports.insert("import kotlinx.coroutines.withContext".to_string());
        }

        body.push_str(&crate::backends::kotlin::template_env::render(
            "object_declaration.jinja",
            crate::alef_context! {
                name => module_name,
            },
        ));
        body.push('\n');
        for f in &visible_functions {
            object_wrapper::emit_function(
                f,
                &mut body,
                &mut imports,
                &java_package,
                &exclude_type_names,
                &opaque_type_names,
            );
            body.push('\n');
        }
        body.push_str("}\n");
    }

    let mut content = String::new();
    content.push_str(crate::core::hash::SELF_MARKING_HEADER_LINE);
    content.push('\n');
    content.push_str(
        "@file:Suppress(\n    \
         \"ktlint:standard:trailing-comma-on-call-site\",\n    \
         \"ktlint:standard:trailing-comma-on-declaration-site\",\n    \
         \"ktlint:standard:spacing-between-declarations-with-comments\",\n    \
         \"ktlint:standard:spacing-between-declarations-with-annotations\",\n    \
         \"ktlint:standard:when-entry-bracing\",\n    \
         \"ktlint:standard:blank-line-between-when-conditions\",\n    \
         \"ktlint:standard:blank-line-before-declaration\",\n    \
         \"ktlint:standard:chain-method-continuation\",\n    \
         \"ktlint:standard:annotation\",\n    \
         \"ktlint:standard:max-line-length\",\n    \
         \"ktlint:standard:no-semi\",\n    \
         \"ktlint:standard:statement-wrapping\",\n    \
         \"MaxLineLength\",\n    \
         \"TooManyFunctions\",\n    \
         \"FunctionParameterNaming\",\n    \
         \"LongParameterList\",\n    \
         \"CyclomaticComplexMethod\",\n    \
         \"LongMethod\",\n    \
         \"MagicNumber\",\n    \
         \"ReturnCount\",\n    \
         \"NestedBlockDepth\",\n\
         )\n\n",
    );
    content.push_str(&crate::backends::kotlin::template_env::render(
        "package_declaration.jinja",
        crate::alef_context! {
            package => package,
        },
    ));
    content.push_str("\n\n");
    for import in &imports {
        content.push_str(import);
        content.push('\n');
    }
    if !imports.is_empty() {
        content.push('\n');
    }
    content.push_str(&body);

    let package_path = package.replace('.', "/");
    let kotlin_root = config
        .output_for("kotlin")
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| "packages/kotlin".to_string());
    let kotlin_root_path = PathBuf::from(&kotlin_root);
    let path = if config.explicit_output.kotlin.is_some() {
        kotlin_root_path.join(format!("{module_name}.kt"))
    } else {
        kotlin_root_path
            .join("src/main/kotlin")
            .join(&package_path)
            .join(format!("{module_name}.kt"))
    };

    let mut files = vec![GeneratedFile {
        path,
        content,
        generated_header: false,
    }];

    files.extend(emit_jvm_client_class(api, config));

    if !config.components.is_empty() {
        files.push(components::generate_panama(config, &package));
    }

    Ok(files)
}

fn generate_jni(api: &ApiSurface, config: &ResolvedCrateConfig) -> anyhow::Result<Vec<GeneratedFile>> {
    // The JNI crate exports nothing for an excluded type, so the bridge declares nothing for it. ~keep
    let exported = crate::backends::kotlin_android::api_without_excluded_types(api, &jni_unexported_types(config));
    let mut files = vec![jni_emitter::emit_jni_bridge_object(&exported, config)];
    let client_file = jni_emitter::emit_jni_client_class(&exported, config, None);
    let has_client = client_file.is_some();
    files.extend(client_file);
    let package = jni_emitter::jni_kotlin_package(config);
    let errors = crate::backends::kotlin_android::gen_bindings::error_sources(&exported, config, &package);
    for (filename, content) in errors {
        files.push(GeneratedFile {
            path: jni_emitter::jni_output_path(config, &filename),
            content,
            generated_header: true,
        });
    }
    let excluded = exported.excluded_type_paths.keys().cloned().collect();
    let mut emitted_dispatcher = false;
    for bridge_cfg in config.trait_bridges_for(Language::Kotlin) {
        // The bridge object declares no external for a bridge excluded from `kotlin_android`. ~keep
        if bridge_cfg.register_fn.is_none() || bridge_cfg.exclude_languages.iter().any(|l| l == "kotlin_android") {
            continue;
        }
        if let Some(trait_def) = api.types.iter().find(|t| t.is_trait && t.name == bridge_cfg.trait_name) {
            for (filename, content) in
                crate::backends::kotlin_android::gen_bindings::trait_interfaces::trait_bridge_sources(
                    &exported, config, bridge_cfg, trait_def, &excluded, &package,
                )
            {
                files.push(GeneratedFile {
                    path: jni_emitter::jni_output_path(config, &filename),
                    content,
                    generated_header: true,
                });
            }
            emitted_dispatcher = true;
        }
    }
    let errors_decode = crate::backends::kotlin_android::gen_bindings::errors_carry_fields(&exported);
    let functions = jni_emitter::kotlin_visible_functions(&exported, config);
    let facade_decodes =
        crate::backends::kotlin_android::gen_bindings::desktop_module_needs_json_mapper(&exported, &functions);
    let facade =
        crate::backends::kotlin_android::gen_bindings::desktop_module_sources(&exported, config, &package, &functions);
    let has_facade = !facade.is_empty();
    for (filename, content) in facade {
        files.push(GeneratedFile {
            path: jni_emitter::jni_output_path(config, &filename),
            content,
            generated_header: true,
        });
    }
    if emitted_dispatcher || errors_decode || facade_decodes {
        let mapper_object = format!("{}Json", bridge_class_name(&config.name));
        files.push(GeneratedFile {
            path: jni_emitter::jni_output_path(config, &format!("{mapper_object}.kt")),
            content: crate::backends::kotlin_android::gen_bindings::shared_json_mapper_content(
                &package,
                &mapper_object,
            ),
            generated_header: true,
        });
    }
    // The client's methods, the facade, the `I<Trait>` signatures and the error fields name the
    // binding's data classes and enums.
    if has_client || has_facade || emitted_dispatcher || errors_decode {
        for (filename, content) in
            crate::backends::kotlin_android::gen_bindings::data_type_sources(&exported, config, &package, &excluded)
        {
            files.push(GeneratedFile {
                path: jni_emitter::jni_output_path(config, &filename),
                content,
                generated_header: true,
            });
        }
    }
    Ok(files)
}

/// Apply post-processing fixes to generated Kotlin files.
fn post_process_kotlin_files(files: &mut [GeneratedFile]) {
    for file in files {
        if file.path.ends_with(".kt") {
            file.content = literal_normalizer::fix_float_literals(&file.content);
        }
    }
}
