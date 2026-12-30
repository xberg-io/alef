use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::ApiSurface;

pub(super) fn enabled(config: &ResolvedCrateConfig) -> bool {
    config
        .python
        .as_ref()
        .and_then(|python| python.async_runtime.as_deref())
        == Some("managed")
}

pub(crate) fn has_async(api: &ApiSurface) -> bool {
    api.functions
        .iter()
        .any(|function| function.is_async && !function.sanitized && !function.binding_excluded)
        || api.types.iter().any(|ty| {
            !ty.binding_excluded
                && ty
                    .methods
                    .iter()
                    .any(|method| method.is_async && !method.sanitized && !method.binding_excluded)
        })
        || api.enums.iter().any(|item| {
            !item.binding_excluded
                && item
                    .methods
                    .iter()
                    .any(|method| method.is_async && !method.sanitized && !method.binding_excluded)
        })
        || api
            .services
            .iter()
            .any(|service| service.entrypoints.iter().any(|entry| entry.is_async))
}

/// Route the binding's async calls through the runtime the crate is configured for.
pub(super) fn apply(content: &mut String, config: &ResolvedCrateConfig) {
    if enabled(config) {
        *content = rewrite(std::mem::take(content));
    } else {
        *content = content
            .replace(
                "pyo3_async_runtimes::tokio::future_into_py(",
                "crate::alef_default_runtime::future_into_py(",
            )
            .replace(
                "pyo3_async_runtimes::tokio::get_runtime()",
                "crate::alef_default_runtime::get_runtime()?",
            );
    }
}

fn rewrite(content: String) -> String {
    content
        .replace("pyo3_async_runtimes::tokio::", "crate::alef_async_runtime::")
        .replace(
            "crate::alef_async_runtime::get_runtime()",
            "crate::alef_async_runtime::get_runtime_checked()?",
        )
        .replace(
            "tokio::task::spawn_blocking(",
            "crate::alef_async_runtime::spawn_blocking(",
        )
}

/// The module that owns the runtime, appended to `lib.rs`.
pub(super) fn support(config: &ResolvedCrateConfig) -> String {
    let template = if enabled(config) {
        "managed_runtime.rs.jinja"
    } else {
        "default_runtime.rs.jinja"
    };
    crate::backends::pyo3::template_env::render(template, crate::alef_context! {})
}
