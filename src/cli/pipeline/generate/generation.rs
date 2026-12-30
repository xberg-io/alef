mod service;

use super::validation::validate_generation_api;
use crate::cli::{cache, registry};
use crate::codegen::generators::trait_bridge;
use crate::core::backend::GeneratedFile;
use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::ir::ApiSurface;
use crate::core::validation::ValidatedApiSurface;
use crate::extensions::python_host_aliases as aliases;
use anyhow::Context as _;
use rayon::prelude::*;
use std::path::Path;
use tracing::info;

/// Project the source IR to the surface binding backends may emit.
///
/// The extracted surface deliberately retains items marked binding_excluded because Rust
/// documentation describes the source crate directly. Binding backends must receive a view
/// without those items, preserving the output boundary at this explicit projection. ~keep
fn project_binding_api(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    languages: &[Language],
) -> anyhow::Result<ApiSurface> {
    let projected = crate::codegen::foreign_cfg_variants::project_docs_without_unreachable_foreign_variants(
        api, config, languages,
    )?;
    let mut projected = projected;
    exclude_component_contract_types(&mut projected, config);
    Ok(crate::codegen::binding_projection::project_owned(projected))
}

fn host_language_surface<'a>(
    api: ValidatedApiSurface<'a>,
    non_python_api: &'a Option<ApiSurface>,
    language: Language,
) -> ValidatedApiSurface<'a> {
    if language == Language::Python {
        api
    } else {
        trait_bridge::validated_language_surface(non_python_api, api)
    }
}

/// Mark every downloadable component's implementation type and contract error type
/// `binding_excluded`, so the binding projection drops them before any backend sees them.
///
/// The implementation type is compiled into the downloaded producer cdylib and the contract's
/// error type is only a wire shape; neither is a host-binding type. Left visible, napi emits a
/// class + service bridge for the implementation's methods (`JsOpenApiCompiler`,
/// `compile_c_callback`) and a binding that overrides the core crate remaps the contract error
/// type into that crate where it does not exist. The contract
/// *trait* itself stays: `resolve_components`/`generate_component_proxies` need it to build the
/// host proxy, and `project_owned` would otherwise remove it. ~keep
fn exclude_component_contract_types(api: &mut ApiSurface, config: &ResolvedCrateConfig) {
    let mut error_type_names: Vec<String> = Vec::new();
    for contract in &config.component_contracts {
        let short = contract
            .trait_path
            .rsplit("::")
            .next()
            .unwrap_or(contract.trait_path.as_str());
        if let Some(trait_def) = api
            .types
            .iter()
            .find(|typ| typ.is_trait && (typ.rust_path == contract.trait_path || typ.name == short))
        {
            for method in &trait_def.methods {
                if let Some(error) = &method.error_type {
                    error_type_names.push(error.clone());
                }
            }
        }
    }

    let implementations: Vec<String> = config
        .components
        .iter()
        .flat_map(|component| component.provides.iter())
        .map(|provided| provided.implementation.clone())
        .collect();

    for typ in &mut api.types {
        let short = typ.rust_path.rsplit("::").next().unwrap_or(typ.rust_path.as_str());
        if implementations
            .iter()
            .any(|path| *path == typ.rust_path || *path == short || path.rsplit("::").next() == Some(short))
            || error_type_names.contains(&typ.name)
        {
            typ.binding_excluded = true;
        }
    }
    for enum_def in &mut api.enums {
        if error_type_names.contains(&enum_def.name) {
            enum_def.binding_excluded = true;
        }
    }
    for error in &mut api.errors {
        if error_type_names.contains(&error.name) {
            error.binding_excluded = true;
        }
    }
}

/// `write_cache` controls whether a freshly generated language's output paths are
/// recorded to `.alef/<crate>/hashes/<lang>.{hash,manifest}`. Read-only callers that
/// regenerate in memory only to inspect the result — `alef verify`'s missing-file
/// check is the motivating case — must pass `false`: a command named `verify`
/// writing cache state as a side effect is surprising, and measurement showed the
/// cache buys nothing on this path (cold and warm regeneration both land around
/// 3.4s). Callers that actually write the generated files to disk (`alef generate`,
/// `alef all`, `alef init`) must pass `true` so the cache stays authoritative for
/// subsequent runs. ~keep
pub fn generate(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    languages: &[Language],
    clean: bool,
    config_path: &Path,
    write_cache: bool,
) -> anyhow::Result<Vec<(Language, Vec<GeneratedFile>)>> {
    let host_aliases = aliases::read_for_crate(config_path, &config.name)?;
    // Report against the extracted source surface, then project the documentation used by every
    // backend so it cannot advertise a foreign cfg-only variant that none of them emit. ~keep
    crate::codegen::foreign_cfg_variants::warn_foreign_cfg_gated_variants(api, config, languages);
    let projected_api = project_binding_api(api, config, languages)?;
    let api = &projected_api;
    let non_python_api = host_aliases
        .as_ref()
        .map(|aliases| aliases.non_python_surface(api, config))
        .transpose()?
        .flatten();
    let validated_api = validate_generation_api(api, config, languages)?;

    // Every host-language backend derives its error dispatch from the same explicit
    // `#[alef(error_code = N)]` taxonomy (see `ApiSurface::validate_error_taxonomy`), not just
    // FFI's. Checking it once here — instead of only inside `FfiBackend::generate_bindings` —
    // means a duplicate or reserved-domain (0-4) error code is a generation-time failure even
    // for a `languages` list that omits `"ffi"`. ~keep
    api.validate_error_taxonomy()?;

    for lang in languages_missing_ffi(&config.languages, languages) {
        tracing::warn!("Language {:?} requires FFI in the languages list", lang);
    }

    let ir_json = serde_json::to_string(api)?;
    // Route through `canonical_toml_string`, not a plain `toml::to_string`: `ResolvedCrateConfig`
    // carries several `HashMap` fields, and serde serializes a `HashMap` in that map's own
    // randomly-seeded-per-process order, so an unsorted serialization makes this cache key
    // differ on every run even when nothing changed -- silently defeating the cache. ~keep
    let config_value =
        toml::Value::try_from(config).with_context(|| "failed to serialize resolved crate config for cache key")?;
    let mut config_toml = crate::core::hash::canonical_toml_string(config_value)
        .with_context(|| "failed to serialize resolved crate config for cache key")?;
    let alef_toml_bytes = cache::read_alef_toml_bytes(config_path);
    config_toml.push_str("\n# raw alef.toml\n");
    config_toml.push_str(&String::from_utf8_lossy(&alef_toml_bytes));

    let to_generate: Vec<_> = languages
        .par_iter()
        .filter_map(|&lang| {
            let lang_str = lang.to_string();

            // `try_get_backend`, not `get_backend`: the latter panics for docs-only/
            // consumer-only targets (Rust, C). A language like C configured in
            // `[workspace] languages` (e.g. as an e2e consumer target) must be skipped
            // gracefully here rather than crashing generation — mirrors the same guard
            // in the build pipeline (`build.rs`). ~keep
            if registry::try_get_backend(lang).is_none() {
                info!("No binding backend for {lang_str}, skipping");
                return None;
            }

            let lang_hash = if lang == Language::Wasm {
                let input = cache::with_wasm32_names(&config_toml, config);
                cache::compute_lang_hash(&ir_json, &lang_str, &input)
            } else {
                cache::compute_lang_hash(&ir_json, &lang_str, &config_toml)
            };

            if !clean && cache::is_lang_cached(&config.name, &lang_str, &lang_hash) {
                // `info`, not `debug`: a skipped language contributes nothing to the run's
                // "Generated N files" line, so at the default verbosity a fully cached run was
                // reported as an empty one. The count and the skip are the same fact seen from
                // two sides and both have to be visible, or "0 files" reads as "nothing needed
                // changing" when it means "nothing was looked at". ~keep
                info!("  {lang_str}: unchanged since the last run by this alef build, skipping");
                return None;
            }

            Some((lang, lang_str, lang_hash))
        })
        .collect();

    let results: Vec<(Language, Vec<GeneratedFile>)> = to_generate
        .par_iter()
        .map(|(lang, lang_str, lang_hash)| {
            // Guarded above: every entry in `to_generate` already passed `try_get_backend`.
            let backend = registry::get_backend(*lang);
            info!("  {}: generating...", lang_str);
            let validated_api = host_language_surface(validated_api, &non_python_api, *lang);
            // Shadowed so every emitter reached from this closure reads the same per-language
            // surface, with an excluded bridge's carrier field pruned (alef #480). ~keep
            let pruned = config.trait_bridge_language_surface(validated_api.api(), *lang);
            let validated_api = trait_bridge::validated_language_surface(&pruned, validated_api);
            let mut files = aliases::generate_bindings(&*backend, validated_api, config, host_aliases.as_ref())
                .with_context(|| format!("failed to generate bindings for {lang_str}"))?;

            crate::with_extensions(|exts| {
                let env = crate::core::template_env::TemplateEnv::new();
                for ext in exts {
                    let raw = crate::core::extension::read_extension_config(config_path, ext.name())
                        .with_context(|| format!("extension `{}`: failed to read config from alef.toml", ext.name()))?;
                    let cfg = ext
                        .parse_config(raw.as_ref())
                        .with_context(|| format!("extension `{}`: failed to parse config", ext.name()))?;
                    let extra = ext
                        .emit_for_language(validated_api.api(), &cfg, *lang, &env)
                        .with_context(|| format!("extension `{}`: emit_for_language({lang_str}) failed", ext.name()))?;
                    files.extend(extra);
                    ext.transform_emitted_files(validated_api.api(), &cfg, *lang, &mut files, &env)
                        .with_context(|| {
                            format!("extension `{}`: transform_emitted_files({lang_str}) failed", ext.name())
                        })?;
                }
                Ok::<(), anyhow::Error>(())
            })?;

            if write_cache {
                let base_dir = std::env::current_dir().unwrap_or_default();
                let output_paths: Vec<std::path::PathBuf> = files.iter().map(|f| base_dir.join(&f.path)).collect();
                cache::write_lang_hash(&config.name, lang_str, lang_hash, &output_paths)
                    .with_context(|| format!("failed to write language hash for {lang_str}"))?;

                // Read-only callers (`write_cache = false`, e.g. `alef verify`'s in-memory
                // regeneration) must not gain this as a side effect either, for the same
                // reason `write_lang_hash` above is gated: a command not meant to touch the
                // cache still must not touch it just because it happens to also regenerate.
                // ~keep
                let current_signatures = backend.public_function_signatures(validated_api.api(), config);
                crate::cli::breaking_changes::check_signature_breakage(
                    *lang,
                    &config.name,
                    &base_dir,
                    &current_signatures,
                );
            }
            Ok((*lang, files))
        })
        .collect::<anyhow::Result<_>>()?;

    Ok(results)
}

/// Generate type stubs for given languages.
pub fn generate_stubs(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    languages: &[Language],
) -> anyhow::Result<Vec<(Language, Vec<GeneratedFile>)>> {
    generate_stubs_impl(api, config, languages, None)
}

pub(crate) fn generate_stubs_for_manifest(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    languages: &[Language],
    config_path: &Path,
) -> anyhow::Result<Vec<(Language, Vec<GeneratedFile>)>> {
    generate_stubs_impl(api, config, languages, Some(config_path))
}

fn generate_stubs_impl(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    languages: &[Language],
    config_path: Option<&Path>,
) -> anyhow::Result<Vec<(Language, Vec<GeneratedFile>)>> {
    let projected_api = project_binding_api(api, config, languages)?;
    let validated_api = validate_generation_api(&projected_api, config, languages)?;
    let public_api = manifest_surface(&projected_api, config, config_path)?;
    let validated_api = trait_bridge::validated_language_surface(&public_api, validated_api);

    let results: Vec<(Language, Vec<GeneratedFile>)> = languages
        .par_iter()
        .map(|&lang| {
            let Some(backend) = registry::try_get_backend(lang) else {
                return Ok((lang, Vec::new()));
            };
            // Shadowed so every emitter reached from this closure reads the same per-language
            // surface, with an excluded bridge's carrier field pruned (alef #480). ~keep
            let pruned = config.trait_bridge_language_surface(validated_api.api(), lang);
            let validated_api = trait_bridge::validated_language_surface(&pruned, validated_api);
            let wrappers = config.service_wrapper_surface(validated_api.api(), lang);
            let validated_api = trait_bridge::validated_language_surface(&wrappers, validated_api);
            let files = backend.generate_type_stubs_checked(validated_api, config)?;
            Ok((lang, files))
        })
        .collect::<anyhow::Result<Vec<_>>>()?
        .into_iter()
        .filter(|(_, files)| !files.is_empty())
        .collect();
    Ok(results)
}

/// Generate service API (idiomatic app object + handler bridge) for backends that
/// declare `supports_service_api`.  Only invoked when `api.services` is non-empty.
/// Fails for languages whose backends do not support service API yet.
pub fn generate_service_api(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    languages: &[Language],
) -> anyhow::Result<Vec<(Language, Vec<GeneratedFile>)>> {
    generate_service_api_impl(api, config, languages, None)
}

pub(crate) fn generate_service_api_for_manifest(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    languages: &[Language],
    config_path: &Path,
) -> anyhow::Result<Vec<(Language, Vec<GeneratedFile>)>> {
    generate_service_api_impl(api, config, languages, Some(config_path))
}

fn generate_service_api_impl(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    languages: &[Language],
    config_path: Option<&Path>,
) -> anyhow::Result<Vec<(Language, Vec<GeneratedFile>)>> {
    let projected_api = project_binding_api(api, config, languages)?;
    let validated_api = validate_generation_api(&projected_api, config, languages)?;
    let api = validated_api.api();

    if api.services.is_empty() {
        return Ok(vec![]);
    }
    let non_python_api = manifest_surface(api, config, config_path)?;

    let results: Vec<(Language, Vec<GeneratedFile>)> = languages
        .par_iter()
        .copied()
        .filter(|&lang| {
            registry::try_get_backend(lang).is_some_and(|backend| backend.capabilities().supports_service_api)
        })
        .map(|lang| {
            let backend = registry::get_backend(lang);
            let validated_api = host_language_surface(validated_api, &non_python_api, lang);
            // Shadowed so every emitter reached from this closure reads the same per-language
            // surface, with an excluded bridge's carrier field pruned (alef #480). ~keep
            let pruned = config.trait_bridge_language_surface(validated_api.api(), lang);
            let validated_api = trait_bridge::validated_language_surface(&pruned, validated_api);
            let files = service::generate_for_language(&*backend, validated_api, config, config_path, lang)?;
            Ok((lang, files))
        })
        .collect::<anyhow::Result<Vec<_>>>()?
        .into_iter()
        .filter(|(_, files)| !files.is_empty())
        .collect();
    Ok(results)
}

fn manifest_surface(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    config_path: Option<&Path>,
) -> anyhow::Result<Option<ApiSurface>> {
    match config_path {
        Some(path) => aliases::read_non_python_surface(api, path, config),
        None => Ok(None),
    }
}

/// Candidate filenames for a language's package public-API entry file.
///
/// The package entry file is where an
/// [`crate::core::extension::Extension::public_api_additions`] contribution is
/// appended (e.g. Python's `__init__.py`, Ruby's `<gem>.rb`, PHP's facade class
/// file). Some conventions are dynamic — the Ruby gem entry is named after the
/// gem, the PHP facade after the extension — so this resolves against the crate
/// config rather than returning a fixed string. Languages with no recognized
/// entry-file convention (or whose entry file is produced outside this
/// public-API pass) return an empty list, making the additions a silent no-op.
/// New languages are added here only as their entry file is produced within this
/// pass — Go, Dart, and Node emit their entry file (`binding.go`, the Dart
/// barrel, the JS/TS surface) in a different pass, so wiring them here would be a
/// no-op and is deliberately omitted.
fn package_entry_filenames(language: Language, config: &ResolvedCrateConfig) -> Vec<String> {
    match language {
        Language::Python => vec!["__init__.py".to_string()],
        Language::Ruby => vec![format!("{}.rb", config.ruby_gem_name().replace('-', "_"))],
        Language::Php => {
            use heck::ToPascalCase;
            vec![format!("{}.php", config.php_extension_name().to_pascal_case())]
        }
        _ => Vec::new(),
    }
}

/// Append `lines` to the package entry file for `language` within `files`.
///
/// Core stays dumb: it only appends, skipping any line already present so
/// repeated application (or re-runs) is idempotent. The extension owns all
/// language semantics of the appended lines. No-op when `lines` is empty, the
/// language has no known entry-file convention, or no matching file is present.
fn append_public_api_additions(
    files: &mut [GeneratedFile],
    language: Language,
    config: &ResolvedCrateConfig,
    lines: &[String],
) {
    if lines.is_empty() {
        return;
    }
    let names = package_entry_filenames(language, config);
    if names.is_empty() {
        return;
    }
    let Some(init_file) = files.iter_mut().find(|f| {
        f.path
            .file_name()
            .is_some_and(|n| names.iter().any(|t| n == t.as_str()))
    }) else {
        return;
    };

    let mut seen: std::collections::HashSet<String> = init_file.content.lines().map(str::to_string).collect();
    let mut appended = String::new();
    for line in lines {
        if seen.insert(line.clone()) {
            appended.push_str(line);
            appended.push('\n');
        }
    }
    if appended.is_empty() {
        return;
    }
    if !init_file.content.is_empty() && !init_file.content.ends_with('\n') {
        init_file.content.push('\n');
    }
    init_file.content.push_str(&appended);
}

/// Generate public API wrappers for given languages.
pub fn generate_public_api(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    languages: &[Language],
    config_path: &Path,
) -> anyhow::Result<Vec<(Language, Vec<GeneratedFile>)>> {
    let projected_api = project_binding_api(api, config, languages)?;
    let validated_api = validate_generation_api(&projected_api, config, languages)?;
    let non_python_api = aliases::read_non_python_surface(&projected_api, config_path, config)?;

    let results: Vec<(Language, Vec<GeneratedFile>)> = languages
        .par_iter()
        .map(|&lang| {
            let Some(backend) = registry::try_get_backend(lang) else {
                return Ok((lang, Vec::new()));
            };
            let validated_api = host_language_surface(validated_api, &non_python_api, lang);
            // Shadowed so every emitter reached from this closure reads the same per-language
            // surface, with an excluded bridge's carrier field pruned (alef #480). ~keep
            let pruned = config.trait_bridge_language_surface(validated_api.api(), lang);
            let validated_api = trait_bridge::validated_language_surface(&pruned, validated_api);
            let wrappers = config.service_wrapper_surface(validated_api.api(), lang);
            let validated_api = trait_bridge::validated_language_surface(&wrappers, validated_api);
            let mut files = backend.generate_public_api_checked(validated_api, config)?;

            crate::with_extensions(|exts| {
                for ext in exts {
                    let raw = crate::core::extension::read_extension_config(config_path, ext.name())
                        .with_context(|| format!("extension `{}`: failed to read config from alef.toml", ext.name()))?;
                    let cfg = ext
                        .parse_config(raw.as_ref())
                        .with_context(|| format!("extension `{}`: failed to parse config", ext.name()))?;
                    let additions = ext
                        .public_api_additions(validated_api.api(), &cfg, lang)
                        .with_context(|| format!("extension `{}`: public_api_additions({lang}) failed", ext.name()))?;
                    append_public_api_additions(&mut files, lang, config, &additions);
                }
                Ok::<(), anyhow::Error>(())
            })?;

            Ok((lang, files))
        })
        .collect::<anyhow::Result<Vec<_>>>()?
        .into_iter()
        .filter(|(_, files)| !files.is_empty())
        .collect();
    Ok(results)
}

/// The requested languages whose bindings are generated against the FFI crate while the crate does
/// not configure one.
///
/// ~keep `configured` is the crate's declared language set; `requested` is what this run was asked
/// to generate. The check used to test `requested` for FFI, but that is the `--lang`-filtered set,
/// so every deliberate single-language regen (`alef generate --lang csharp`) warned that FFI was
/// missing even when the FFI crate was configured, generated and committed. The condition the
/// message describes is a property of the configuration, not of one invocation's scope.
fn languages_missing_ffi(configured: &[Language], requested: &[Language]) -> Vec<Language> {
    if configured.contains(&Language::Ffi) {
        return Vec::new();
    }
    requested
        .iter()
        .copied()
        .filter(|lang| matches!(lang, Language::Go | Language::Java | Language::Csharp))
        .collect()
}

#[cfg(test)]
mod tests;
