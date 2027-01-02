use std::collections::HashSet;
use std::path::Path;

use crate::codegen::naming::kotlin_android_wrapper_object_name;
use crate::core::backend::GeneratedFile;
use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, FunctionDef};

#[cfg(test)]
use crate::core::config::HostCapsuleTypeConfig;

mod capsule_functions;
mod facade_functions;
mod facade_types;
mod handle_wrappers;
mod helpers;

use self::facade_types::jni_param_type_str;

#[cfg(test)]
use self::capsule_functions::emit_capsule_function_wrapper;

/// Emit the shared Jackson mapper object referenced by the facade, every trait dispatcher and the
/// error factories.
pub(super) fn emit_shared_json_mapper(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    kotlin_source_dir: &Path,
    package: &str,
    files: &mut Vec<GeneratedFile>,
) {
    use crate::core::config::Language;

    let has_active_trait_bridge = config.trait_bridges_for(Language::KotlinAndroid).any(|bridge| {
        !bridge
            .exclude_languages
            .iter()
            .any(|language| language == "kotlin_android")
    });
    let visible_functions = visible_functions(api, config);
    let opaque = opaque_type_names(api);
    let facade_needs_jackson = visible_functions
        .iter()
        .any(|function| facade_functions::function_needs_jackson(function, &opaque));
    if !has_active_trait_bridge && !facade_needs_jackson && !super::errors_carry_fields(api) {
        return;
    }
    let mapper_object = format!("{}Json", crate::core::jni::bridge_class_name(&config.name));
    files.push(GeneratedFile {
        path: kotlin_source_dir.join(format!("{mapper_object}.kt")),
        content: super::shared_json_mapper_content(package, &mapper_object),
        generated_header: false,
    });
}

/// Emit `<Module>.kt`, its opaque handle wrappers, and streaming adapters.
pub(super) fn emit_module_kt(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    kotlin_source_dir: &Path,
    package: &str,
    files: &mut Vec<GeneratedFile>,
) {
    emit_module(
        api,
        config,
        kotlin_source_dir,
        package,
        &visible_functions(api, config),
        files,
    );
}

/// The facade and handle wrappers of a desktop `ffi_style = "jni"` binding, which share the
/// Android layout but take `functions` from the `[crates.kotlin]` exclusions.
pub(super) fn desktop_module_sources(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    package: &str,
    functions: &[&FunctionDef],
) -> Vec<(String, String)> {
    let mut files = Vec::new();
    emit_module(api, config, Path::new(""), package, functions, &mut files);
    files
        .into_iter()
        .map(|file| (file.path.to_string_lossy().into_owned(), file.content))
        .collect()
}

/// Whether the facade over `functions` decodes JSON through the shared mapper.
pub(super) fn needs_json_mapper(api: &ApiSurface, functions: &[&FunctionDef]) -> bool {
    let opaque = opaque_type_names(api);
    functions
        .iter()
        .any(|function| facade_functions::function_needs_jackson(function, &opaque))
}

fn emit_module(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    kotlin_source_dir: &Path,
    package: &str,
    visible_functions: &[&FunctionDef],
    files: &mut Vec<GeneratedFile>,
) {
    let module_name = kotlin_android_wrapper_object_name(&config.name);
    let bridge_name = crate::core::jni::bridge_class_name(&config.name);
    let opaque_type_names = opaque_type_names(api);

    handle_wrappers::emit_handle_wrappers(
        api,
        &handle_wrappers::HandleWrapperContext {
            config,
            kotlin_source_dir,
            package,
            bridge_name: &bridge_name,
        },
        files,
        visible_functions,
    );
    if visible_functions.is_empty() {
        return;
    }
    facade_functions::emit_facade(
        facade_functions::FacadeParams {
            config,
            kotlin_source_dir,
            package,
            module_name: &module_name,
            bridge_name: &bridge_name,
            opaque_types: &opaque_type_names,
            functions: visible_functions,
        },
        files,
    );
}

fn opaque_type_names(api: &ApiSurface) -> HashSet<String> {
    api.types
        .iter()
        .filter(|type_def| type_def.is_opaque && !type_def.is_trait)
        .map(|type_def| type_def.name.clone())
        .collect()
}

fn visible_functions<'a>(api: &'a ApiSurface, config: &ResolvedCrateConfig) -> Vec<&'a FunctionDef> {
    let excluded: HashSet<&str> = config
        .kotlin_android
        .as_ref()
        .map(|android| android.exclude_functions.iter().map(String::as_str).collect())
        .unwrap_or_default();
    api.functions
        .iter()
        .filter(|function| {
            !excluded.contains(function.name.as_str())
                && !trait_bridge_manages_android_function(function.name.as_str(), config)
        })
        .collect()
}

fn trait_bridge_manages_android_function(function_name: &str, config: &ResolvedCrateConfig) -> bool {
    config.trait_bridges_for(Language::KotlinAndroid).any(|bridge| {
        !bridge.exclude_languages.iter().any(|lang| lang == "kotlin_android")
            && (bridge.register_fn.as_deref() == Some(function_name)
                || bridge.unregister_fn.as_deref() == Some(function_name)
                || bridge.clear_fn.as_deref() == Some(function_name))
    })
}

#[cfg(test)]
mod tests;
