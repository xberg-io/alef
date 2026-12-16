use crate::core::ir::MethodDef;
use heck::ToPascalCase;

use super::callbacks::is_optional_callback_method;
use super::methods::{bridge_method_params_sig, bridge_method_return_sig};

/// Name of the per-method default delegate type, e.g.
/// `RendererDartCallbacksDefaultCapabilities`.
pub(super) fn default_delegate_name(callbacks_struct_name: &str, method: &MethodDef) -> String {
    format!("{callbacks_struct_name}Default{}", method.name.to_pascal_case())
}

pub(super) struct DefaultDelegateContext<'a, 'm> {
    pub(super) own_methods: &'a [&'m MethodDef],
    pub(super) callbacks_struct_name: &'a str,
    pub(super) trait_path: &'a str,
    pub(super) has_async_methods: bool,
    pub(super) super_trait_path: Option<&'a str>,
    pub(super) source_crate_name: &'a str,
    pub(super) type_paths: &'a std::collections::HashMap<String, String>,
    pub(super) lifetime_type_names: &'a std::collections::HashSet<String>,
}

/// Emit one default delegate per Rust-defaulted optional callback method.
///
/// The delegate implements the Rust trait by forwarding every other own method
/// back through the bridge, so when the bridge's callback is absent, calling the
/// delegate's defaulted method runs the trait's genuine Rust default body.
pub(super) fn emit_default_delegates(out: &mut String, context: &DefaultDelegateContext<'_, '_>) {
    for defaulted in context
        .own_methods
        .iter()
        .filter(|method| is_optional_callback_method(method))
    {
        let methods: Vec<minijinja::Value> = context
            .own_methods
            .iter()
            .filter(|method| method.name != defaulted.name)
            .map(|method| {
                forward_method_context(
                    method,
                    context.trait_path,
                    context.source_crate_name,
                    context.type_paths,
                    context.lifetime_type_names,
                )
            })
            .collect();
        let delegate_name = default_delegate_name(context.callbacks_struct_name, defaulted);
        out.push_str(&crate::backends::dart::template_env::render(
            "rust_trait_default_delegate.rs.jinja",
            crate::alef_context! {
                delegate_name => delegate_name.as_str(),
                wrapper_name => context.callbacks_struct_name,
                method_name => defaulted.name.as_str(),
                trait_path => context.trait_path,
                has_async_methods => context.has_async_methods,
                super_trait_path => context.super_trait_path,
                source_crate => context.source_crate_name,
                methods => methods,
            },
        ));
        out.push('\n');
    }
}

fn forward_method_context(
    method: &MethodDef,
    trait_path: &str,
    source_crate_name: &str,
    type_paths: &std::collections::HashMap<String, String>,
    lifetime_type_names: &std::collections::HashSet<String>,
) -> minijinja::Value {
    let params = bridge_method_params_sig(method, source_crate_name, type_paths, lifetime_type_names);
    let ret = bridge_method_return_sig(method, source_crate_name, type_paths);
    let args = std::iter::once("self.0".to_string())
        .chain(method.params.iter().map(|p| p.name.clone()))
        .collect::<Vec<_>>()
        .join(", ");
    let await_suffix = if method.is_async { ".await" } else { "" };
    let forward_call = format!("{trait_path}::{}({args}){await_suffix}", method.name);
    crate::alef_context! {
        async_kw => if method.is_async { "async " } else { "" },
        name => method.name.as_str(),
        params => params.as_str(),
        ret => ret.as_str(),
        forward_call => forward_call.as_str(),
    }
}
