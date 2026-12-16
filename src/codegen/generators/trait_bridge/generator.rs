use crate::core::ir::MethodDef;

use super::{
    TraitBridgeSpec, gen_bridge_clear_fn, gen_bridge_debug_impl, gen_bridge_plugin_impl, gen_bridge_registration_fn,
    gen_bridge_trait_impl, gen_bridge_unregistration_fn, gen_bridge_wrapper_struct,
};

pub trait TraitBridgeGenerator {
    /// Return an error when this generator cannot safely implement a host callback bridge.
    fn disabled_error(&self) -> Option<&'static str> {
        None
    }

    /// The type of the wrapped foreign object (e.g., `"Py<PyAny>"`, `"ThreadsafeFunction"`).
    fn foreign_object_type(&self) -> &str;

    /// Additional `use` imports needed for the bridge code.
    fn bridge_imports(&self) -> Vec<String>;

    /// Generate the body of a synchronous method bridge.
    ///
    /// The returned string is inserted inside the trait impl method. It should
    /// call through to the foreign object and convert the result.
    fn gen_sync_method_body(&self, method: &MethodDef, spec: &TraitBridgeSpec) -> String;

    /// Generate the body of an async method bridge.
    ///
    /// The returned string is the body of a `Box::pin(async move { ... })` block.
    fn gen_async_method_body(&self, method: &MethodDef, spec: &TraitBridgeSpec) -> String;

    /// Generate the constructor body that validates and wraps the foreign object.
    ///
    /// Should check that the foreign object provides all required methods and
    /// return `Self { ... }` on success.
    fn gen_constructor(&self, spec: &TraitBridgeSpec) -> String;

    /// Generate the complete registration function including attributes, signature, and body.
    ///
    /// Each backend needs different function signatures (PyO3 takes `py: Python`,
    /// NAPI takes `#[napi]` with JS params, FFI takes `extern "C"` with raw pointers),
    /// so the generator owns the full function.
    fn gen_registration_fn(&self, spec: &TraitBridgeSpec) -> String;

    /// Generate an unregistration function for the bridge.
    ///
    /// Default implementation returns an empty string — backends opt in by
    /// emitting a function whose name is `spec.bridge_config.unregister_fn`
    /// (when set) and whose body calls into the host crate's
    /// `unregister_*(name)` plugin entry point.
    fn gen_unregistration_fn(&self, _spec: &TraitBridgeSpec) -> String {
        String::new()
    }

    /// Generate a clear-all-plugins function for the bridge.
    ///
    /// Default implementation returns an empty string — backends opt in by
    /// emitting a function whose name is `spec.bridge_config.clear_fn`
    /// (when set) and whose body calls into the host crate's `clear_*()`
    /// plugin entry point. Typically used in test teardown.
    fn gen_clear_fn(&self, _spec: &TraitBridgeSpec) -> String {
        String::new()
    }

    /// Whether the `#[async_trait]` macro should require `Send` on its futures.
    ///
    /// Returns `true` (default) for most targets. WASM is single-threaded so its
    /// trait bounds don't include `Send`; implementors should return `false` there.
    fn async_trait_is_send(&self) -> bool {
        true
    }

    /// Presence-check expression for a Rust-defaulted trait method.
    ///
    /// Return `Some(expr)` — a Rust expression, valid inside the bridge's trait-impl
    /// methods, evaluating to `true` when the wrapped foreign object provides
    /// `method` — to opt the method in to defaulted-method forwarding: the bridge
    /// then calls the host implementation when the host defines the method and
    /// falls back to the trait's genuine Rust default body (via a per-method
    /// delegate) otherwise.
    ///
    /// The default `None` keeps the prior behavior: the method is omitted from the
    /// bridge impl and the Rust default always runs, ignoring host implementations.
    fn gen_method_presence_check(&self, _method: &MethodDef, _spec: &TraitBridgeSpec) -> Option<String> {
        None
    }

    /// Whether this generator's emitted bridge trait impl calls the host for a
    /// Rust-defaulted method that [`Self::gen_method_presence_check`] does not opt in
    /// (a non-forwardable shape such as `&mut self` or a borrowed return).
    ///
    /// When `true`, default delegates route `self.*` calls to that method back through
    /// the bridge so host overrides are observed, matching direct calls. Delegates hold
    /// `&'a Wrapper` and can only forward `&self` methods; `&mut self` methods cannot be
    /// reborrowed mutably and keep the trait's Rust default body. The default `false`
    /// preserves omitting non-forwarded defaulted methods from the bridge impl and
    /// delegates.
    fn bridge_impl_implements_unforwarded_defaulted_method(
        &self,
        _method: &MethodDef,
        _spec: &TraitBridgeSpec,
    ) -> bool {
        false
    }

    /// Whether this backend's emitted body for `method` exits via `return` rather than
    /// evaluating to its value.
    ///
    /// Only consulted for a borrowed-slice (`-> &[&str]`) return, whose conversion in
    /// `trait_impl` consumes the body as a value and so must capture a `return`-shaped body
    /// first. Declared by the backend rather than sniffed out of the emitted text: `return`
    /// also occurs in emitted comments and log strings.
    fn borrowed_slice_body_uses_return(&self, _method: &MethodDef) -> bool {
        false
    }

    /// The *absence* spelling of [`Self::gen_method_presence_check`], used as the
    /// defaulted-method guard condition.
    ///
    /// Defaults to negating the presence expression. Override when the negation
    /// clippy accepts is not `!(presence)` — an `Option::is_some()` presence check
    /// must negate to `is_none()`, since `!x.is_some()` is denied by
    /// `clippy::nonminimal_bool` and generated crates are built with `-D warnings`.
    fn gen_method_absence_check(&self, method: &MethodDef, spec: &TraitBridgeSpec) -> Option<String> {
        self.gen_method_presence_check(method, spec)
            .map(|presence| format!("!({presence})"))
    }

    /// Whether this generator must still forward a Rust-defaulted method listed in
    /// `ffi_skip_methods`. The default keeps the FFI vtable skip contract; a host
    /// alias that explicitly projects the method back into its bridge opts in.
    fn forwards_ffi_skipped_defaulted_method(&self, _method: &MethodDef) -> bool {
        false
    }

    /// Presence-check expression for a `Plugin` lifecycle method (`initialize`,
    /// `shutdown`) synthesized by the super-trait impl.
    ///
    /// Return `Some(expr)` to make the bridge treat a host object that doesn't
    /// define the method as a no-op (`Ok(())`) instead of failing at
    /// registration/unregistration. The default `None` keeps the prior behavior
    /// (the generated body decides, typically erroring on a missing method).
    fn gen_lifecycle_presence_check(&self, _method: &MethodDef, _spec: &TraitBridgeSpec) -> Option<String> {
        None
    }

    /// Whether the configured plugin super-trait declares `version` as fallible.
    ///
    /// The shared plugin implementation historically assumed `fn version() ->
    /// String`. Backends that can inspect the configured super-trait must opt in
    /// when its extracted signature is `Result<String, E>` so generated code
    /// preserves the source trait contract and propagates host failures.
    fn plugin_version_is_fallible(&self) -> bool {
        false
    }

    /// Extra fields on the wrapper struct, as `(name, rust_type)` pairs.
    ///
    /// Backends whose foreign objects cannot be probed safely at call time
    /// (thread-affine values like Ruby `Value`s or JS objects behind an env)
    /// cache method-presence flags here at construction; their
    /// `gen_constructor` must initialize every declared field.
    fn extra_bridge_fields(&self, _spec: &TraitBridgeSpec) -> Vec<(String, String)> {
        Vec::new()
    }
}

pub(super) fn disabled_code(generator: &dyn TraitBridgeGenerator) -> Option<String> {
    generator
        .disabled_error()
        .map(|message| format!("compile_error!({message:?});"))
}

pub struct BridgeOutput {
    /// Import paths (e.g., `"std::sync::Arc"`) — callers should add via `builder.add_import()`.
    pub imports: Vec<String>,
    /// The generated code (struct, impls, registration fn).
    pub code: String,
}

/// Generate the complete trait bridge code block: struct, impls, and
/// optionally a registration function.
///
/// Returns [`BridgeOutput`] with imports separated from code so callers can
/// route imports through `builder.add_import()` (which deduplicates).
pub fn gen_bridge_all(spec: &TraitBridgeSpec, generator: &dyn TraitBridgeGenerator) -> BridgeOutput {
    if let Some(code) = disabled_code(generator) {
        return BridgeOutput {
            imports: Vec::new(),
            code,
        };
    }
    let imports = generator.bridge_imports();
    let mut out = String::with_capacity(4096);

    out.push_str(&gen_bridge_wrapper_struct(spec, generator));
    out.push_str("\n\n");

    out.push_str(&gen_bridge_debug_impl(spec));
    out.push_str("\n\n");

    out.push_str(&generator.gen_constructor(spec));
    out.push_str("\n\n");

    if let Some(plugin_impl) = gen_bridge_plugin_impl(spec, generator) {
        out.push_str(&plugin_impl);
        out.push_str("\n\n");
    }

    out.push_str(&gen_bridge_trait_impl(spec, generator));

    let delegates = super::gen_bridge_default_delegates(spec, generator);
    if !delegates.is_empty() {
        out.push_str("\n\n");
        out.push_str(&delegates);
    }

    if let Some(reg_fn_code) = gen_bridge_registration_fn(spec, generator) {
        out.push_str("\n\n");
        out.push_str(&reg_fn_code);
    }

    if let Some(unreg_fn_code) = gen_bridge_unregistration_fn(spec, generator) {
        out.push_str("\n\n");
        out.push_str(&unreg_fn_code);
    }

    if let Some(clear_fn_code) = gen_bridge_clear_fn(spec, generator) {
        out.push_str("\n\n");
        out.push_str(&clear_fn_code);
    }

    BridgeOutput { imports, code: out }
}
