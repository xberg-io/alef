use crate::core::ir::MethodDef;
use heck::ToPascalCase;

use super::methods::{bridge_method_params_sig, bridge_method_return_sig, emit_trait_bridge_method_with_receiver};
use crate::backends::dart::trait_methods::{is_bridged_method, is_optional_callback_method, is_static_trait_method};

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
    pub(super) excluded_type_paths: &'a std::collections::BTreeMap<String, String>,
    pub(super) lifetime_type_names: &'a std::collections::HashSet<String>,
}

/// Emit one default delegate per Rust-defaulted optional callback method.
///
/// The delegate implements the Rust trait by forwarding every other own method
/// back through the bridge, so when the bridge's callback is absent, calling the
/// delegate's defaulted method runs the trait's genuine Rust default body.
///
/// For a required `&mut self` or owned `self` method the delegate cannot call the
/// wrapper's trait impl (it only holds `&Wrapper`), so it reuses the callback
/// dispatch body with `self.0` as receiver. That keeps the generated delegate
/// compilable without fabricating a mutable or owned wrapper.
pub(super) fn emit_default_delegates(out: &mut String, context: &DefaultDelegateContext<'_, '_>) {
    for defaulted in context
        .own_methods
        .iter()
        .filter(|method| is_optional_callback_method(method))
    {
        let mut methods_block = String::new();
        for method in context
            .own_methods
            .iter()
            .filter(|method| method.name != defaulted.name)
        {
            if is_bridged_method(method) {
                if crate::backends::dart::trait_methods::has_shared_receiver(method) {
                    emit_forwarded_ref_method(&mut methods_block, method, context);
                } else {
                    emit_trait_bridge_method_with_receiver(
                        &mut methods_block,
                        method,
                        context.callbacks_struct_name,
                        context.source_crate_name,
                        context.type_paths,
                        context.excluded_type_paths,
                        context.lifetime_type_names,
                        "self.0",
                    );
                }
            } else if is_static_trait_method(method) && !method.has_default_impl {
                emit_delegate_static_forward(&mut methods_block, method, context);
            }
        }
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
                methods => methods_block.as_str(),
            },
        ));
        out.push('\n');
    }
}

fn emit_forwarded_ref_method(out: &mut String, method: &MethodDef, context: &DefaultDelegateContext<'_, '_>) {
    let params = bridge_method_params_sig(
        method,
        context.source_crate_name,
        context.type_paths,
        context.lifetime_type_names,
    );
    let ret = bridge_method_return_sig(method, context.source_crate_name, context.type_paths);
    let args = std::iter::once("self.0".to_string())
        .chain(method.params.iter().map(|p| p.name.clone()))
        .collect::<Vec<_>>()
        .join(", ");
    let await_suffix = if method.is_async { ".await" } else { "" };
    let async_kw = if method.is_async { "async " } else { "" };
    use std::fmt::Write as _;
    let _ = writeln!(
        out,
        "    {async_kw}fn {name}({params}) -> {ret} {{\n        {trait_path}::{name}({args}){await_suffix}\n    }}",
        name = method.name,
        trait_path = context.trait_path,
    );
}

fn emit_delegate_static_forward(out: &mut String, method: &MethodDef, context: &DefaultDelegateContext<'_, '_>) {
    let params = bridge_method_params_sig(
        method,
        context.source_crate_name,
        context.type_paths,
        context.lifetime_type_names,
    );
    let ret = bridge_method_return_sig(method, context.source_crate_name, context.type_paths);
    let args = method
        .params
        .iter()
        .map(|p| p.name.clone())
        .collect::<Vec<_>>()
        .join(", ");
    let await_suffix = if method.is_async { ".await" } else { "" };
    let async_kw = if method.is_async { "async " } else { "" };
    use std::fmt::Write as _;
    let _ = writeln!(
        out,
        "    {async_kw}fn {name}({params}) -> {ret} {{\n        <{wrapper} as {trait_path}>::{name}({args}){await_suffix}\n    }}",
        name = method.name,
        wrapper = context.callbacks_struct_name,
        trait_path = context.trait_path,
    );
}
