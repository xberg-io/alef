use heck::ToPascalCase;

use super::{TraitBridgeGenerator, TraitBridgeSpec, trait_method_signature};
use crate::core::ir::{MethodDef, ReceiverKind, TypeDef};

/// Name of the per-method default delegate type, e.g.
/// `PyOcrBackendBridgeDefaultProcessDocument`.
pub fn default_delegate_name(spec: &TraitBridgeSpec, method: &MethodDef) -> String {
    default_delegate_name_for_wrapper(&spec.wrapper_name(), method)
}

/// Name of the per-method default delegate type for a wrapper whose generated name
/// does not follow [`TraitBridgeSpec::wrapper_name`] (Swift emits `Swift{Trait}Wrapper`).
pub fn default_delegate_name_for_wrapper(wrapper_name: &str, method: &MethodDef) -> String {
    format!("{wrapper_name}Default{}", method.name.to_pascal_case())
}

/// Whether a Rust-defaulted own trait method has the shape the shared
/// guard-and-delegate machinery can forward: a `&self` receiver and an owned
/// return. `&mut self` receivers and borrowed returns (`returns_ref`) are not
/// delegate-safe, so FFI, Go, and C# must keep them required even though the trait
/// carries a default body.
pub fn is_forwardable_defaulted_method(method: &MethodDef) -> bool {
    method.trait_source.is_none()
        && method.has_default_impl
        && !method.returns_ref
        && matches!(method.receiver, Some(ReceiverKind::Ref))
}

/// Whether every own required method in `methods` takes `&self`, so a default
/// delegate holding `&'a Wrapper` can forward all of them as `Trait::method(self.0)`.
///
/// A required `&mut self`, by-value `self`, or associated function without a receiver
/// cannot be forwarded from the shared borrow the delegate holds. When any such member
/// exists, the trait must not opt into guard-and-delegate forwarding at all.
pub fn methods_support_default_delegates<'a>(methods: impl IntoIterator<Item = &'a MethodDef>) -> bool {
    methods
        .into_iter()
        .filter(|method| method.trait_source.is_none() && !method.has_default_impl)
        .all(|method| matches!(method.receiver, Some(ReceiverKind::Ref)))
}

/// Trait-level companion to [`methods_support_default_delegates`].
pub fn trait_supports_default_delegates(trait_def: &TypeDef) -> bool {
    methods_support_default_delegates(trait_def.methods.iter())
}

/// Whether `method` can use the shared guard-and-delegate path for `trait_def`:
/// the trait must be delegate-capable and the method itself must be `&self` with an
/// owned return.
pub fn is_delegate_forwardable_defaulted_method(trait_def: &TypeDef, method: &MethodDef) -> bool {
    trait_supports_default_delegates(trait_def) && is_forwardable_defaulted_method(method)
}

/// The Rust-defaulted own methods this bridge forwards to the host: the generator
/// opted the method in via [`TraitBridgeGenerator::gen_method_presence_check`] and
/// the method's shape supports guard-and-delegate emission (`&self` receiver, owned
/// return). Methods excluded here keep the previous behavior — omitted from the
/// bridge impl, so the trait's default body always runs.
pub fn forwarded_defaulted_methods<'a>(
    spec: &TraitBridgeSpec<'a>,
    generator: &dyn TraitBridgeGenerator,
) -> Vec<&'a MethodDef> {
    spec.trait_def
        .methods
        .iter()
        .filter(|m| {
            is_delegate_forwardable_defaulted_method(spec.trait_def, m)
                && (!spec.bridge_config.ffi_skip_methods.iter().any(|s| s == &m.name)
                    || generator.forwards_ffi_skipped_defaulted_method(m))
                && generator.gen_method_presence_check(m, spec).is_some()
        })
        .collect()
}

fn guarded_defaulted_methods<'a>(
    spec: &TraitBridgeSpec<'a>,
    generator: &dyn TraitBridgeGenerator,
) -> Vec<&'a MethodDef> {
    forwarded_defaulted_methods(spec, generator)
        .into_iter()
        .filter(|method| generator.gen_method_absence_check(method, spec).is_some())
        .collect()
}

/// Generate the per-method default delegates for every forwarded defaulted method.
///
/// For a defaulted method `x`, `WrapperDefaultX` implements the trait by forwarding
/// every own method EXCEPT `x` back through the bridge — so when the bridge falls
/// back to `WrapperDefaultX(self).x(...)`, the trait's genuine Rust default body for
/// `x` runs, and any `self.*` call inside that body still reaches host overrides.
/// The `Plugin` super-trait (when configured) is forwarded for the same reason.
///
/// Returns an empty string when the generator forwards no defaulted methods.
pub fn gen_bridge_default_delegates(spec: &TraitBridgeSpec, generator: &dyn TraitBridgeGenerator) -> String {
    gen_bridge_default_delegates_for_wrapper(spec, generator, &spec.wrapper_name())
}

/// Like [`gen_bridge_default_delegates`] but for a backend whose emitted wrapper has a
/// custom name (Swift's inbound wrapper is `Swift{Trait}Wrapper`, not `Swift{Trait}Bridge`).
pub fn gen_bridge_default_delegates_for_wrapper(
    spec: &TraitBridgeSpec,
    generator: &dyn TraitBridgeGenerator,
    wrapper_name: &str,
) -> String {
    if let Some(code) = super::generator::disabled_code(generator) {
        return code;
    }
    let forwarded = forwarded_defaulted_methods(spec, generator);
    let guarded = guarded_defaulted_methods(spec, generator);
    if guarded.is_empty() {
        return String::new();
    }

    let trait_path = spec.trait_path();
    let super_trait_path = spec.bridge_config.super_trait.as_deref().map(|name| {
        if name.contains("::") {
            name.to_string()
        } else {
            format!("{}::{}", spec.core_import, name)
        }
    });
    let error_path = spec.error_path();

    let own_methods: Vec<&MethodDef> = spec
        .trait_def
        .methods
        .iter()
        .filter(|m| {
            m.trait_source.is_none()
                && (!spec.bridge_config.ffi_skip_methods.iter().any(|s| s == &m.name)
                    || generator.forwards_ffi_skipped_defaulted_method(m))
        })
        .collect();
    let renderer = DefaultDelegateRenderer {
        spec,
        generator,
        wrapper_name,
        trait_path,
        super_trait_path,
        error_path,
        own_methods,
        forwarded,
    };

    let mut out = String::with_capacity(2048);
    for (i, defaulted) in guarded.iter().enumerate() {
        if i > 0 {
            out.push_str("\n\n");
        }
        out.push_str(&renderer.render(defaulted));
    }

    out
}

struct DefaultDelegateRenderer<'s, 'd> {
    spec: &'s TraitBridgeSpec<'d>,
    generator: &'s dyn TraitBridgeGenerator,
    wrapper_name: &'s str,
    trait_path: String,
    super_trait_path: Option<String>,
    error_path: String,
    own_methods: Vec<&'d MethodDef>,
    forwarded: Vec<&'d MethodDef>,
}

impl DefaultDelegateRenderer<'_, '_> {
    fn render(&self, defaulted: &MethodDef) -> String {
        // A delegate holds `&'a Wrapper`, so it can only forward `&self` methods.
        // Required methods are guaranteed to be `&self` because guarded is non-empty
        // only when trait_supports_default_delegates; include a non-forwardable
        // defaulted method only when the backend's bridge impl implements it directly
        // (FFI requires those vtable slots and emits host calls). `&mut self` methods
        // cannot be reborrowed mutably from the shared wrapper ref, so they keep the
        // trait's Rust default body.
        let bridge_emitted: Vec<&&MethodDef> = self
            .own_methods
            .iter()
            .filter(|m| {
                m.name != defaulted.name
                    && matches!(m.receiver, Some(ReceiverKind::Ref))
                    && (!m.has_default_impl
                        || self.forwarded.iter().any(|f| f.name == m.name)
                        || self
                            .generator
                            .bridge_impl_implements_unforwarded_defaulted_method(m, self.spec))
            })
            .collect();

        let trait_path = &self.trait_path;
        let methods: Vec<minijinja::Value> = bridge_emitted
            .iter()
            .map(|m| {
                let sig = trait_method_signature(m, self.spec);
                let args = if sig.arg_names.is_empty() {
                    "self.0".to_string()
                } else {
                    format!("self.0, {}", sig.arg_names)
                };
                let await_suffix = if m.is_async { ".await" } else { "" };
                crate::alef_context! {
                    async_kw => sig.async_kw,
                    name => &m.name,
                    all_params => sig.all_params,
                    ret => sig.ret,
                    forward_call => format!("{trait_path}::{}({args}){await_suffix}", m.name),
                }
            })
            .collect();

        let has_async_methods = bridge_emitted.iter().any(|m| m.is_async);

        crate::codegen::template_env::render(
            "generators/trait_bridge/default_delegate.jinja",
            crate::alef_context! {
                delegate_name => default_delegate_name_for_wrapper(self.wrapper_name, defaulted),
                method_name => &defaulted.name,
                wrapper_name => self.wrapper_name,
                trait_path => &self.trait_path,
                super_trait_path => self.super_trait_path.as_deref(),
                error_path => &self.error_path,
                has_async_methods => has_async_methods,
                async_trait_is_send => self.generator.async_trait_is_send(),
                methods => methods,
            },
        )
    }
}
