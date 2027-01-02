use std::collections::BTreeSet;
use std::path::Path;

use crate::backends::kotlin::{emit_kdoc_pub, kotlin_type_str_pub, to_lower_camel};
use crate::backends::kotlin_android::naming;
use crate::backends::kotlin_android::template_env;
use crate::backends::kotlin_android::trait_bridge;
use crate::core::backend::GeneratedFile;
use crate::core::config::{Language, ResolvedCrateConfig, TraitBridgeConfig};
use crate::core::ir::{ApiSurface, TypeDef, TypeRef};
use crate::core::jni::bridge_class_name;

use super::assemble_kt_content;

pub(super) fn emit_trait_interfaces(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    kotlin_source_dir: &Path,
    package: &str,
    files: &mut Vec<GeneratedFile>,
) {
    let kotlin_android_excluded_function_names = naming::excluded_function_names(config);

    let effective_excluded_types = effective_excluded_types(api, config, &kotlin_android_excluded_function_names);

    for bridge in config.trait_bridges_for(Language::KotlinAndroid) {
        if bridge
            .exclude_languages
            .iter()
            .any(|language| language == "kotlin_android")
        {
            continue;
        }

        if let Some(param_name) = &bridge.param_name
            && kotlin_android_excluded_function_names.contains(param_name.as_str())
        {
            continue;
        }
        let Some(trait_def) = api
            .types
            .iter()
            .find(|typ| typ.is_trait && typ.name == bridge.trait_name && !typ.binding_excluded)
        else {
            continue;
        };

        for (filename, content) in
            trait_bridge_sources(api, config, bridge, trait_def, &effective_excluded_types, package)
        {
            files.push(GeneratedFile {
                path: kotlin_source_dir.join(filename),
                content,
                generated_header: false,
            });
        }
    }
}

/// The files a JNI binding needs to register a host implementation of one trait: `I<Trait>`, the
/// `<Trait>Bridge` object and the dispatcher that wraps the implementation.
pub(crate) fn trait_bridge_sources(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    bridge: &TraitBridgeConfig,
    trait_def: &TypeDef,
    excluded_types: &std::collections::HashSet<String>,
    package: &str,
) -> Vec<(String, String)> {
    let mut files = vec![trait_interface_source(api, bridge, trait_def, excluded_types, package)];
    files.extend(trait_bridge::gen_trait_bridge_files_with_exceptions(
        package,
        &trait_def.name,
        bridge,
        trait_def,
        &bridge_class_name(&config.name),
        api,
        trait_bridge::DispatcherOptions {
            excluded_types,
            preserve_exceptions: config.trait_bridge_preserves_error_source(Language::Jni),
        },
    ));
    files
}

fn effective_excluded_types(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    kotlin_android_excluded_function_names: &std::collections::HashSet<&str>,
) -> std::collections::HashSet<String> {
    let mut effective_excluded_types: std::collections::HashSet<String> = config
        .kotlin_android
        .as_ref()
        .map(|c| c.exclude_types.iter().cloned().collect())
        .unwrap_or_default();
    for bridge in config.trait_bridges_for(Language::KotlinAndroid) {
        if bridge.exclude_languages.iter().any(|l| l == "kotlin_android")
            && let Some(alias) = &bridge.type_alias
        {
            effective_excluded_types.insert(alias.clone());
        }
        if let Some(name) = bridge.param_name.as_deref()
            && kotlin_android_excluded_function_names.contains(name)
            && let Some(alias) = &bridge.type_alias
        {
            effective_excluded_types.insert(alias.clone());
        }
    }
    for name in api.excluded_type_paths.keys() {
        effective_excluded_types.insert(name.clone());
    }
    effective_excluded_types
}

fn trait_interface_source(
    api: &ApiSurface,
    bridge: &TraitBridgeConfig,
    trait_def: &TypeDef,
    effective_excluded_types: &std::collections::HashSet<String>,
    package: &str,
) -> (String, String) {
    let interface_name = format!("I{}", trait_def.name);
    let mut imports = BTreeSet::new();
    let mut body = String::new();
    emit_kdoc_pub(&mut body, &trait_def.doc, "");
    body.push_str(&template_env::render(
        "trait_interface_header.jinja",
        crate::alef_context! {
            interface_name => interface_name,
        },
    ));
    if bridge.super_trait.is_some() {
        body.push_str("    fun name(): String\n");
        body.push_str("    fun version(): String\n");
        body.push_str("    fun initialize() {}\n");
        body.push_str("    fun shutdown() {}\n");
        body.push_str("    fun description(): String = \"\"\n");
        body.push_str("    fun author(): String = \"\"\n");
    }
    emit_trait_methods(
        api,
        bridge,
        trait_def,
        effective_excluded_types,
        &mut imports,
        &mut body,
    );
    body.push_str("}\n");

    (
        format!("{interface_name}.kt"),
        assemble_kt_content(package, &imports, &body),
    )
}

/// Format a trait/interface method signature, wrapping long signatures across
/// multiple lines to avoid AGP parser cascade errors on lines >=115 chars.
///
/// When the full single-line signature would exceed ~110 chars, emits a
/// multi-line form with parameters indented and trailing commas:
///
/// ```kotlin
///     suspend fun extractFile(
///         path: java.nio.file.Path,
///         mimeType: String,
///         config: ExtractionConfig,
///     ): ExtractionResult
/// ```
///
/// Short signatures remain single-line. Empty parameter lists are always
/// single-line even if return type is long.
pub fn format_method_signature(suspend_keyword: &str, method_name: &str, params: &str, return_type: &str) -> String {
    let base_sig = format!("{suspend_keyword}fun {method_name}(");
    let indent = "    ";
    let full_sig_no_newline = format!(
        "{indent}{base_sig}{params}{}{}",
        if return_type == "Unit" { "" } else { "): " },
        return_type
    );

    const THRESHOLD: usize = 110;

    if params.is_empty() || full_sig_no_newline.len() < THRESHOLD {
        if return_type == "Unit" {
            format!("{indent}{base_sig}{params})\n")
        } else {
            format!("{indent}{base_sig}{params}): {return_type}\n")
        }
    } else {
        let mut result = format!("{indent}{base_sig}\n");
        for param in params.split(", ") {
            result.push_str("        ");
            result.push_str(param);
            result.push_str(",\n");
        }
        if return_type == "Unit" {
            result.push_str("    )\n");
        } else {
            result.push_str(&template_env::render(
                "trait_method_return_line.jinja",
                crate::alef_context! {
                    return_type => return_type,
                },
            ));
        }
        result
    }
}

fn emit_trait_methods(
    api: &ApiSurface,
    bridge: &TraitBridgeConfig,
    trait_def: &TypeDef,
    excluded_types: &std::collections::HashSet<String>,
    imports: &mut BTreeSet<String>,
    body: &mut String,
) {
    let visible_type_names: std::collections::HashSet<&str> = api
        .types
        .iter()
        .filter(|t| !t.binding_excluded && !excluded_types.contains(&t.name))
        .map(|t| t.name.as_str())
        .chain(api.enums.iter().map(|e| e.name.as_str()))
        .collect();
    let opaque_type_names: std::collections::HashSet<String> = api
        .types
        .iter()
        .filter(|t| t.is_opaque)
        .map(|t| t.name.clone())
        .collect();

    for method in &trait_def.methods {
        if method.sanitized || method.is_static {
            continue;
        }
        emit_kdoc_pub(body, &method.doc, "    ");
        let suspend_keyword = if method.is_async { "suspend " } else { "" };
        let method_name = to_lower_camel(&method.name);
        let (params, return_type) = method_signature_types(
            bridge,
            method,
            &visible_type_names,
            &opaque_type_names,
            &|name| is_hidden_type(api, name),
            imports,
        );
        let params = params
            .iter()
            .map(|(name, ty)| format!("{name}: {ty}"))
            .collect::<Vec<_>>()
            .join(", ");
        let mut signature = format_method_signature(suspend_keyword, &method_name, &params, &return_type);
        if method.has_default_impl {
            let message = format!("I{}.{} is not overridden", trait_def.name, method_name);
            signature = format!(
                "{} {{\n        throw UnsupportedOperationException(\"{message}\")\n    }}\n",
                signature.trim_end()
            );
        }
        body.push_str(&signature);
    }
}

/// Map a `TypeRef` to its Kotlin representation, substituting `String` for any
/// `Named` type that is not in the set of visible (generated) types.
/// This prevents excluded/internal types like `InternalDocument` from appearing
/// in trait interface signatures where they are not defined.
fn kotlin_type_str_visible(
    ty: &crate::core::ir::TypeRef,
    optional: bool,
    visible_type_names: &std::collections::HashSet<&str>,
    imports: &mut BTreeSet<String>,
) -> String {
    match ty {
        crate::core::ir::TypeRef::Named(name) if !visible_type_names.contains(name.as_str()) => {
            if optional {
                "String?".to_string()
            } else {
                "String".to_string()
            }
        }
        crate::core::ir::TypeRef::Optional(inner) => kotlin_type_str_visible(inner, true, visible_type_names, imports),
        other => kotlin_type_str_pub(other, optional, imports),
    }
}

/// The parameter names with their Kotlin types, and the return type, that `I<Trait>` declares for
/// `method`. `is_hidden` says whether the binding declares no type of that name.
pub(crate) fn method_signature_types(
    bridge: &TraitBridgeConfig,
    method: &crate::core::ir::MethodDef,
    visible_type_names: &std::collections::HashSet<&str>,
    opaque_type_names: &std::collections::HashSet<String>,
    is_hidden: &dyn Fn(&str) -> bool,
    imports: &mut BTreeSet<String>,
) -> (Vec<(String, String)>, String) {
    let render = |ty: &TypeRef, optional: bool, imports: &mut BTreeSet<String>| {
        let ty = substitute_trait_carrier_type(bridge, is_hidden, ty);
        kotlin_type_str_visible(&ty, optional, visible_type_names, imports)
    };
    let params = method
        .params
        .iter()
        .map(|param| (to_lower_camel(&param.name), render(&param.ty, param.optional, imports)))
        .collect();
    let writeback = crate::codegen::generators::trait_bridge::writeback_param(method, opaque_type_names);
    // A `&mut` DTO post-processor returns the (optionally) updated value so the bridge can write
    // it back; `null` means the host left it unchanged.
    let return_type = match writeback {
        Some(param) => format!("{}?", render(&param.ty, false, imports)),
        None => render(&method.return_type, false, imports),
    };
    (params, return_type)
}

/// Whether the API surface has no type of this name that a trait signature could spell.
fn is_hidden_type(api: &ApiSurface, name: &str) -> bool {
    api.excluded_type_paths.contains_key(name)
        || api
            .types
            .iter()
            .any(|typ| typ.name == name && (typ.binding_excluded || typ.is_opaque))
}

fn substitute_trait_carrier_type(
    bridge: &TraitBridgeConfig,
    is_hidden: &dyn Fn(&str) -> bool,
    ty: &TypeRef,
) -> TypeRef {
    let substitute = |ty: &TypeRef| Box::new(substitute_trait_carrier_type(bridge, is_hidden, ty));
    match ty {
        TypeRef::Named(name) if bridge.context_type.as_deref() == Some(name.as_str()) && is_hidden(name) => {
            bridge.result_type.clone().map_or_else(|| ty.clone(), TypeRef::Named)
        }
        TypeRef::Optional(inner) => TypeRef::Optional(substitute(inner)),
        TypeRef::Vec(inner) => TypeRef::Vec(substitute(inner)),
        TypeRef::Map(key, value) => TypeRef::Map(substitute(key), substitute(value)),
        other => other.clone(),
    }
}

#[cfg(test)]
mod writeback_tests {
    use super::*;
    use crate::core::ir::{MethodDef, ParamDef, ReceiverKind};

    /// #1049: a `&mut` post-processor document cannot be mutated through a Kotlin value, so the
    /// generated interface returns the (optionally) updated document and the dispatcher's `ok`
    /// slot carries it back to Rust.
    #[test]
    fn mut_dto_post_processor_returns_updated_document() {
        let trait_def = TypeDef {
            name: "PostProcessor".to_string(),
            rust_path: "my_lib::PostProcessor".to_string(),
            is_trait: true,
            methods: vec![MethodDef {
                name: "process".to_string(),
                params: vec![ParamDef {
                    name: "document".to_string(),
                    ty: TypeRef::Named("Document".to_string()),
                    is_ref: true,
                    is_mut: true,
                    ..Default::default()
                }],
                return_type: TypeRef::Unit,
                receiver: Some(ReceiverKind::Ref),
                error_type: Some("my_lib::Error".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let api = ApiSurface {
            crate_name: "my-lib".to_string(),
            version: "1.0.0".to_string(),
            types: vec![
                trait_def.clone(),
                TypeDef {
                    name: "Document".to_string(),
                    rust_path: "my_lib::Document".to_string(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let bridge = TraitBridgeConfig {
            trait_name: "PostProcessor".to_string(),
            ..Default::default()
        };
        let mut imports = BTreeSet::new();
        let mut body = String::new();
        emit_trait_methods(
            &api,
            &bridge,
            &trait_def,
            &std::collections::HashSet::new(),
            &mut imports,
            &mut body,
        );

        assert!(
            body.contains("process(document: Document): Document?"),
            "write-back method must return the updated document:\n{body}"
        );
    }
}
