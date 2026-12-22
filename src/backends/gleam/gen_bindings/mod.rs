use crate::backends::gleam::naming::gleam_nif_module;
use crate::core::backend::{
    Backend, BuildConfig, BuildDependency, Capabilities, GeneratedFile, TraitBridgeRegistrationSurface,
};
use crate::core::config::{Language, ResolvedCrateConfig, TraitBridgeConfig, resolve_output_dir};
use crate::core::ir::ApiSurface;
use std::collections::BTreeSet;
use std::path::PathBuf;

mod helpers;
mod nif_external;
mod trait_bridge;
mod variant_collision;

use nif_external::{
    emit_enum, emit_error_type, emit_from_json_fn, emit_function, emit_method, emit_resource_type, emit_type,
};
use trait_bridge::{emit_trait_bridge_shims, emit_trait_support_nifs};
use variant_collision::build_collision_set;

fn gleam_module_name(crate_name: &str) -> String {
    crate_name.replace('-', "_")
}

pub struct GleamBackend;

impl Backend for GleamBackend {
    fn name(&self) -> &str {
        "gleam"
    }

    fn language(&self) -> Language {
        Language::Gleam
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            supports_async: false,
            supports_classes: false,
            supports_enums: true,
            supports_option: true,
            supports_result: true,
            supports_callbacks: false,
            supports_streaming: false,
            supports_service_api: false,
        }
    }

    fn generate_bindings(&self, api: &ApiSurface, config: &ResolvedCrateConfig) -> anyhow::Result<Vec<GeneratedFile>> {
        // Order the IR once, before anything reads it: every emission loop below concatenates
        // api.types/enums/functions/errors into a single generated file in Vec order. ~keep
        let sorted_api = crate::backends::ir_order::with_sorted_items(api);
        let api = &sorted_api;
        let module_name = gleam_module_name(&config.name);
        let nif_module = gleam_nif_module(config);

        let exclude_functions = excluded_names(config, |c| &c.exclude_functions);
        let exclude_types = excluded_names(config, |c| &c.exclude_types);

        let mut imports: BTreeSet<&'static str> = BTreeSet::new();
        let mut body = String::new();

        emit_types_enums_and_errors(api, config, &module_name, &exclude_types, &mut body, &mut imports);

        let declared_errors: Vec<String> = api.errors.iter().map(|e| e.name.clone()).collect();
        for f in api
            .functions
            .iter()
            .filter(|f| !exclude_functions.contains(f.name.as_str()))
        {
            emit_function(f, &nif_module, &declared_errors, &mut body, &mut imports);
            body.push('\n');
        }

        for ty in api.types.iter().filter(|t| {
            !t.is_trait
                && !t.is_opaque
                && !t.fields.is_empty()
                && t.has_serde
                && !exclude_types.contains(t.name.as_str())
        }) {
            emit_from_json_fn(ty, &nif_module, &mut body);
            body.push('\n');
        }

        for ty in api
            .types
            .iter()
            .filter(|t| !t.is_trait && !exclude_types.contains(t.name.as_str()) && !t.methods.is_empty())
        {
            emit_resource_type(ty, &mut body, &mut imports);
            body.push('\n');
            for method in &ty.methods {
                emit_method(method, &ty.name, &nif_module, &declared_errors, &mut body, &mut imports);
                body.push('\n');
            }
        }

        emit_trait_bridges(api, config, &nif_module, &declared_errors, &mut body, &mut imports);

        if !config.components.is_empty() {
            emit_component_api(&nif_module, &mut body, &mut imports);
        }

        let content = assemble_module(&imports, &body);

        let dir = resolve_output_dir(None, &config.name, "packages/gleam/src");
        let path = PathBuf::from(dir).join(format!("{module_name}.gleam"));

        Ok(vec![GeneratedFile {
            path,
            content,
            generated_header: false,
        }])
    }

    fn build_config(&self) -> Option<BuildConfig> {
        Some(BuildConfig {
            tool: "gleam",
            crate_suffix: "",
            build_dep: BuildDependency::Rustler,
            post_build: vec![],
        })
    }

    /// Gleam names its register shim after the *trait*, while `unregister`/`clear` keep the
    /// configured names verbatim — see `trait_bridge::emit_trait_bridge_shims`. The register
    /// shim is emitted whether or not the trait resolves in the `ApiSurface`, so `api` is
    /// deliberately unused here. ~keep
    fn trait_bridge_registration_surface(
        &self,
        _api: &ApiSurface,
        config: &ResolvedCrateConfig,
    ) -> Vec<TraitBridgeRegistrationSurface> {
        config
            .trait_bridges_for(Language::Gleam)
            .filter(|bridge| bridge.is_active_for("gleam"))
            .filter(|bridge| {
                bridge.register_fn.is_some() || bridge.unregister_fn.is_some() || bridge.clear_fn.is_some()
            })
            .map(|bridge| TraitBridgeRegistrationSurface {
                trait_name: bridge.trait_name.clone(),
                register_symbol: bridge
                    .register_fn
                    .as_ref()
                    .map(|_| trait_bridge::gleam_register_fn_name(&bridge.trait_name)),
                unregister_symbol: bridge.unregister_fn.clone(),
                clear_symbol: bridge.clear_fn.clone(),
            })
            .collect()
    }
}

fn emit_component_api(nif_module: &str, out: &mut String, imports: &mut BTreeSet<&'static str>) {
    imports.insert("import gleam/option.{type Option}");
    out.push_str("/// Ensure a signed native component is downloaded, verified, and loaded.\n");
    out.push_str(&format!(
        "@external(erlang, \"{nif_module}\", \"component_load\")\n\
         pub fn component_load(component: String) -> Result(Nil, String)\n\n"
    ));
    out.push_str("/// Prefetch one component, or every configured component when passed None.\n");
    out.push_str(&format!(
        "@external(erlang, \"{nif_module}\", \"component_prefetch\")\n\
         pub fn component_prefetch(components: Option(List(String))) -> Result(List(String), String)\n\n"
    ));
    out.push_str("/// Return missing, cached:<path>, or loaded:<path> for a component.\n");
    out.push_str(&format!(
        "@external(erlang, \"{nif_module}\", \"component_status\")\n\
         pub fn component_status(component: String) -> Result(String, String)\n\n"
    ));
    out.push_str("/// Return the verified content-addressed cache path for a component.\n");
    out.push_str(&format!(
        "@external(erlang, \"{nif_module}\", \"component_cache_path\")\n\
         pub fn component_cache_path(component: String) -> Result(String, String)\n\n"
    ));
}

fn emit_types_enums_and_errors(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    module_name: &str,
    exclude_types: &std::collections::HashSet<&str>,
    body: &mut String,
    imports: &mut BTreeSet<&'static str>,
) {
    for ty in api
        .types
        .iter()
        .filter(|t| !(exclude_types.contains(t.name.as_str()) || !t.is_trait && !t.methods.is_empty()))
    {
        emit_type(ty, body, imports);
        body.push('\n');
    }

    let collisions = build_collision_set(api);

    // The dependency this binding wraps -- used to tell a HOST-owned cfg-gated enum variant
    // (declared unconditionally, deferring to the compiler) apart from a FOREIGN one this
    // binding's own `configured_features` may prove unreachable. See `emit_enum`'s doc
    // comment for why Gleam's declaration must consult the same authority the Rustler NIF
    // declaration it shims already does. ~keep
    let configured_features = crate::codegen::cfg::enabled_features_for_language(config, Language::Gleam);
    for en in api.enums.iter().filter(|e| !exclude_types.contains(e.name.as_str())) {
        emit_enum(
            en,
            &collisions,
            module_name,
            Some(configured_features.as_slice()),
            body,
            imports,
        );
        body.push('\n');
    }

    for err in &api.errors {
        emit_error_type(err, &collisions, body, imports);
        body.push('\n');
    }
}

fn excluded_names<'a>(
    config: &'a ResolvedCrateConfig,
    select: impl Fn(&'a crate::core::config::GleamConfig) -> &'a Vec<String>,
) -> std::collections::HashSet<&'a str> {
    config
        .gleam
        .as_ref()
        .map(|c| select(c).iter().map(String::as_str).collect())
        .unwrap_or_default()
}

fn emit_trait_bridges(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    nif_module: &str,
    declared_errors: &[String],
    body: &mut String,
    imports: &mut BTreeSet<&'static str>,
) {
    let active_bridges: Vec<&TraitBridgeConfig> = config
        .trait_bridges_for(Language::Gleam)
        .filter(|b| !b.exclude_languages.iter().any(|l| l == "gleam"))
        .collect();

    let visible_type_names: std::collections::HashSet<&str> = api
        .types
        .iter()
        .filter(|t| !t.is_trait)
        .map(|t| t.name.as_str())
        .chain(api.enums.iter().map(|e| e.name.as_str()))
        .collect();
    let mut support_nifs_emitted = false;
    for bridge_cfg in &active_bridges {
        let trait_type = api.types.iter().find(|t| t.is_trait && t.name == bridge_cfg.trait_name);
        emit_trait_bridge_shims(
            bridge_cfg,
            trait_type,
            nif_module,
            declared_errors,
            &visible_type_names,
            body,
            imports,
        );
        body.push('\n');

        if !support_nifs_emitted {
            emit_trait_support_nifs(nif_module, body);
            support_nifs_emitted = true;
        }
    }
}

fn assemble_module(imports: &BTreeSet<&'static str>, body: &str) -> String {
    let mut content = String::new();
    content.push_str(crate::core::hash::SELF_MARKING_HEADER_LINE);
    content.push_str("\n\n");
    for import in imports {
        content.push_str(&crate::backends::gleam::template_env::render(
            "import_line.jinja",
            crate::alef_context! {
                import => import,
            },
        ));
    }
    if !imports.is_empty() {
        content.push('\n');
    }
    content.push_str(body);
    content
}

#[cfg(test)]
mod component_tests {
    use super::*;

    #[test]
    fn component_api_matches_rustler_nif_contract() {
        let mut output = String::new();
        let mut imports = BTreeSet::new();
        emit_component_api("Elixir.Demo.Native", &mut output, &mut imports);

        assert!(output.contains("component_load(component: String) -> Result(Nil, String)"));
        assert!(output.contains("component_prefetch(components: Option(List(String)))"));
        assert!(output.contains("component_status(component: String) -> Result(String, String)"));
        assert!(output.contains("component_cache_path(component: String) -> Result(String, String)"));
        assert!(imports.contains("import gleam/option.{type Option}"));
    }
}
