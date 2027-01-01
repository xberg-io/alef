//! `NewAlefConfig` and `ResolveError` — the multi-crate config schema.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::abi_grammar;
use super::component::{ComponentConfig, ComponentDistributionConfig};
use super::extras::{Language, is_known_language};
use super::languages::FfiConfig;
use super::output::{GeneratedHeaderConfig, ScaffoldConfig, validate_output_path, validate_output_segment};
use super::package_metadata::PackageMetadataConfig;
use super::raw_crate::RawCrateConfig;
use super::resolve_helpers::{apply_scaffolded_source_dirs, merge_map, resolve_output_paths};
use super::resolved::ResolvedCrateConfig;
use super::workspace::WorkspaceConfig;

/// Error variants produced when resolving a [`NewAlefConfig`] into per-crate views.
#[derive(Debug, thiserror::Error)]
pub enum ResolveError {
    /// The config declares no `[[crates]]` entries at all, so every downstream
    /// per-crate command (build, publish, tagging, version checks) would silently
    /// process zero crates and report success.
    #[error(
        "no [[crates]] entries defined — alef.toml must declare at least one crate to generate \
         bindings for; add a [[crates]] table or remove this config"
    )]
    NoCratesConfigured,

    /// Two `[[crates]]` entries share the same `name`.
    #[error("duplicate crate name `{0}` — every [[crates]] entry must have a unique name")]
    DuplicateCrateName(String),

    /// A crate has no target languages after merging workspace and per-crate config.
    #[error(
        "crate `{0}` has no target languages — set `languages` on the crate or in `[workspace]` \
         (a crate with `[[crates.components]]` may omit them)"
    )]
    EmptyLanguages(String),

    /// Two or more crates would write to the same output path for the same language.
    #[error(
        "overlapping output path for language `{lang}`: `{path}` is claimed by crates: {crates}",
        path = path.display(),
        crates = crates.join(", ")
    )]
    OverlappingOutputPath {
        lang: String,
        path: PathBuf,
        crates: Vec<String>,
    },

    /// A crate has an invalid or incompatible configuration.
    #[error("{0}")]
    InvalidConfig(String),

    /// Registry resolution for a `from_registry = true` source crate failed.
    #[error("registry resolution failed for source crate: {0}")]
    RegistryResolution(String),
}

/// Top-level multi-crate configuration (new schema).
///
/// Deserializes from an `alef.toml` that has a `[workspace]` section and one
/// or more `[[crates]]` entries.  Call [`NewAlefConfig::resolve`] to produce
/// the per-crate [`ResolvedCrateConfig`] list that backends consume.
///
/// ```toml
/// [workspace]
/// languages = ["python", "node"]
///
/// [[crates]]
/// name = "sample_project"
/// sources = ["src/lib.rs"]
/// ```
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewAlefConfig {
    /// Workspace-level shared defaults.
    #[serde(default)]
    pub workspace: WorkspaceConfig,
    /// Default download and signature-verification settings for downloadable native
    /// components, shared by every crate unless overridden by `[crates.component_distribution]`.
    /// See [`ComponentDistributionConfig::merge`] for the per-field override rule.
    #[serde(default)]
    pub component_distribution: Option<ComponentDistributionConfig>,
    /// One entry per independently published binding package.
    pub crates: Vec<RawCrateConfig>,
    /// Opaque per-extension configuration tables. alef does not interpret these;
    /// each registered [`crate::core::extension::Extension`] reads its own
    /// `[extensions.<name>]` table via
    /// [`crate::core::extension::read_extension_config`]. Declaring the field
    /// keeps `deny_unknown_fields` typo protection while admitting extension
    /// sections inline in `alef.toml`.
    #[serde(default)]
    #[schemars(skip)]
    pub extensions: std::collections::BTreeMap<String, toml::Value>,
}

impl NewAlefConfig {
    /// Merge workspace defaults into each crate and validate the result.
    ///
    /// Returns a `Vec<ResolvedCrateConfig>` in the same order as `self.crates`.
    ///
    /// # Errors
    ///
    /// - [`ResolveError::NoCratesConfigured`] when `[[crates]]` is empty.
    /// - [`ResolveError::DuplicateCrateName`] when two crates share a name.
    /// - [`ResolveError::EmptyLanguages`] when a crate has no target languages and declares no
    ///   `[[crates.components]]` (a components-only crate may have an empty language list).
    /// - [`ResolveError::OverlappingOutputPath`] when two crates resolve to the
    ///   same output directory for the same language.
    pub fn resolve(&self) -> Result<Vec<ResolvedCrateConfig>, ResolveError> {
        let resolved = self.resolve_crates()?;
        component_validation::validate_producer_dir_overlaps(&resolved)?;
        Ok(resolved)
    }

    pub(crate) fn resolve_crates(&self) -> Result<Vec<ResolvedCrateConfig>, ResolveError> {
        if self.crates.is_empty() {
            return Err(ResolveError::NoCratesConfigured);
        }

        let mut seen: HashMap<&str, usize> = HashMap::new();
        for (idx, krate) in self.crates.iter().enumerate() {
            if seen.insert(krate.name.as_str(), idx).is_some() {
                return Err(ResolveError::DuplicateCrateName(krate.name.clone()));
            }
            validate_crate_name_path_safety(&krate.name)?;
        }

        let multi_crate = self.crates.len() > 1;
        let mut resolved: Vec<ResolvedCrateConfig> = Vec::with_capacity(self.crates.len());

        for krate in &self.crates {
            resolved.push(self.resolve_one(krate, multi_crate)?);
        }

        let mut path_owners: HashMap<String, HashMap<PathBuf, Vec<String>>> = HashMap::new();
        for cfg in &resolved {
            for (lang, path) in &cfg.output_paths {
                path_owners
                    .entry(lang.clone())
                    .or_default()
                    .entry(path.clone())
                    .or_default()
                    .push(cfg.name.clone());
            }
        }
        for (lang, path_map) in path_owners {
            for (path, crates) in path_map {
                if crates.len() > 1 {
                    return Err(ResolveError::OverlappingOutputPath { lang, path, crates });
                }
            }
        }

        validate_no_nuget_package_id_collisions(&resolved)?;

        Ok(resolved)
    }

    fn resolve_one(&self, krate: &RawCrateConfig, multi_crate: bool) -> Result<ResolvedCrateConfig, ResolveError> {
        let ws = &self.workspace;

        // A components-only crate (it declares `[[crates.components]]` and inherits no languages)
        // has no binding to generate: only the component producer crates, build, package and lock
        // steps apply, so an empty language list is valid there. ~keep
        let languages: Vec<Language> = match krate.languages.as_deref() {
            Some(langs) if !langs.is_empty() => langs.to_vec(),
            _ if !ws.languages.is_empty() => ws.languages.clone(),
            _ if !krate.components.is_empty() => Vec::new(),
            _ => return Err(ResolveError::EmptyLanguages(krate.name.clone())),
        };

        let output_paths = resolve_output_paths(krate, &ws.output_template, &languages, multi_crate)?;

        // Per-language config, merged crate-over-workspace, computed once here so the path-safety
        // checks below and the struct literal at the end of this function see the same values —
        // duplicating the `.clone().or_else(...)` merge in both places would let them drift.
        let python = krate.python.clone().or_else(|| ws.python.clone());
        let node = krate.node.clone().or_else(|| ws.node.clone());
        let ruby = krate.ruby.clone().or_else(|| ws.ruby.clone());
        let php = krate.php.clone().or_else(|| ws.php.clone());
        let elixir = krate.elixir.clone().or_else(|| ws.elixir.clone());
        let wasm = krate.wasm.clone().or_else(|| ws.wasm.clone());
        let jni = krate.jni.clone().or_else(|| ws.jni.clone());
        let java = krate.java.clone().or_else(|| ws.java.clone());
        let kotlin = krate.kotlin.clone().or_else(|| ws.kotlin.clone());
        let kotlin_android = krate.kotlin_android.clone().or_else(|| ws.kotlin_android.clone());
        let csharp = krate.csharp.clone().or_else(|| ws.csharp.clone());
        let dart = krate.dart.clone().or_else(|| ws.dart.clone());
        let swift = krate.swift.clone().or_else(|| ws.swift.clone());
        let gleam = krate.gleam.clone().or_else(|| ws.gleam.clone());
        let zig = krate.zig.clone().or_else(|| ws.zig.clone());
        let r = krate.r.clone().or_else(|| ws.r.clone());

        validate_language_specific_path_fields(
            &krate.name,
            PathSafetyFields {
                jni_crate_dir: jni.as_ref().and_then(|c| c.crate_dir.as_deref()),
                node_crate_dir: node.as_ref().and_then(|c| c.crate_dir.as_deref()),
                wasm_crate_dir: wasm.as_ref().and_then(|c| c.crate_dir.as_deref()),
                dart_lib_name: dart.as_ref().and_then(|c| c.lib_name.as_deref()),
                java_package: java.as_ref().and_then(|c| c.package.as_deref()),
                kotlin_package: kotlin.as_ref().and_then(|c| c.package.as_deref()),
                kotlin_android_package: kotlin_android.as_ref().and_then(|c| c.package.as_deref()),
                csharp_namespace: csharp.as_ref().and_then(|c| c.namespace.as_deref()),
                python_module_name: python.as_ref().and_then(|c| c.module_name.as_deref()),
                elixir_app_name: elixir.as_ref().and_then(|c| c.app_name.as_deref()),
                gleam_app_name: gleam.as_ref().and_then(|c| c.app_name.as_deref()),
                swift_module_name: swift.as_ref().and_then(|c| c.module_name.as_deref()),
                zig_module_name: zig.as_ref().and_then(|c| c.module_name.as_deref()),
                ruby_gem_name: ruby.as_ref().and_then(|c| c.gem_name.as_deref()),
                php_extension_name: php.as_ref().and_then(|c| c.extension_name.as_deref()),
                r_package_name: r.as_ref().and_then(|c| c.package_name.as_deref()),
                python_scaffold_output: python.as_ref().and_then(|c| c.scaffold_output.as_deref()),
                node_scaffold_output: node.as_ref().and_then(|c| c.scaffold_output.as_deref()),
                ruby_scaffold_output: ruby.as_ref().and_then(|c| c.scaffold_output.as_deref()),
                php_scaffold_output: php.as_ref().and_then(|c| c.scaffold_output.as_deref()),
                elixir_scaffold_output: elixir.as_ref().and_then(|c| c.scaffold_output.as_deref()),
            },
        )?;

        let test = merge_map(&ws.test, &krate.test);
        let generate_overrides = merge_map(&ws.generate_overrides, &krate.generate_overrides);

        if languages.contains(&Language::Jni) && !languages.contains(&Language::KotlinAndroid) {
            return Err(ResolveError::InvalidConfig(format!(
                "crate `{}`: language `jni` requires `kotlin_android` to also be enabled in languages",
                krate.name
            )));
        }

        for adapter in &krate.adapters {
            for lang in &adapter.skip_languages {
                if !is_known_language(lang.as_str()) {
                    return Err(ResolveError::InvalidConfig(format!(
                        "crate `{}`: adapter `{}` has unknown language `{}` in skip_languages; \
                         valid names are: {}",
                        krate.name,
                        adapter.name,
                        lang,
                        Language::all_names_joined()
                    )));
                }
            }
        }

        for service in &krate.services {
            for lang in &service.skip_languages {
                if !is_known_language(lang.as_str()) {
                    return Err(ResolveError::InvalidConfig(format!(
                        "crate `{}`: service `{}` has unknown language `{}` in skip_languages; \
                         valid names are: {}",
                        krate.name,
                        service.owner_type,
                        lang,
                        Language::all_names_joined()
                    )));
                }
            }
            for registration in &service.registrations {
                for variant in &registration.variants {
                    for lang in variant.languages.keys() {
                        if !is_known_language(lang.as_str()) {
                            return Err(ResolveError::InvalidConfig(format!(
                                "crate `{}`: service `{}` registration `{}` variant `{}` has \
                                 unknown language `{}` in languages; valid names are: python, \
                                 node, ruby, php, elixir, wasm, ffi, go, java, csharp, r, rust, \
                                 kotlin, kotlin_android, swift, dart, gleam, zig, c, jni",
                                krate.name, service.owner_type, registration.method, variant.name, lang
                            )));
                        }
                    }
                }
            }
        }

        for trait_bridge in &krate.trait_bridges {
            for lang in &trait_bridge.exclude_languages {
                // `is_known_language` alone rejected `pyo3`/`napi`/`magnus`/`rustler`/
                // `extendr`, the backend spellings every backend's own `TARGET_SPELLINGS` and
                // `bridge_targets_language`'s doc both promise are honoured -- so the only
                // way to exclude a backend by its own name was a config that would not
                // resolve. The two now answer the same question (alef #476). The valid-name
                // list is derived, not retyped, so it cannot drift from the enum again. ~keep
                if !super::trait_bridge::is_known_bridge_language(lang.as_str()) {
                    return Err(ResolveError::InvalidConfig(format!(
                        "crate `{}`: trait bridge `{}` has unknown language `{}` in \
                         exclude_languages; valid language names are: {}; backend spellings \
                         are: {}",
                        krate.name,
                        trait_bridge.trait_name,
                        lang,
                        Language::all_names_joined(),
                        super::trait_bridge::BRIDGE_BACKEND_SPELLINGS.join(", "),
                    )));
                }
            }
        }

        let contract_names: std::collections::HashSet<&str> = krate
            .handler_contracts
            .iter()
            .map(|hc| hc.trait_name.as_str())
            .collect();
        for service in &krate.services {
            for reg in &service.registrations {
                if !contract_names.contains(reg.callback_contract.as_str()) {
                    return Err(ResolveError::InvalidConfig(format!(
                        "crate `{}`: service `{}` registration `{}` references \
                         callback_contract `{}` which is not declared in [[crates.handler_contracts]]",
                        krate.name, service.owner_type, reg.method, reg.callback_contract
                    )));
                }
            }
            for ep in &service.entrypoints {
                if ep.kind != "run" && ep.kind != "finalize" {
                    return Err(ResolveError::InvalidConfig(format!(
                        "crate `{}`: service `{}` entrypoint `{}` has unknown kind `{}`; \
                         valid values are: `run`, `finalize`",
                        krate.name, service.owner_type, ep.method, ep.kind
                    )));
                }
            }
        }

        let crate_attributes = krate
            .crate_attributes
            .iter()
            .map(|raw| validate_crate_attribute(&krate.name, raw))
            .collect::<Result<Vec<String>, ResolveError>>()?;

        let component_distribution = ComponentDistributionConfig::merge(
            self.component_distribution.as_ref(),
            krate.component_distribution.as_ref(),
        );
        component_validation::validate_components(krate, component_distribution.as_ref())?;
        component_validation::validate_component_host(krate)?;

        // Deliberately NOT resolved here: rebasing a `from_registry = true` entry shells out to
        // `cargo metadata`, and `resolve()` runs for every subcommand, including ones (e.g.
        // `alef publish package`, a pure archive-the-artifact operation) that never read
        // `source_crates` at all. Resolution is deferred to
        // `ResolvedCrateConfig::resolved_source_crates`'s first call, from a codegen/hash path
        // that actually needs it. ~keep
        let source_crates = krate.source_crates.clone();

        // Per-target toggles: workspace defaults, overridden per key by the crate. ~keep
        let mut targets = ws.targets.clone();
        targets.extend(krate.targets.iter().map(|(k, v)| (k.clone(), *v)));
        super::intel_macos::take_target_toggle(&krate.name, &mut targets)?;
        for key in targets.keys() {
            if !crate::publish::platform::CANONICAL_TARGET_KEYS.contains(&key.as_str()) {
                return Err(ResolveError::InvalidConfig(format!(
                    "crate `{}`: unknown target key `{}` in `[targets]`; valid keys are: {}",
                    krate.name,
                    key,
                    crate::publish::platform::CANONICAL_TARGET_KEYS.join(", ")
                )));
            }
        }

        if let Some(rids) = csharp.as_ref().and_then(|c| c.runtime_identifiers.as_ref()) {
            let known = crate::scaffold::PUBLISHED_RUNTIME_IDENTIFIERS;
            if let Some(rid) = rids
                .iter()
                .find(|rid| known.iter().all(|(candidate, _)| candidate != *rid))
            {
                return Err(ResolveError::InvalidConfig(format!(
                    "crate `{}`: unknown `[crates.csharp] runtime_identifiers` entry `{rid}`; valid entries are: {}",
                    krate.name,
                    known.iter().map(|(rid, _)| *rid).collect::<Vec<_>>().join(", ")
                )));
            }
            let ships_any = known.iter().any(|(rid, triple)| {
                rids.iter().any(|entry| entry == rid)
                    && crate::publish::platform::target_triple_enabled(&targets, triple)
            });
            if !ships_any {
                return Err(ResolveError::InvalidConfig(format!(
                    "crate `{}`: `[crates.csharp] runtime_identifiers` leaves no runtime identifier to ship; \
                     list at least one that `[targets]` enables",
                    krate.name
                )));
            }
        }

        let effective_ffi = krate.ffi.clone().or_else(|| ws.ffi.clone());
        if let Some(ffi) = effective_ffi.as_ref() {
            validate_ffi_config(&krate.name, ffi)?;
        }

        let mut resolved = ResolvedCrateConfig {
            name: krate.name.clone(),
            sources: krate.sources.clone(),
            source_crates,
            resolved_source_crates: std::sync::OnceLock::new(),
            wasm32_unavailable: Default::default(),
            version_from: krate.version_from.clone().unwrap_or_else(|| "Cargo.toml".to_string()),
            core_import: krate.core_import.clone(),
            workspace_root: krate.workspace_root.clone(),
            skip_core_import: krate.skip_core_import,
            error_type: krate.error_type.clone(),
            error_constructor: krate.error_constructor.clone(),
            features: krate.features.clone(),
            wrapper_default_features: krate.wrapper_default_features.clone(),
            component_contracts: krate.component_contracts.clone(),
            components: krate.components.clone(),
            component_distribution,
            component_host: krate.component_host.clone(),
            path_mappings: krate.path_mappings.clone(),
            extra_dependencies: krate.extra_dependencies.clone(),
            auto_path_mappings: krate.auto_path_mappings.unwrap_or(true),
            languages,
            targets,
            python,
            node,
            ruby,
            php,
            elixir,
            wasm,
            ffi: effective_ffi,
            go: krate.go.clone().or_else(|| ws.go.clone()),
            java,
            dart,
            kotlin,
            kotlin_android,
            jni,
            swift,
            gleam,
            csharp,
            r,
            zig,
            exclude: krate.exclude.clone(),
            include: krate.include.clone(),
            output_paths,
            explicit_output: krate.output.clone(),
            test,
            #[cfg(test)]
            build_commands: HashMap::new(),
            generate: krate.generate.clone().unwrap_or_else(|| ws.generate.clone()),
            generate_overrides,
            dto: krate.dto.clone().unwrap_or_else(|| ws.dto.clone()),
            tools: ws.tools.clone(),
            opaque_types: ws.opaque_types.clone(),
            client_constructors: ws.client_constructors.clone(),
            sync: ws.sync.clone(),
            citation: ws.citation.clone(),
            publish: krate.publish.clone(),
            e2e: krate.e2e.clone(),
            adapters: krate.adapters.clone(),
            trait_bridges: krate.trait_bridges.clone(),
            services: krate.services.clone(),
            handler_contracts: krate.handler_contracts.clone(),
            core_cancellation: krate.core_cancellation.clone(),
            scaffold: merge_scaffold(
                ws.scaffold.as_ref(),
                krate.scaffold.as_ref(),
                ws.generated_header.as_ref(),
            ),
            package_metadata: PackageMetadataConfig::merge(
                ws.package_metadata.as_ref(),
                krate.package_metadata.as_ref(),
            ),
            readme: krate.readme.clone(),
            docs: super::output::DocsConfig::merge(ws.docs.as_ref(), krate.docs.as_ref()),
            custom_files: krate.custom_files.clone(),
            custom_modules: krate.custom_modules.clone(),
            custom_registrations: krate.custom_registrations.clone(),
            suppress_validation_codes: krate.suppress_validation_codes.clone(),
            untagged_union_text_types: krate.untagged_union_text_types.clone(),
            poly: ws.poly.clone(),
            extra_clippy_allows: ws.extra_clippy_allows.clone(),
            crate_attributes,
            cargo_lints: krate.cargo_lints.clone(),
            verify: krate.verify.clone(),
        };
        apply_scaffolded_source_dirs(&mut resolved, &ws.output_template, multi_crate);
        validate_all_effective_ffi_configs(&resolved)?;
        validate_package_coordinates(&resolved)?;
        super::intel_macos::enforce(&resolved)?;
        Ok(resolved)
    }
}

/// Validate every user-supplied C-ABI override under `[crates.ffi]`.
///
/// This only validates fields the consumer actually set (`Option::Some`/non-empty
/// `Vec`/non-empty `HashMap` entries) — never the derived defaults (`{prefix}.h`,
/// `{prefix}_ffi`, the crate-name-derived prefix itself), which are guaranteed
/// safe by construction and out of scope here. See `core::config::abi_grammar`
/// for the grammar each check enforces and where that grammar comes from.
fn validate_ffi_config(crate_name: &str, ffi: &FfiConfig) -> Result<(), ResolveError> {
    let invalid = |field: &str, value: &str, error: String| {
        ResolveError::InvalidConfig(format!(
            "crate `{crate_name}`: `[ffi] {field}` value `{value}` is invalid: {error}"
        ))
    };

    if let Some(header_name) = ffi.header_name.as_ref() {
        abi_grammar::validate_c_header_filename(header_name).map_err(|e| invalid("header_name", header_name, e))?;
    }
    if let Some(lib_name) = ffi.lib_name.as_ref() {
        abi_grammar::validate_native_artifact_basename(lib_name).map_err(|e| invalid("lib_name", lib_name, e))?;
    }
    if let Some(prefix) = ffi.prefix.as_ref() {
        abi_grammar::validate_ascii_abi_prefix(prefix).map_err(|e| invalid("prefix", prefix, e))?;
    }
    for feature in ffi
        .features
        .iter()
        .flatten()
        .chain(&ffi.extra_features)
        .chain(&ffi.excluded_default_features)
    {
        abi_grammar::validate_cargo_feature_name(feature).map_err(|e| invalid("features", feature, e))?;
    }

    let mut seen_c_return_types: HashMap<&str, &str> = HashMap::new();
    for (rust_type_name, capsule) in &ffi.capsule_types {
        abi_grammar::validate_rust_pointee_type_path(&capsule.into_raw_type)
            .map_err(|e| invalid("capsule_types.into_raw_type", &capsule.into_raw_type, e))?;
        abi_grammar::validate_ascii_abi_identifier(&capsule.c_return_type)
            .map_err(|e| invalid("capsule_types.c_return_type", &capsule.c_return_type, e))?;
        if let Some(package) = capsule.package.as_ref() {
            abi_grammar::validate_cargo_package_name(package)
                .map_err(|e| invalid("capsule_types.package", package, e))?;
        }
        if let Some(version) = capsule.package_version.as_ref() {
            abi_grammar::validate_cargo_version_req(version)
                .map_err(|e| invalid("capsule_types.package_version", version, e))?;
        }
        if let Some(other_type) = seen_c_return_types.insert(capsule.c_return_type.as_str(), rust_type_name.as_str()) {
            return Err(ResolveError::InvalidConfig(format!(
                "crate `{crate_name}`: capsule types `{other_type}` and `{rust_type_name}` both declare \
                 `c_return_type = \"{}\"` — cbindgen would forward-declare one typedef for two different \
                 pointee types; give each capsule type a distinct `c_return_type`",
                capsule.c_return_type
            )));
        }
    }

    for override_ in &ffi.target_dep_overrides {
        abi_grammar::validate_cfg_expression(&override_.cfg)
            .map_err(|e| invalid("target_dep_overrides.cfg", &override_.cfg, e))?;
        for feature in &override_.features {
            abi_grammar::validate_cargo_feature_name(feature)
                .map_err(|e| invalid("target_dep_overrides.features", feature, e))?;
        }
    }

    Ok(())
}

fn validate_effective_ffi_config(config: &ResolvedCrateConfig) -> Result<(), ResolveError> {
    let c_e2e_enabled = config.c_e2e_enabled();
    let uses_c_abi = config.ffi.is_some()
        || c_e2e_enabled
        || config.languages.iter().any(|language| {
            matches!(
                language,
                Language::Ffi
                    | Language::C
                    | Language::Go
                    | Language::Java
                    | Language::Csharp
                    | Language::Dart
                    | Language::Kotlin
                    | Language::Swift
                    | Language::Zig
                    | Language::KotlinAndroid
                    | Language::Jni
            )
        });
    if !uses_c_abi {
        return Ok(());
    }

    let invalid = |field: &str, value: &str, error: String| {
        ResolveError::InvalidConfig(format!(
            "crate `{}`: effective C-ABI {field} value `{value}` is invalid: {error}",
            config.name
        ))
    };
    let prefix = config.ffi_prefix();
    abi_grammar::validate_ascii_abi_prefix(&prefix).map_err(|error| invalid("prefix", &prefix, error))?;
    let header = config.ffi_header_name();
    abi_grammar::validate_c_header_filename(&header).map_err(|error| invalid("header_name", &header, error))?;
    let lib = config.ffi_lib_name();
    abi_grammar::validate_native_artifact_basename(&lib).map_err(|error| invalid("lib_name", &lib, error))?;

    if c_e2e_enabled {
        validate_effective_c_e2e_config(config, &invalid)?;
    }
    Ok(())
}

fn validate_all_effective_ffi_configs(config: &ResolvedCrateConfig) -> Result<(), ResolveError> {
    validate_effective_ffi_config(config)?;
    if config.e2e.is_none() {
        return Ok(());
    }
    let mut registry_config = config.clone();
    if let Some(e2e) = registry_config.e2e.as_mut() {
        e2e.dep_mode = super::e2e::DependencyMode::Registry;
    }
    validate_effective_ffi_config(&registry_config)
}

fn validate_effective_c_e2e_config(
    config: &ResolvedCrateConfig,
    invalid: &impl Fn(&str, &str, String) -> ResolveError,
) -> Result<(), ResolveError> {
    let Some(e2e) = config.e2e.as_ref() else {
        return Ok(());
    };
    let package = e2e.resolve_package("c");
    validate_c_call_override("e2e.call", &e2e.call, invalid)?;
    let mut named_calls: Vec<_> = e2e.calls.iter().collect();
    named_calls.sort_unstable_by_key(|(name, _)| *name);
    for (name, call) in named_calls {
        validate_c_call_override(&format!("e2e.calls.{name}"), call, invalid)?;
    }
    let registry_mode = e2e.dep_mode == super::e2e::DependencyMode::Registry;
    let package_field = if registry_mode {
        "e2e.registry.packages.c"
    } else {
        "e2e.packages.c"
    };
    if let Some(name) = package.as_ref().and_then(|package| package.name.as_deref()) {
        abi_grammar::validate_native_artifact_basename(name)
            .map_err(|error| invalid(&format!("{package_field}.name"), name, error))?;
    }
    let output = e2e.effective_output();
    let output_field = if registry_mode {
        "e2e.registry.output"
    } else {
        "e2e.output"
    };
    abi_grammar::validate_c_output_base(output).map_err(|error| invalid(output_field, output, error))?;
    let explicit_path = package
        .as_ref()
        .and_then(|package| package.path.as_deref())
        .map(str::to_string);
    let path = match explicit_path {
        Some(path) => path,
        None => config
            .ffi_crate_path_from(&format!("{output}/c"))
            .map_err(|error| invalid(&format!("{package_field}.path"), output, error))?,
    };
    abi_grammar::validate_c_make_path(&path, output)
        .map_err(|error| invalid(&format!("{package_field}.path"), &path, error))
}

fn validate_c_call_override(
    field: &str,
    call: &super::e2e::CallConfig,
    invalid: &impl Fn(&str, &str, String) -> ResolveError,
) -> Result<(), ResolveError> {
    let Some(overrides) = call.overrides.get("c") else {
        return Ok(());
    };
    if let Some(prefix) = overrides.prefix.as_deref() {
        abi_grammar::validate_ascii_abi_prefix(prefix)
            .map_err(|error| invalid(&format!("{field}.overrides.c.prefix"), prefix, error))?;
    }
    if let Some(header) = overrides.header.as_deref() {
        abi_grammar::validate_c_header_filename(header)
            .map_err(|error| invalid(&format!("{field}.overrides.c.header"), header, error))?;
    }
    Ok(())
}

/// Resolve a list of `SourceCrate` entries, rebasing sources for any entry with
/// `from_registry = true` against the cargo registry path of that crate.
///
/// Entries with `from_registry = false` are returned unchanged.
///
/// Called lazily from [`crate::core::config::resolved::ResolvedCrateConfig::resolved_source_crates`]
/// rather than eagerly during [`NewAlefConfig::resolve`] -- see that method's doc comment for
/// why. `pub(crate)` (not private) purely so that lazy caller can reach it; this function itself
/// is unaware of the caching. ~keep
pub(crate) fn resolve_source_crates(
    source_crates: &[super::SourceCrate],
    workspace_root: Option<&Path>,
) -> Result<Vec<super::SourceCrate>, ResolveError> {
    source_crates
        .iter()
        .map(|sc| {
            if !sc.from_registry {
                return Ok(sc.clone());
            }

            let root = workspace_root
                .map(|p| p.to_path_buf())
                .or_else(|| std::env::current_dir().ok())
                .ok_or_else(|| {
                    ResolveError::RegistryResolution(format!(
                        "source_crate `{}` has `from_registry = true` but `workspace_root` is not \
                         set and `std::env::current_dir()` failed",
                        sc.name
                    ))
                })?;

            let crate_dir =
                super::registry::resolve_crate_source_dir(&root, &sc.name).map_err(ResolveError::RegistryResolution)?;

            let rebased_sources = sc.sources.iter().map(|rel| crate_dir.join(rel)).collect();

            Ok(super::SourceCrate {
                name: sc.name.clone(),
                sources: rebased_sources,
                roots: sc.roots.clone(),
                from_registry: sc.from_registry,
            })
        })
        .collect()
}

fn merge_scaffold(
    workspace: Option<&ScaffoldConfig>,
    krate: Option<&ScaffoldConfig>,
    workspace_header: Option<&GeneratedHeaderConfig>,
) -> Option<ScaffoldConfig> {
    if workspace.is_none() && krate.is_none() && workspace_header.is_none() {
        return None;
    }

    let generated_header = merge_generated_header(
        workspace.and_then(|s| s.generated_header.as_ref()).or(workspace_header),
        krate.and_then(|s| s.generated_header.as_ref()),
    );

    Some(ScaffoldConfig {
        description: krate
            .and_then(|s| s.description.clone())
            .or_else(|| workspace.and_then(|s| s.description.clone())),
        license: krate
            .and_then(|s| s.license.clone())
            .or_else(|| workspace.and_then(|s| s.license.clone())),
        repository: krate
            .and_then(|s| s.repository.clone())
            .or_else(|| workspace.and_then(|s| s.repository.clone())),
        homepage: krate
            .and_then(|s| s.homepage.clone())
            .or_else(|| workspace.and_then(|s| s.homepage.clone())),
        authors: krate
            .filter(|s| !s.authors.is_empty())
            .map(|s| s.authors.clone())
            .or_else(|| workspace.map(|s| s.authors.clone()))
            .unwrap_or_default(),
        keywords: krate
            .filter(|s| !s.keywords.is_empty())
            .map(|s| s.keywords.clone())
            .or_else(|| workspace.map(|s| s.keywords.clone()))
            .unwrap_or_default(),
        generated_header,
        cargo: krate
            .and_then(|s| s.cargo.clone())
            .or_else(|| workspace.and_then(|s| s.cargo.clone())),
        publish: krate
            .and_then(|s| s.publish)
            .or_else(|| workspace.and_then(|s| s.publish)),
    })
}

fn merge_generated_header(
    workspace: Option<&GeneratedHeaderConfig>,
    krate: Option<&GeneratedHeaderConfig>,
) -> Option<GeneratedHeaderConfig> {
    if workspace.is_none() && krate.is_none() {
        return None;
    }
    Some(GeneratedHeaderConfig {
        issues_url: krate
            .and_then(|h| h.issues_url.clone())
            .or_else(|| workspace.and_then(|h| h.issues_url.clone())),
        regenerate_command: krate
            .and_then(|h| h.regenerate_command.clone())
            .or_else(|| workspace.and_then(|h| h.regenerate_command.clone())),
        verify_command: krate
            .and_then(|h| h.verify_command.clone())
            .or_else(|| workspace.and_then(|h| h.verify_command.clone())),
    })
}

#[cfg(test)]
mod c_abi_tests;
#[cfg(test)]
mod component_executable_tests;
#[cfg(test)]
mod component_tests;
mod component_validation;
mod coordinates;
#[cfg(test)]
mod csharp_runtime_identifier_tests;
mod path_safety;
pub(crate) use component_validation::validate_physical_producer_paths;
use coordinates::{validate_no_nuget_package_id_collisions, validate_package_coordinates};
use path_safety::*;
#[cfg(test)]
mod path_safety_review_tests;
#[cfg(test)]
mod path_safety_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod validation_tests;
