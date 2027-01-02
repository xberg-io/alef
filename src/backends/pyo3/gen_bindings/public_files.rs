use super::{errors, functions, types};
use crate::core::backend::GeneratedFile;
use crate::core::config::{Language, ResolvedCrateConfig, resolve_output_dir};
use crate::core::ir::ApiSurface;
use ahash::AHashSet;
use std::path::PathBuf;

pub(super) fn generate_type_stubs(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
) -> anyhow::Result<Vec<GeneratedFile>> {
    let stubs_config = match config.python.as_ref().and_then(|c| c.stubs.as_ref()) {
        Some(s) => s,
        None => return Ok(vec![]),
    };

    let content = stub_content(api, config)?;

    let stubs_path = resolve_output_dir(
        Some(&stubs_config.output),
        &config.name,
        stubs_config.output.to_string_lossy().as_ref(),
    );

    Ok(vec![GeneratedFile {
        path: PathBuf::from(&stubs_path).join(format!("{}.pyi", config.python_module_name())),
        content,
        generated_header: true,
    }])
}

/// The `.pyi` declaration of the native module.
pub(in crate::backends::pyo3) fn stub_content(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
) -> anyhow::Result<String> {
    let stubs_exclude_functions: AHashSet<String> = config
        .python
        .as_ref()
        .map(|c| c.exclude_functions.iter().cloned().collect())
        .unwrap_or_default();
    let active_trait_bridges: Vec<_> = config.trait_bridges_for(Language::Python).cloned().collect();
    let mut content =
        crate::backends::pyo3::gen_stubs::gen_stubs(api, &active_trait_bridges, config, &stubs_exclude_functions)?;
    if super::managed_runtime::enabled(config) && super::managed_runtime::has_async(api) {
        content.push_str("\ndef shutdown_async_runtime() -> None:\n    \"\"\"Stop the idle async runtime and release its threads and descriptors.\"\"\"\n");
    }
    if !config.components.is_empty() {
        content.push_str(
            "\n\ndef component_load(component: str) -> None: ...\n\ndef component_prefetch(components: list[str] | None = None) -> list[str]: ...\n\ndef component_status(component: str) -> str: ...\n\ndef component_cache_path(component: str) -> str: ...\n\ndef component_activate(component: str) -> None: ...\n",
        );
    }
    Ok(content)
}

/// The import name of the public Python package.
pub(super) fn python_package_name(config: &ResolvedCrateConfig) -> String {
    python_output_base(config)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| config.name.replace('-', "_"))
}

/// Directory the Python package sources are written to.
pub(in crate::backends::pyo3) fn python_output_base(config: &ResolvedCrateConfig) -> PathBuf {
    config
        .python
        .as_ref()
        .and_then(|p| p.stubs.as_ref())
        .map(|s| PathBuf::from(&s.output))
        .unwrap_or_else(|| {
            let package_name = config.name.replace('-', "_");
            PathBuf::from(format!("packages/python/{}", package_name))
        })
}

/// Append the component re-exports to `__init__.py` content and return the `components.py` source.
fn append_component_exports(init_content: &mut String, module_name: &str) -> String {
    let component_names = [
        "component_cache_path",
        "component_load",
        "component_prefetch",
        "component_status",
        "component_activate",
    ];
    init_content.push_str("\nfrom .components import (\n");
    for name in component_names {
        init_content.push_str(&format!("    {name},\n"));
    }
    init_content.push_str(")\n\n__all__.extend([\n");
    for name in component_names {
        init_content.push_str(&format!("    \"{name}\",\n"));
    }
    init_content.push_str("])\n");

    format!(
        "from .{module_name} import (\n    component_activate,\n    component_cache_path,\n    component_load,\n    component_prefetch,\n    component_status,\n)\n\n__all__ = [\n    \"component_activate\",\n    \"component_cache_path\",\n    \"component_load\",\n    \"component_prefetch\",\n    \"component_status\",\n]\n"
    )
}

fn generated_py_file(output_base: &std::path::Path, name: &str, content: String) -> GeneratedFile {
    GeneratedFile {
        path: output_base.join(name),
        content,
        generated_header: true,
    }
}

fn python_exclude_functions(config: &ResolvedCrateConfig) -> AHashSet<String> {
    config
        .python
        .as_ref()
        .map(|c| c.exclude_functions.iter().cloned().collect())
        .unwrap_or_default()
}

/// The configured extra `__init__` imports, plus the async-runtime shutdown hook when the
/// managed runtime is enabled and the surface has async items.
fn extra_init_imports(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    module_name: &str,
) -> std::collections::BTreeMap<String, Vec<String>> {
    let mut extra_init_imports = config
        .python
        .as_ref()
        .map(|c| c.extra_init_imports.clone())
        .unwrap_or_default();
    if super::managed_runtime::enabled(config) && super::managed_runtime::has_async(api) {
        extra_init_imports
            .entry(format!(".{module_name}"))
            .or_default()
            .push("shutdown_async_runtime".into());
    }
    extra_init_imports
}

pub(super) fn python_reexported_types(config: &ResolvedCrateConfig) -> Vec<String> {
    config
        .python
        .as_ref()
        .map(|c| c.reexported_types.clone())
        .unwrap_or_default()
}

pub(super) fn generate_public_api(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
) -> anyhow::Result<Vec<GeneratedFile>> {
    let module_name = config.python_module_name();

    let output_base = python_output_base(config);

    let mut files = vec![];

    let reexported_types = python_reexported_types(config);
    let active_trait_bridges: Vec<_> = config.trait_bridges_for(Language::Python).cloned().collect();

    let has_serde = types::crate_has_serde(config);
    let options_content = types::gen_options_py(
        api,
        &config.core_import_name(),
        &module_name,
        &config.dto,
        &reexported_types,
        has_serde,
        &active_trait_bridges,
        &config.adapters,
        config.python.as_ref().is_some_and(|python| python.kw_only_options),
    );
    files.push(generated_py_file(&output_base, "options.py", options_content));

    let exclude_functions = python_exclude_functions(config);
    let capsule_types = config
        .python
        .as_ref()
        .map(|c| c.capsule_types.clone())
        .unwrap_or_default();
    let api_content = functions::gen_api_py(
        api,
        &module_name,
        &active_trait_bridges,
        &config.dto,
        &capsule_types,
        &config.opaque_types,
        &config.adapters,
        &reexported_types,
        &exclude_functions,
        config,
    );
    files.push(generated_py_file(&output_base, "api.py", api_content));

    let exceptions_content = errors::gen_exceptions_py(api, &module_name);
    files.push(generated_py_file(&output_base, "exceptions.py", exceptions_content));

    let extra_init_imports = extra_init_imports(api, config, &module_name);
    let mut init_content = errors::gen_init_py(
        api,
        &module_name,
        &api.version,
        &config.dto,
        &reexported_types,
        &active_trait_bridges,
        &extra_init_imports,
        &capsule_types,
        &config.adapters,
        &config.opaque_types,
        &exclude_functions,
    );
    // `api.py` installs the method wrappers on the native classes, so it must be imported even
    // when the package re-exports nothing from it. ~keep
    if !super::method_conversions::converted_methods(api, config).is_empty()
        && !init_content.contains("from .api import")
    {
        init_content.push_str("\nfrom . import api as _api  # noqa: F401\n");
    }
    if !config.components.is_empty() {
        let component_content = append_component_exports(&mut init_content, &module_name);
        files.push(GeneratedFile {
            path: output_base.join("components.py"),
            content: component_content,
            generated_header: true,
        });
    }
    files.push(generated_py_file(&output_base, "__init__.py", init_content));

    if config.python.as_ref().is_some_and(|python| python.wrapper_tests) {
        let stub = stub_content(api, config)?;
        files.extend(crate::backends::pyo3::wrapper_tests::generate(
            &output_base,
            &module_name,
            stub,
            api,
            config,
        ));
    }

    Ok(files)
}

#[cfg(test)]
mod path_safety_tests {
    use super::*;
    use crate::core::config::NewAlefConfig;

    #[test]
    fn python_stubs_sink_fires_with_a_contained_module_path() {
        let parsed: NewAlefConfig = toml::from_str(
            r#"
[workspace]
languages = ["python"]
[[crates]]
name = "sample-core"
sources = []
[crates.python]
module_name = "safe_module"
[crates.python.stubs]
output = "stubs"
"#,
        )
        .expect("valid config");
        let config = parsed.resolve().expect("resolve").remove(0);

        let files = generate_type_stubs(&ApiSurface::default(), &config).expect("stubs render");
        assert_eq!(files.len(), 1, "the conditional stubs sink must fire");
        assert_eq!(files[0].path, PathBuf::from("stubs/safe_module.pyi"));
        crate::core::config::output::validate_output_path(&files[0].path).expect("stub path remains contained");
    }
}
