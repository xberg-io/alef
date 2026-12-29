mod enum_render;
mod error_render;
pub(crate) mod excludes;
mod function_render;
mod streaming;
mod swift_callback;
mod trait_bridge_render;
mod type_render;

use crate::codegen::cfg::collect_cfg_features;
use crate::core::backend::GeneratedFile;
use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, EnumDef, ErrorDef, FunctionDef, TypeDef};
use crate::docs::is_doc_hidden;
use crate::docs::naming::{lang_display_name, lang_slug};
use crate::docs::sorting::{is_update_type, type_sort_key};
use crate::docs::template_env;
use std::collections::HashSet;
use std::path::PathBuf;

use enum_render::render_enum;
use error_render::render_error;
use excludes::language_excludes;
use function_render::render_function;
use trait_bridge_render::render_trait_bridges;
use type_render::render_type;

#[cfg(test)]
pub(crate) fn push_parameters_table_for_test(
    out: &mut String,
    params: &[crate::core::ir::ParamDef],
    param_docs: &std::collections::HashMap<String, String>,
    lang: Language,
    ffi_prefix: &str,
    api: &ApiSurface,
    free_function: bool,
) {
    function_render::push_parameters_table(out, params, param_docs, lang, ffi_prefix, api, free_function, false);
}

#[cfg(test)]
pub(crate) fn render_function_for_test(
    func: &FunctionDef,
    lang: Language,
    config: &ResolvedCrateConfig,
    api: &ApiSurface,
) -> String {
    render_function(func, lang, config, api, "")
}

pub(super) fn reference_path(lang: Language, output_dir: &str) -> PathBuf {
    PathBuf::from(format!("{output_dir}/api-{}.md", lang_slug(lang)))
}

pub(super) fn generate_lang_doc(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    lang: Language,
    output_dir: &str,
    ffi_prefix: &str,
) -> anyhow::Result<GeneratedFile> {
    // Filter the surface to what this binding actually compiles: items (and ~keep
    // their fields/variants) gated behind a `#[cfg(feature = "...")]` the ~keep
    // binding does not enable are compiled out of the real binding, so they ~keep
    // must not appear in its reference docs. ~keep
    let effective_features = effective_docs_features(api, config, lang);
    let enabled_features: HashSet<&str> = effective_features.iter().map(String::as_str).collect();
    // A reference page renders one section per public function, so it is an emitting consumer in
    // the sense `codegen::fn_dedup` describes: the extractor deliberately keeps one `FunctionDef`
    // per `cfg` gate a function is reachable through, and every consumer that emits a single
    // artefact per name must OR-merge those groups itself. Skipping this printed the same function
    // twice, byte-identical, because `render_function` never reads `cfg` — the only field that
    // differed between the two entries. ~keep
    let filtered_api = api.with_cfg_filtered_deep(&enabled_features).with_deduped_functions();
    // Docs is a second generator, not a view of the first: it reaches `render_type` with the raw
    // surface, so without the same per-language carrier prune the backends get, this page
    // documents a config field the binding no longer has -- the exact
    // two-generators-disagree shape (alef #480). `render_type` already routes non-Rust field
    // rendering through `binding_fields`, so marking the carrier here is all it takes. ~keep
    let pruned = config.trait_bridge_language_surface(&filtered_api, lang);
    let api = pruned.as_ref().unwrap_or(&filtered_api);

    let lang_display = lang_display_name(lang);
    let version = &api.version;

    let mut out = String::with_capacity(8192);
    let (exclude_functions, exclude_types) = language_excludes(config, lang);

    out.push_str(&template_env::render(
        "front_matter.jinja",
        crate::alef_context! { title => format!("{lang_display} API Reference") },
    ));
    out.push('\n');
    out.push_str(&template_env::render(
        "version_heading.jinja",
        crate::alef_context! { marker => "##", title => format!("{lang_display} API Reference"), version => version },
    ));

    let public_fns: Vec<&FunctionDef> = api
        .functions
        .iter()
        .filter(|f| !exclude_functions.contains(&f.name) && (lang == Language::Rust || !f.binding_excluded))
        .filter(|f| !is_doc_hidden(&f.binding_exclusion_reason))
        .collect();
    if !public_fns.is_empty() {
        out.push_str("### Functions\n\n");
        for func in &public_fns {
            out.push_str(&render_function(func, lang, config, api, ffi_prefix));
            out.push_str("\n---\n\n");
        }
    }

    let mut types_to_doc: Vec<&TypeDef> = api
        .types
        .iter()
        .filter(|t| {
            !is_update_type(&t.name)
                && !exclude_types.contains(&t.name)
                && (lang == Language::Rust || !t.binding_excluded)
                && !is_doc_hidden(&t.binding_exclusion_reason)
        })
        .collect();

    types_to_doc.sort_by(|a, b| type_sort_key(&a.name).cmp(&type_sort_key(&b.name)));

    if !types_to_doc.is_empty() {
        out.push_str("### Types\n\n");
        for ty in &types_to_doc {
            out.push_str(&render_type(ty, lang, config, api, ffi_prefix));
            out.push_str("\n---\n\n");
        }
    }

    let enums_to_doc: Vec<&EnumDef> = api
        .enums
        .iter()
        .filter(|e| !exclude_types.contains(&e.name) && (lang == Language::Rust || !e.binding_excluded))
        .filter(|e| !is_doc_hidden(&e.binding_exclusion_reason))
        .collect();
    if !enums_to_doc.is_empty() {
        out.push_str("### Enums\n\n");
        for en in &enums_to_doc {
            out.push_str(&render_enum(en, lang, config, api, ffi_prefix));
            out.push_str("\n---\n\n");
        }
    }

    let errors_to_doc: Vec<&ErrorDef> = api
        .errors
        .iter()
        .filter(|e| lang == Language::Rust || !e.binding_excluded)
        .filter(|e| !is_doc_hidden(&e.binding_exclusion_reason))
        .collect();
    if !errors_to_doc.is_empty() {
        out.push_str("### Errors\n\n");
        for err in &errors_to_doc {
            out.push_str(&render_error(err, api, lang, ffi_prefix));
            out.push_str("\n---\n\n");
        }
    }

    out.push_str(&render_trait_bridges(api, config, lang));

    let path = reference_path(lang, output_dir);

    Ok(GeneratedFile {
        path,
        content: out,
        generated_header: false,
    })
}

/// Compute the feature set a language's binding actually compiles, for the
/// purpose of cfg-filtering the reference docs.
///
/// This must mirror how each backend resolves the feature set that lands in its
/// generated Cargo.toml, otherwise the docs diverge from the real binding
/// surface:
///
/// - Swift and Dart force-enable *every* feature referenced by any `#[cfg]` in
///   the surface (so all conditionally-compiled items build), minus the
///   features listed in `excluded_default_features`. Their generated
///   `[features] default = [...]` is exactly that set (see the swift/dart
///   `gen_rust_crate` cargo emitters), so docs must use the same set — using
///   only the configured `features` list would wrongly drop items gated behind
///   features that are implicitly enabled.
/// - Every other language uses its configured feature list, resolved through the
///   core crate's own `[features]` table by
///   [`crate::codegen::cfg::enabled_features_for_language`]. A configured umbrella
///   such as `wasm-target` is a real, documented shape here, and only `full` is
///   a hard-coded universal satisfier in `cfg_feature_satisfied` — so matching
///   the umbrella literally would document away every `#[cfg(feature =
///   "<member>")]` item the binding does compile. Every backend whose codegen
///   cfg-filters against its configured list expands it the same way, and docs
///   must use the identical derivation or the reference pages contradict the
///   binding they describe. ~keep
pub(crate) fn effective_docs_features(api: &ApiSurface, config: &ResolvedCrateConfig, lang: Language) -> Vec<String> {
    let mut features: HashSet<String> = crate::codegen::cfg::enabled_features_for_language(config, lang)
        .into_iter()
        .collect();

    let excluded_default: Option<&[String]> = match lang {
        Language::Swift => config.swift.as_ref().map(|c| c.excluded_default_features.as_slice()),
        Language::Dart => config.dart.as_ref().map(|c| c.excluded_default_features.as_slice()),
        _ => None,
    };

    if let Some(excluded) = excluded_default {
        let excluded: HashSet<&str> = excluded.iter().map(String::as_str).collect();
        for feature in collect_cfg_features(api) {
            if !excluded.contains(feature.as_str()) {
                features.insert(feature);
            }
        }
    }

    features.into_iter().collect()
}
