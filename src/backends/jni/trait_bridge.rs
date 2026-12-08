//! Plugin trait-bridge generation for the JNI backend.
//!
//! Kotlin-Android registration passes a generated `<Trait>JniDispatcher` (which
//! wraps the user's `I<Trait>` — the interface methods are `suspend`, so they
//! cannot be invoked over raw JNI). The generated Rust bridge holds a global
//! reference to that dispatcher and routes every trait method call through its
//! `dispatch(method, argsJson)` entry point as JSON, with bytes crossing as
//! base64 (the backend's existing convention). Built on the shared
//! [`TraitBridgeGenerator`] infrastructure, so Rust-defaulted methods and the
//! `Plugin` lifecycle hooks get presence-guarded forwarding with the Rust
//! default as fallback.

use std::collections::{HashMap, HashSet};

use crate::backends::jni::template_env;
use crate::codegen::generators::trait_bridge::{
    BridgeOutput, TraitBridgeGenerator, TraitBridgeSpec, format_type_ref, gen_bridge_all,
};
use crate::core::config::TraitBridgeConfig;
use crate::core::ir::{ApiSurface, MethodDef, TypeDef, TypeRef};

pub struct JniBridgeGenerator {
    /// Fully-qualified JNI symbol for the registration shim
    /// (e.g. `Java_dev_sample_1crate_DemoBridge_nativeRegisterTextBackend`).
    pub register_symbol: String,
    /// Rust-defaulted trait methods the bridge forwards to the host when the
    /// dispatcher reports them implemented. Methods absent here keep the trait's
    /// Rust default unconditionally.
    pub forwardable_defaulted: HashSet<String>,
    /// Map of type name → fully-qualified Rust path for return-type deserialization.
    pub type_paths: HashMap<String, String>,
    /// Opaque core types: a `&mut` parameter of one of these is mutated through the
    /// host's live handle, so it must not be treated as a JSON write-back DTO.
    pub opaque_type_names: HashSet<String>,
}

impl JniBridgeGenerator {
    /// serde_json expression for one dispatched argument.
    fn arg_expr(param: &crate::core::ir::ParamDef) -> String {
        match (&param.ty, param.is_ref) {
            (TypeRef::Bytes, _) => format!(
                "base64::Engine::encode(&base64::engine::general_purpose::STANDARD, {})",
                param.name
            ),
            (TypeRef::Path, _) => format!("{}.to_string_lossy()", param.name),
            _ => param.name.clone(),
        }
    }

    fn method_body(&self, method: &MethodDef, spec: &TraitBridgeSpec, async_dispatch: bool) -> String {
        let name = &method.name;
        let has_error = method.error_type.is_some();
        let is_unit = matches!(method.return_type, TypeRef::Unit);
        let writeback =
            crate::codegen::generators::trait_bridge::writeback_param(method, &self.opaque_type_names).map(|p| {
                crate::alef_context! {
                    param => &p.name,
                    core_ty => format_type_ref(&p.ty, &self.type_paths),
                }
            });
        let dispatch_call = if async_dispatch {
            format!("self.__alef_dispatch_async(\"{name}\", &args_json).await")
        } else {
            format!("self.__alef_dispatch(\"{name}\", &args_json)")
        };

        let args: Vec<minijinja::Value> = method
            .params
            .iter()
            .map(|p| {
                crate::alef_context! {
                    name => &p.name,
                    expr => Self::arg_expr(p),
                }
            })
            .collect();

        let dispatch_error_message =
            format!("format!(\"Plugin '{{}}' method '{name}' failed: {{}}\", self.cached_name, e)");
        let dispatch_error_expr = spec.make_error_with_source(&dispatch_error_message, "e.into_host_source()");
        let parse_error_expr = spec.make_error(&format!(
            "format!(\"Plugin '{{}}' method '{name}' returned invalid JSON: {{}}\", self.cached_name, e)"
        ));
        let host_error_expr = spec.make_error(&format!(
            "format!(\"Plugin '{{}}' method '{name}' failed: {{}}\", self.cached_name, e)"
        ));
        let deser_error_expr = spec.make_error(&format!(
            "format!(\"Plugin '{{}}' method '{name}' returned a value that does not match the expected return type: {{}}\", self.cached_name, e)"
        ));

        template_env::render(
            "trait_bridge_method_body.rs.jinja",
            crate::alef_context! {
                method_name => name,
                wrapper => spec.wrapper_name(),
                args => args,
                dispatch_call => dispatch_call,
                has_error => has_error,
                is_unit => is_unit,
                writeback => writeback,
                return_ty => format_type_ref(&method.return_type, &self.type_paths),
                dispatch_error_expr => dispatch_error_expr,
                parse_error_expr => parse_error_expr,
                host_error_expr => host_error_expr,
                deser_error_expr => deser_error_expr,
            },
        )
    }
}

impl TraitBridgeGenerator for JniBridgeGenerator {
    fn foreign_object_type(&self) -> &str {
        "jni::refs::Global<jni::objects::JObject<'static>>"
    }

    fn bridge_imports(&self) -> Vec<String> {
        Vec::new()
    }

    fn gen_method_presence_check(&self, method: &MethodDef, _spec: &TraitBridgeSpec) -> Option<String> {
        self.forwardable_defaulted
            .contains(&method.name)
            .then(|| format!("self.implemented_methods.contains(\"{}\")", method.name))
    }

    fn gen_lifecycle_presence_check(&self, method: &MethodDef, _spec: &TraitBridgeSpec) -> Option<String> {
        Some(format!("self.implemented_methods.contains(\"{}\")", method.name))
    }

    fn extra_bridge_fields(&self, _spec: &TraitBridgeSpec) -> Vec<(String, String)> {
        vec![
            ("jvm".to_string(), "jni::JavaVM".to_string()),
            (
                "implemented_methods".to_string(),
                "std::collections::HashSet<String>".to_string(),
            ),
        ]
    }

    fn gen_sync_method_body(&self, method: &MethodDef, spec: &TraitBridgeSpec) -> String {
        self.method_body(method, spec, false)
    }

    fn gen_async_method_body(&self, method: &MethodDef, spec: &TraitBridgeSpec) -> String {
        self.method_body(method, spec, true)
    }

    fn gen_constructor(&self, spec: &TraitBridgeSpec) -> String {
        template_env::render(
            "trait_bridge_constructor.rs.jinja",
            crate::alef_context! {
                wrapper_name => spec.wrapper_name(),
                trait_name => &spec.trait_def.name,
                has_super_trait => spec.bridge_config.super_trait.is_some(),
                preserve_exceptions => spec.error_constructor.contains("{source}"),
            },
        )
    }

    fn gen_registration_fn(&self, spec: &TraitBridgeSpec) -> String {
        let register_fn = spec.bridge_config.register_fn.as_deref().unwrap_or_default();
        let register_extra_args = spec.bridge_config.register_extra_args.as_deref().unwrap_or_default();
        template_env::render(
            "trait_bridge_register_shim.rs.jinja",
            crate::alef_context! {
                symbol => &self.register_symbol,
                wrapper_name => spec.wrapper_name(),
                trait_name => &spec.trait_def.name,
                trait_path => spec.trait_path(),
                has_super_trait => spec.bridge_config.super_trait.is_some(),
                register_call => format!("{}::{}", spec.core_import, register_fn),
                register_extra_args => register_extra_args,
                preserve_exceptions => spec.error_constructor.contains("{source}"),
            },
        )
    }
}

/// The core error type name and constructor expression the generated bridge uses to report
/// dispatch/deserialization failures.
///
/// Grouped only to keep [`gen_plugin_trait_bridge`]'s parameter list short -- the two always
/// travel together, both sourced from the consumer's configured core error type. ~keep
pub struct BridgeErrorBinding<'a> {
    pub error_type: &'a str,
    pub error_constructor: &'a str,
}

/// Generate the full plugin bridge (wrapper struct, trait impl, default
/// delegates, registration shim) for one configured trait bridge.
pub fn gen_plugin_trait_bridge(
    trait_def: &TypeDef,
    bridge_cfg: &TraitBridgeConfig,
    register_symbol: &str,
    core_import: &str,
    error_binding: BridgeErrorBinding<'_>,
    api: &ApiSurface,
) -> BridgeOutput {
    let BridgeErrorBinding {
        error_type,
        error_constructor,
    } = error_binding;
    let type_paths: HashMap<String, String> = api
        .types
        .iter()
        .map(|t| (t.name.clone(), t.rust_path.replace('-', "_")))
        .chain(
            api.enums
                .iter()
                .map(|e| (e.name.clone(), e.rust_path.replace('-', "_"))),
        )
        .chain(
            api.excluded_type_paths
                .iter()
                .map(|(name, path)| (name.clone(), path.replace('-', "_"))),
        )
        .collect();

    let forwardable_defaulted =
        crate::codegen::generators::trait_bridge::forwardable_defaulted_method_names(trait_def, api);

    let generator = JniBridgeGenerator {
        register_symbol: register_symbol.to_string(),
        forwardable_defaulted,
        type_paths: type_paths.clone(),
        opaque_type_names: api
            .types
            .iter()
            .filter(|t| t.is_opaque)
            .map(|t| t.name.clone())
            .collect(),
    };

    let lifetime_type_names: HashSet<String> = api
        .types
        .iter()
        .filter(|t| t.has_lifetime_params)
        .map(|t| t.name.clone())
        .collect();

    let spec = TraitBridgeSpec {
        trait_def,
        bridge_config: bridge_cfg,
        core_import,
        wrapper_prefix: "Jni",
        type_paths,
        lifetime_type_names,
        error_type: error_type.to_string(),
        error_constructor: error_constructor.to_string(),
    };

    gen_bridge_all(&spec, &generator)
}

#[cfg(test)]
mod writeback_and_dispatch_tests {
    use super::*;
    use crate::core::ir::{ParamDef, ReceiverKind};

    fn document_type() -> TypeDef {
        TypeDef {
            name: "Document".to_string(),
            rust_path: "my_lib::Document".to_string(),
            ..Default::default()
        }
    }

    fn post_processor_trait(is_mut: bool, is_async: bool) -> TypeDef {
        TypeDef {
            name: "PostProcessor".to_string(),
            rust_path: "my_lib::PostProcessor".to_string(),
            is_trait: true,
            methods: vec![MethodDef {
                name: "process".to_string(),
                params: vec![ParamDef {
                    name: "document".to_string(),
                    ty: TypeRef::Named("Document".to_string()),
                    is_ref: true,
                    is_mut,
                    ..Default::default()
                }],
                return_type: TypeRef::Unit,
                is_async,
                receiver: Some(ReceiverKind::Ref),
                error_type: Some("my_lib::Error".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    fn generate(trait_def: &TypeDef) -> String {
        generate_with_error_constructor(trait_def, "my_lib::Error::from({msg})")
    }

    fn generate_with_error_constructor(trait_def: &TypeDef, error_constructor: &str) -> String {
        let mut api = ApiSurface {
            crate_name: "my-lib".to_string(),
            ..Default::default()
        };
        api.types.push(trait_def.clone());
        api.types.push(document_type());
        let bridge_cfg = TraitBridgeConfig {
            trait_name: trait_def.name.clone(),
            ..Default::default()
        };
        gen_plugin_trait_bridge(
            trait_def,
            &bridge_cfg,
            "Java_dev_sample_Bridge_nativeRegisterPostProcessor",
            "my_lib",
            BridgeErrorBinding {
                error_type: "my_lib::Error",
                error_constructor,
            },
            &api,
        )
        .code
    }

    /// The `__alef_dispatch_async` helper, stopping before the sync `__alef_dispatch` helper that
    /// follows it.
    fn async_dispatch_helper(code: &str) -> &str {
        let start = code
            .find("async fn __alef_dispatch_async")
            .unwrap_or_else(|| panic!("bridge must define the async dispatch helper:\n{code}"));
        let rest = &code[start..];
        let end = rest.find("fn __alef_dispatch(").unwrap_or(rest.len());
        &rest[..end]
    }

    /// The sync `__alef_dispatch` helper and everything after it in the bridge.
    fn sync_dispatch_helper(code: &str) -> &str {
        let start = code
            .find("fn __alef_dispatch(")
            .unwrap_or_else(|| panic!("bridge must define the sync dispatch helper:\n{code}"));
        &code[start..]
    }

    /// The body of the `attach_current_thread` closure inside the async dispatch helper.
    fn attach_closure(helper: &str) -> &str {
        let start = helper
            .find("attach_current_thread(|env|")
            .unwrap_or_else(|| panic!("async dispatch must attach the JVM:\n{helper}"));
        let tail = &helper[start..];
        let end = tail
            .find("\n        })")
            .unwrap_or_else(|| panic!("attach closure must close inside spawn_blocking:\n{helper}"));
        &tail[..end]
    }

    /// #1049: the Kotlin host receives its own copy of a post-processor document; the reply's
    /// `ok` value must be decoded back into the caller's `&mut` parameter instead of dropped.
    #[test]
    fn mut_dto_param_is_written_back_from_the_reply() {
        let code = generate(&post_processor_trait(true, false));
        assert!(
            code.contains("serde_json::from_value::<my_lib::Document>(__wb)"),
            "bridge must decode the host's updated document:\n{code}"
        );
        assert!(
            code.contains("*document = __wb_value"),
            "bridge must write the reply into the caller's `&mut` param:\n{code}"
        );
    }

    /// #1049: a shared `&Document` parameter is not a write-back and stays unchanged.
    #[test]
    fn shared_dto_param_has_no_writeback() {
        let code = generate(&post_processor_trait(false, false));
        assert!(
            !code.contains("__wb"),
            "shared param must not gain a reply path:\n{code}"
        );
    }

    /// #1052: a suspend method's dispatch must run on the blocking pool, not the async worker.
    #[test]
    fn async_method_dispatches_through_spawn_blocking() {
        let code = generate(&post_processor_trait(true, true));
        assert!(
            code.contains("self.__alef_dispatch_async(\"process\", &args_json).await"),
            "async trait method must await the blocking dispatch:\n{code}"
        );
        assert!(
            code.contains("async fn __alef_dispatch_async"),
            "bridge must expose the blocking dispatch helper:\n{code}"
        );
        assert!(
            code.contains("tokio::task::spawn_blocking(move ||") && code.contains("attach_current_thread(|env|"),
            "dispatch helper must attach the JVM on the blocking pool:\n{code}"
        );
    }

    /// `spawn_blocking` requires a `Send` closure, and a raw `jobject` (`*mut _jobject`) is not
    /// `Send`. The helper must capture the runtime's `Send` id wrapper instead, so the generated
    /// crate does not fail with E0277, and rewrap the id inside the blocking thread's own guard.
    #[test]
    fn async_dispatch_captures_a_send_object_id() {
        let code = generate(&post_processor_trait(false, true));
        let helper = async_dispatch_helper(&code);
        assert!(
            helper.contains("let object = JniSendObjectId::new(self.inner.as_obj());"),
            "async dispatch must capture the Send object id, not a bare raw pointer:\n{helper}"
        );
        assert!(
            !helper.contains("as_raw()"),
            "the raw JNI pointer must not cross into the blocking closure itself:\n{helper}"
        );
        assert!(
            helper.contains("let obj = unsafe { object.to_object(env) };"),
            "the blocking thread must re-wrap the id under its own attach guard:\n{helper}"
        );
        assert!(
            helper.contains("let method_name = method.to_string();"),
            "the owned method name must not shadow the borrowed one the error message uses:\n{helper}"
        );
        assert!(
            include_str!("templates/runtime_helpers.rs.jinja").contains("unsafe impl Send for JniSendObjectId {}"),
            "the runtime helpers must define the `Send` object id wrapper"
        );
    }

    /// The sync dispatch runs on the calling thread, so it needs no `Send` wrapper; it must keep
    /// handing the borrowed global reference to `jni_dispatch_json` directly.
    #[test]
    fn sync_dispatch_uses_the_borrowed_reference_directly() {
        let code = generate(&post_processor_trait(false, false));
        let helper = sync_dispatch_helper(&code);
        assert!(
            helper.contains("jni_dispatch_json(env, self.inner.as_obj(), method, args_json)"),
            "sync dispatch must pass the borrowed reference directly:\n{helper}"
        );
        assert!(
            !helper.contains("spawn_blocking") && !helper.contains("JniSendObjectId"),
            "sync dispatch must not gain a Send wrapper:\n{helper}"
        );
    }

    /// jni's `attach_current_thread` requires the closure's error type to implement
    /// `From<jni::errors::Error>`, and `String` does not. Converting the dispatch error inside
    /// the closure made every generated async dispatch fail with E0277, so the closure must hand
    /// jni's own `Result` back and the conversion happens after the await.
    #[test]
    fn async_dispatch_converts_the_jni_error_after_the_attach_closure() {
        let code = generate(&post_processor_trait(false, true));
        let helper = async_dispatch_helper(&code);
        let closure = attach_closure(helper);

        assert!(
            !closure.contains("map_err"),
            "the attach closure must return jni's error unchanged, because its error type must \
             implement `From<jni::errors::Error>`:\n{code}"
        );
        let after_await = &helper[helper
            .find(".await")
            .expect("async dispatch must await the blocking call")..];
        assert!(
            after_await.contains(".map_err(|e| e.to_string())"),
            "the jni error must be converted to the helper's `String` error after the await:\n{code}"
        );
    }

    /// The preserve-exceptions arm maps into `JniDispatchError` inside the closure, which is only
    /// valid because that type implements `From<jni::errors::Error>`.
    #[test]
    fn async_dispatch_captures_host_exceptions_within_the_jni_error_bound() {
        let code = generate_with_error_constructor(
            &post_processor_trait(false, true),
            "my_lib::Error::new({msg}, {source})",
        );
        let helper = async_dispatch_helper(&code);
        let closure = attach_closure(helper);

        assert!(
            helper.contains("-> std::result::Result<String, JniDispatchError>"),
            "the preserve-exceptions helper must keep its `JniDispatchError` contract:\n{code}"
        );
        assert!(
            closure.contains("JniDispatchError::capture(env, error)"),
            "a host exception must be captured while the thread is still attached:\n{code}"
        );
        assert!(
            include_str!("templates/runtime_helpers.rs.jinja")
                .contains("impl From<jni::errors::Error> for JniDispatchError"),
            "the closure error type in the preserve-exceptions arm must satisfy \
             `attach_current_thread`'s `From<jni::errors::Error>` bound"
        );
    }
}
