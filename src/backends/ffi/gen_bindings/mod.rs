mod capsule;
mod components;
mod duplicate_exports;
mod field_ownership;
mod functions;
mod helpers;
mod last_error;
mod legacy_params;
mod lib_rs;
mod lib_setup;
mod rust_literal;
pub(crate) mod service_api;
mod stable_exports;
mod types;

pub(crate) use legacy_params::{LegacyParamEnv, legacy_param_marshalling};

use crate::core::backend::{
    Backend, BuildConfig, BuildDependency, Capabilities, GeneratedFile, TraitBridgeRegistrationSurface,
};
use crate::core::config::{Language, OutputLayout, ResolvedCrateConfig};
use crate::core::ir::ApiSurface;
use std::collections::BTreeSet;
use std::path::PathBuf;

use helpers::{cbindgen_exclude_type_names, gen_build_rs, gen_cbindgen_toml};

/// The C functions the FFI crate generated for `api` defines, for backends that call them
/// directly and must not name one it left out.
pub(crate) fn exported_symbols(api: &ApiSurface, config: &ResolvedCrateConfig) -> anyhow::Result<BTreeSet<String>> {
    let sorted = crate::backends::ir_order::with_sorted_items(api);
    let lib_rs = lib_rs::gen_lib_rs(&sorted, &config.ffi_prefix(), config)?;
    Ok(duplicate_exports::function_names(&lib_rs))
}

pub struct FfiBackend;

impl FfiBackend {}

impl Backend for FfiBackend {
    fn name(&self) -> &str {
        "ffi"
    }

    fn language(&self) -> Language {
        Language::Ffi
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            supports_async: false,
            supports_classes: true,
            supports_enums: true,
            supports_option: true,
            supports_result: true,
            supports_service_api: true,
            ..Capabilities::default()
        }
    }

    fn generate_bindings(&self, api: &ApiSurface, config: &ResolvedCrateConfig) -> anyhow::Result<Vec<GeneratedFile>> {
        let _secrets = crate::codegen::secret_errors::record_secret_bearing_types(api);
        let api = &*crate::codegen::generators::trait_bridge::optional_scalar_trait_params(api);
        // Order the IR once, before anything reads it: every emission loop below concatenates
        // api.types/enums/functions/errors into a single generated file in Vec order. ~keep
        let sorted_api = crate::backends::ir_order::with_sorted_items(api);
        let api = &sorted_api;
        api.validate_error_taxonomy()?;
        let prefix = config.ffi_prefix();
        let header_name = config.ffi_header_name();
        let lib_name = config.ffi_lib_name();

        let output_dir = config
            .output_for("ffi")
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("crates/{}-ffi/src/", config.name));

        validate_custom_modules_exist(config, &output_dir, config.custom_modules.for_language(Language::Ffi))?;

        // `cbindgen.toml` and `build.rs` belong to the FFI crate, so they are placed against
        // its root rather than against `output_dir`'s parent: a crate-root-shaped output path
        // has no `src` to strip, and stripping one anyway drops both files into the directory
        // that holds every *other* language's package. ~keep
        let crate_root = OutputLayout::from_output_dir(&output_dir).root;

        let go_output_dir = if config.targets(Language::Go) {
            config.output_paths.get("go").map(|p| p.to_string_lossy().into_owned())
        } else {
            None
        };

        let ffi_capsule_types: std::collections::HashMap<String, crate::core::config::FfiCapsuleTypeConfig> =
            config.ffi.as_ref().map(|c| c.capsule_types.clone()).unwrap_or_default();
        let cbindgen_exclude_types = cbindgen_exclude_type_names(api, config);
        crate::codegen::mut_writeback::reject::FFI.reject_dropped_writes(
            api,
            config,
            |name| {
                config
                    .ffi
                    .as_ref()
                    .is_some_and(|c| c.exclude_functions.iter().any(|f| f == name))
            },
            |name| cbindgen_exclude_types.iter().any(|excluded| excluded == name),
        )?;

        let lib_rs_content = lib_rs::gen_lib_rs(api, &prefix, config)?;
        let free_symbols: Vec<String> = api
            .functions
            .iter()
            .map(|f| crate::codegen::c_consumer::free_function_symbol(&prefix, &f.name))
            .collect();
        duplicate_exports::ensure_unique_exports(&lib_rs_content, &free_symbols)?;

        let mut files = vec![
            GeneratedFile {
                path: PathBuf::from(&output_dir).join("lib.rs"),
                content: lib_rs_content,
                generated_header: false,
            },
            GeneratedFile {
                path: crate_root.join("cbindgen.toml"),
                content: gen_cbindgen_toml(
                    &prefix,
                    api,
                    &ffi_capsule_types,
                    &cbindgen_exclude_types,
                    config.ffi_abi_version(),
                    config
                        .ffi_stable_exports()
                        .map(|_| stable_exports::internal_macro(&prefix)),
                ),
                generated_header: false,
            },
            GeneratedFile {
                path: crate_root.join("build.rs"),
                content: gen_build_rs(
                    &header_name,
                    &format!("lib{lib_name}"),
                    &crate_root.to_string_lossy(),
                    go_output_dir.as_deref(),
                    &prefix,
                    &ffi_capsule_types,
                    config.ffi_abi_version(),
                )?,
                generated_header: false,
            },
        ];

        if config.ffi_stable_exports().is_some() {
            // The service API is written by its own pass, and a hand-written custom module may
            // export a listed function: both count as existing. ~keep
            let service = service_api::generate(api, config)?;
            let custom: Vec<String> = config
                .custom_modules
                .for_language(Language::Ffi)
                .iter()
                .filter_map(|module| {
                    let directory = std::path::Path::new(&output_dir);
                    std::fs::read_to_string(directory.join(format!("{module}.rs")))
                        .or_else(|_| std::fs::read_to_string(directory.join(module).join("mod.rs")))
                        .ok()
                })
                .collect();
            stable_exports::ensure_listed_exports_exist(
                config,
                files
                    .iter()
                    .chain(&service)
                    .map(|file| file.content.as_str())
                    .chain(custom.iter().map(String::as_str)),
            )?;
            stable_exports::apply(&mut files, config);
        }

        Ok(files)
    }

    fn generate_service_api(
        &self,
        api: &ApiSurface,
        config: &ResolvedCrateConfig,
    ) -> anyhow::Result<Vec<GeneratedFile>> {
        let _secrets = crate::codegen::secret_errors::record_secret_bearing_types(api);
        // Order the IR once, before anything reads it: every emission loop below concatenates
        // api.types/enums/functions/errors into a single generated file in Vec order. ~keep
        let sorted_api = crate::backends::ir_order::with_sorted_items(api);
        let api = &sorted_api;
        let mut files = service_api::generate(api, config)?;
        stable_exports::apply(&mut files, config);
        Ok(files)
    }

    fn build_config(&self) -> Option<BuildConfig> {
        Some(BuildConfig {
            tool: "cargo",
            crate_suffix: "-ffi",
            build_dep: BuildDependency::None,
            post_build: vec![],
        })
    }

    fn trait_bridge_registration_surface(
        &self,
        api: &ApiSurface,
        config: &ResolvedCrateConfig,
    ) -> Vec<TraitBridgeRegistrationSurface> {
        crate::backends::ffi::trait_bridge::registration_surface(api, config)
    }
}

/// Validate that every `[crates.custom_modules] ffi = [...]` entry resolves to a
/// hand-written source file that already exists under the FFI crate's `src/`
/// directory.
///
/// `custom_modules.ffi` only *declares* the module (`pub mod <name>;`) in the
/// generated `lib.rs` (see `lib_rs::gen_lib_rs`) — it never generates the
/// module's contents, by design: this is the mechanism for compiling a
/// hand-authored file (e.g. an opaque-handle wrapper around a core type
/// marked `alef(skip)`) into the generated crate. A configured name with no
/// matching file compiles to `error[E0583]: file not found for module
/// <name>`, reported by rustc against the *generated* `lib.rs` with no
/// pointer back to the config key that caused it. Catching it here, before
/// that file is even written, turns it into an alef-level error that names
/// the crate, the module, and the exact paths that were checked.
fn validate_custom_modules_exist(
    config: &ResolvedCrateConfig,
    output_dir: &str,
    modules: &[String],
) -> anyhow::Result<()> {
    let src_dir = std::path::Path::new(output_dir);
    for module in modules {
        let flat = src_dir.join(format!("{module}.rs"));
        let nested = src_dir.join(module).join("mod.rs");
        if !flat.exists() && !nested.exists() {
            anyhow::bail!(
                "crate `{}`: `[crates.custom_modules] ffi` names module `{module}`, but neither `{}` nor `{}` \
                 exists. Write the module by hand — `custom_modules.ffi` only declares it.",
                config.name,
                flat.display(),
                nested.display(),
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
