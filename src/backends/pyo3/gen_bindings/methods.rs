//! PyO3 module initialisation function generation.

use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::ir::ApiSurface;
use ahash::AHashSet;

/// Generate the async runtime initialization function.
pub(super) fn gen_async_runtime_init() -> String {
    r#"#[pyfunction]
pub fn init_async_runtime() -> PyResult<()> {
    // Tokio runtime auto-initializes on first future_into_py call
    Ok(())
}"#
    .to_string()
}

/// Generate the module initialization function.
pub(super) fn gen_module_init(module_name: &str, api: &ApiSurface, config: &ResolvedCrateConfig) -> String {
    let active_trait_bridges: Vec<_> = config
        .trait_bridges_for(crate::core::config::Language::Python)
        .cloned()
        .collect();
    let mut lines = vec![
        "#[pymodule]".to_string(),
        format!("pub fn {module_name}(m: &Bound<'_, PyModule>) -> PyResult<()> {{"),
    ];

    let reexported = super::public_files::python_reexported_types(config);
    // Both the constructors and the trait-bridge helper import the public package by this name. ~keep
    if !active_trait_bridges.is_empty()
        || !super::natively_accepted_dataclasses(api, &config.dto, &reexported).is_empty()
    {
        lines.push("    alef_record_package(m)?;".to_string());
    }

    let has_async = super::managed_runtime::has_async(api);
    let managed_async = has_async && super::managed_runtime::enabled(config);

    if has_async {
        lines.push("    m.add_function(wrap_pyfunction!(init_async_runtime, m)?)?;".to_string());
        if managed_async {
            lines.push("    alef_async_runtime::register_exit_hook(m.py())?;".to_string());
            lines.push("    m.add_function(wrap_pyfunction!(shutdown_async_runtime, m)?)?;".to_string());
        } else {
            // Before the custom `init_calls`, so a consumer's own builder still wins. ~keep
            lines.push("    alef_default_runtime::configure();".to_string());
        }
    }

    if let Some(reg) = config.custom_registrations.for_language(Language::Python) {
        for class in &reg.classes {
            lines.push(format!("    m.add_class::<{class}>()?;"));
        }
        for func in &reg.functions {
            lines.push(format!("    m.add_function(wrap_pyfunction!({func}, m)?)?;"));
        }
        for call in &reg.init_calls {
            lines.push(format!("    {call}"));
        }
    }

    if !config.components.is_empty() {
        for function in [
            "component_load",
            "component_prefetch",
            "component_status",
            "component_cache_path",
            "component_activate",
        ] {
            lines.push(format!("    m.add_function(wrap_pyfunction!({function}, m)?)?;"));
        }
    }

    // `{service_snake}_{entrypoint}` `#[pyfunction]`s — register each so the Python
    {
        use heck::ToSnakeCase as _;
        for service in &api.services {
            let service_snake = service.name.to_snake_case();
            for ep in &service.entrypoints {
                lines.push(format!(
                    "    m.add_function(wrap_pyfunction!(service::{service_snake}_{}, m)?)?;",
                    ep.method
                ));
            }
        }
    }

    let mod_exclude_functions: ahash::AHashSet<String> = config
        .python
        .as_ref()
        .map(|c| c.exclude_functions.iter().cloned().collect())
        .unwrap_or_default();
    let mut mod_exclude_types: ahash::AHashSet<String> = config
        .python
        .as_ref()
        .map(|c| c.exclude_types.iter().cloned().collect())
        .unwrap_or_default();
    // loop skips emitting `#[pyclass]` structs for them, so the module-init loop must also
    let python_capsule_types: AHashSet<String> = config
        .python
        .as_ref()
        .map(|c| c.capsule_types.keys().cloned().collect())
        .unwrap_or_default();
    for name in config.opaque_types.keys() {
        if python_capsule_types.contains(name) {
            mod_exclude_types.insert(name.clone());
        }
    }
    // Capsule types have no #[pyclass] struct — emitting m.add_class::<T>() for them
    let capsule_type_names: AHashSet<String> = config
        .python
        .as_ref()
        .map(|c| c.capsule_types.keys().cloned().collect())
        .unwrap_or_default();

    let error_type_names: AHashSet<&str> = api.errors.iter().map(|e| e.name.as_str()).collect();

    let mut registered: AHashSet<String> = AHashSet::new();
    for typ in api
        .types
        .iter()
        .filter(|typ| !typ.is_trait && !typ.binding_excluded && !mod_exclude_types.contains(&typ.name))
    {
        if error_type_names.contains(typ.name.as_str()) {
            continue;
        }
        // Capsule types have no #[pyclass] — skip them in the module init.
        if capsule_type_names.contains(typ.name.as_str()) {
            continue;
        }
        if registered.insert(typ.name.clone()) {
            lines.push(format!("    m.add_class::<{}>()?;", typ.name));
        }
    }
    for enum_def in &api.enums {
        if registered.insert(enum_def.name.clone()) {
            lines.push(format!("    m.add_class::<{}>()?;", enum_def.name));
        }
    }

    // These are emitted as #[pyclass(unsendable)] structs in mod.rs and must be registered
    for name in config.opaque_types.keys() {
        if !python_capsule_types.contains(name) && registered.insert(name.clone()) {
            lines.push(format!("    m.add_class::<{}>()?;", name));
        }
    }

    // name (declared via `#[pyclass(name = "<Trait>")]` in mod.rs) still matches the trait so
    for bridge_cfg in &active_trait_bridges {
        if crate::backends::pyo3::trait_bridge::active_bridge_trait(bridge_cfg, api).is_none() {
            continue;
        }
        let trait_name = &bridge_cfg.trait_name;
        if registered.insert(trait_name.clone()) {
            lines.push(format!("    m.add_class::<Py{trait_name}Marker>()?;"));
        }
    }

    for func in &api.functions {
        if mod_exclude_functions.contains(&func.name) {
            continue;
        }
        lines.push(format!("    m.add_function(wrap_pyfunction!({}, m)?)?;", func.name));
    }

    for register_fn in crate::backends::pyo3::trait_bridge::collect_bridge_register_fns(&active_trait_bridges, api) {
        lines.push(format!("    m.add_function(wrap_pyfunction!({register_fn}, m)?)?;"));
    }
    // it under the bare `unregister_*` name via `#[pyo3(name = ...)]`. Without this
    for unregister_fn in crate::backends::pyo3::trait_bridge::collect_bridge_unregister_fns(&active_trait_bridges, api)
    {
        lines.push(format!(
            "    m.add_function(wrap_pyfunction!(_alef_{unregister_fn}, m)?)?;"
        ));
    }
    for clear_fn in crate::backends::pyo3::trait_bridge::collect_bridge_clear_fns(&active_trait_bridges, api) {
        lines.push(format!("    m.add_function(wrap_pyfunction!(_alef_{clear_fn}, m)?)?;"));
    }

    let mut seen_registrations = AHashSet::new();
    for error in &api.errors {
        for reg_line in crate::codegen::error_gen::gen_pyo3_error_registration(error, &mut seen_registrations) {
            lines.push(reg_line);
        }
        if crate::codegen::error_gen::pyo3_error_has_methods(error) {
            let info_struct = crate::codegen::error_gen::pyo3_error_info_struct_name(error);
            let info_fn = crate::codegen::error_gen::pyo3_error_info_fn_name(error);
            lines.push(format!("    m.add_class::<{info_struct}>()?;"));
            lines.push(format!("    m.add_function(wrap_pyfunction!({info_fn}, m)?)?;"));
        }
    }
    lines.extend(crate::codegen::error_gen::gen_pyo3_shared_exception_setup(api));

    lines.push("    Ok(())".to_string());
    lines.push("}".to_string());
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::{gen_async_runtime_init, gen_module_init};
    use crate::core::ir::{ApiSurface, FunctionDef};

    fn make_config() -> crate::core::config::ResolvedCrateConfig {
        let cfg: crate::core::config::NewAlefConfig = toml::from_str(
            r#"
[workspace]
languages = ["python"]
[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]
[crates.python]
module_name = "_test_lib"
"#,
        )
        .unwrap();
        cfg.resolve().unwrap().remove(0)
    }

    /// gen_async_runtime_init produces a valid #[pyfunction] stub.
    #[test]
    fn gen_async_runtime_init_produces_pyfunction() {
        let result = gen_async_runtime_init();
        assert!(result.contains("#[pyfunction]"));
        assert!(result.contains("init_async_runtime"));
    }

    /// gen_module_init with empty API produces a function wrapping Ok(()).
    #[test]
    fn gen_module_init_empty_api_produces_ok() {
        let api = ApiSurface {
            docs_only: Default::default(),
            unresolved_modules: Vec::new(),
            crate_name: "test-lib".to_string(),
            version: "0.1.0".to_string(),
            types: vec![],
            functions: vec![],
            enums: vec![],
            errors: vec![],
            excluded_type_paths: ::std::collections::BTreeMap::new(),
            excluded_trait_names: ::std::collections::HashSet::new(),
            services: vec![],
            handler_contracts: vec![],
            unsupported_public_items: Vec::new(),
        };
        let config = make_config();
        let result = gen_module_init("_test_lib", &api, &config);
        assert!(result.contains("#[pymodule]"));
        assert!(result.contains("Ok(())"));
        assert!(!result.contains("thread_stack_size"));
    }

    #[test]
    fn gen_module_init_keeps_the_default_async_runtime_unmanaged() {
        let api = ApiSurface {
            docs_only: Default::default(),
            unresolved_modules: Vec::new(),
            crate_name: "test-lib".to_string(),
            version: "0.1.0".to_string(),
            types: vec![],
            functions: vec![FunctionDef {
                name: "do_async".to_string(),
                is_async: true,
                ..Default::default()
            }],
            enums: vec![],
            errors: vec![],
            excluded_type_paths: ::std::collections::BTreeMap::new(),
            excluded_trait_names: ::std::collections::HashSet::new(),
            services: vec![],
            handler_contracts: vec![],
            unsupported_public_items: Vec::new(),
        };
        let config = make_config();
        let result = gen_module_init("_test_lib", &api, &config);
        assert!(!result.contains("register_exit_hook(m.py())?"));
        assert!(!result.contains("shutdown_async_runtime"));
        assert!(result.contains("init_async_runtime"));
    }

    #[test]
    fn gen_module_init_registers_the_managed_runtime_exit_hook() {
        let api = ApiSurface {
            crate_name: "test-lib".to_string(),
            version: "0.1.0".to_string(),
            functions: vec![FunctionDef {
                name: "do_async".to_string(),
                is_async: true,
                ..Default::default()
            }],
            ..Default::default()
        };
        let cfg: crate::core::config::NewAlefConfig = toml::from_str(
            r#"
[workspace]
languages = ["python"]
[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]
[crates.python]
module_name = "_test_lib"
async_runtime = "managed"
"#,
        )
        .unwrap();
        let config = cfg.resolve().unwrap().remove(0);

        let result = gen_module_init("_test_lib", &api, &config);

        assert!(
            result.contains("shutdown_async_runtime"),
            "the managed runtime must expose its shutdown:\n{result}"
        );
        assert!(
            result.contains("alef_async_runtime::register_exit_hook(m.py())?"),
            "the managed runtime must register its private exit hook:\n{result}"
        );
        assert!(
            !result.contains("let __shutdown") && !result.contains("call_method1(\"register\""),
            "the public idle-only shutdown must not run as an exit hook:\n{result}"
        );
    }
}
