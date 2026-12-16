//! PyO3-specific trait bridge code generation.
//!
//! Generates Rust wrapper structs that implement Rust traits by delegating
//! to Python objects via PyO3.

mod bridge_methods;
mod generator;
mod host_aliases;
mod host_params;
mod options_field;
mod registry;
pub(crate) mod scoped_context;
mod visitor_bridge;
mod writeback;

pub use crate::codegen::generators::trait_bridge::find_bridge_param;
pub use bridge_methods::gen_bridge_function;
pub use generator::Pyo3BridgeGenerator;
pub use options_field::gen_bridge_field_function;
pub(crate) use registry::has_registry_wrappers;
pub use registry::{
    collect_bridge_clear_fns, collect_bridge_register_fns, collect_bridge_unregister_fns, trait_bridge_imports,
};

use crate::codegen::generators::trait_bridge::{BridgeOutput, TraitBridgeSpec, gen_bridge_all};
use crate::core::config::TraitBridgeConfig;
use crate::core::ir::{ApiSurface, TypeDef};
use std::collections::{HashMap, HashSet};
use visitor_bridge::{VisitorBridgeInputs, gen_visitor_bridge};

/// Types whose binding DTO round-trips EVERY core field, has no hidden (private/cfg-stripped)
/// fields, and can be defaulted.
///
/// An async callback taking such a type by `&mut` can `mem::take` the caller's value and put the
/// host's answer straight back: nothing is lost by replacing the whole value, so the deep clone
/// into the callback and the field-by-field merge afterwards are both unnecessary. Any type that
/// drops a field at the binding boundary (binding-excluded, serde-skipped, sanitized, cfg-gated,
/// or referencing a type with no pyclass) keeps the clone-and-merge path, because a full
/// replacement would silently reset that field to its default.
fn swap_writeback_types(api: &ApiSurface, pyclass_absent_types: &ahash::AHashSet<String>) -> HashSet<String> {
    let excluded: Vec<String> = pyclass_absent_types.iter().cloned().collect();
    api.types
        .iter()
        .filter(|typ| {
            !typ.is_trait
                && !typ.is_opaque
                && typ.has_default
                && !typ.has_private_fields
                && !typ.has_stripped_cfg_fields
        })
        .filter(|typ| {
            typ.fields.iter().all(|field| {
                !field.binding_excluded
                    && !field.serde_skip
                    && field.cfg.is_none()
                    && (!field.sanitized || field.core_wrapper == crate::core::ir::CoreWrapper::Cow)
                    && !crate::codegen::conversions::field_references_excluded_type(&field.ty, &excluded)
            })
        })
        .map(|typ| typ.name.clone())
        .collect()
}

/// The `exclude_languages` spellings that name this target: the language (`"python"`) and the
/// backend (`"pyo3"`). Both are honoured so a consumer who names either one gets the same answer
/// from every site that asks. ~keep
pub const TARGET_SPELLINGS: [&str; 2] = ["python", "pyo3"];

/// The trait a bridge wraps, when PyO3 emits that bridge at all.
///
/// Every PyO3 site that decides whether a bridge exists — the `#[pyclass]` marker, the emitted
/// bridge struct, the module-init registration, and `Pyo3Backend::trait_bridge_registration_surface`
/// — asks this, so they cannot disagree and leave one pass referring to a symbol another pass
/// never wrote. ~keep
pub fn active_bridge_trait<'a>(bridge: &TraitBridgeConfig, api: &'a ApiSurface) -> Option<&'a TypeDef> {
    crate::codegen::generators::trait_bridge::active_bridge_trait_def(bridge, api, &TARGET_SPELLINGS)
}

/// Whether PyO3 emits this bridge as a *visitor* bridge -- the shape whose callbacks receive a
/// context object and whose Rust side substitutes a default result rather than propagating a host
/// error.
///
/// Shared because the `.pyi` protocol stub has to annotate the context parameter with whatever the
/// visitor bridge actually hands the host, and only this shape has a context parameter at all: a
/// `register_fn` (plugin) bridge marshals its parameters normally, so applying the visitor's
/// fallback annotation there would describe a shape the bridge never produces. ~keep
pub fn is_visitor_bridge(trait_type: &TypeDef, bridge_cfg: &TraitBridgeConfig) -> bool {
    bridge_cfg.type_alias.is_some()
        && bridge_cfg.register_fn.is_none()
        && bridge_cfg.super_trait.is_none()
        && trait_type.methods.iter().all(|m| m.has_default_impl)
}

pub(crate) use visitor_bridge::context_binding_class;

/// Generate the PyO3 trait bridge for `trait_type`.
///
/// This is public API with a semver-locked 7-argument signature as of 0.79.x. It assumes no
/// context type has had its `#[pyclass]` removed by `[crates.python] exclude_types`/
/// `capsule_types` -- the same assumption every call made before that distinction existed.
/// alef's own generation pipeline knows the real answer (via
/// `binding_exclusions::pyclass_absent_type_names`) and calls
/// [`gen_trait_bridge_with_absent_types`] directly instead of this wrapper. ~keep
pub fn gen_trait_bridge(
    trait_type: &TypeDef,
    bridge_cfg: &TraitBridgeConfig,
    core_import: &str,
    error_type: &str,
    error_constructor: &str,
    api: &ApiSurface,
    reexported_types: &[String],
) -> anyhow::Result<BridgeOutput> {
    let core_to_binding_convertible_types = crate::codegen::conversions::core_to_binding_convertible_types(api, &[]);
    gen_trait_bridge_with_absent_types(
        trait_type,
        bridge_cfg,
        core_import,
        error_type,
        error_constructor,
        api,
        reexported_types,
        &ahash::AHashSet::new(),
        &core_to_binding_convertible_types,
    )
}

/// The internal seam carrying `pyclass_absent_types` and the precomputed
/// `core_to_binding_convertible_types` fixpoint -- both come from the caller's generation scope
/// rather than being rebuilt here, so a caller driving many bridges pays for the fixpoint once,
/// not once per bridge. [`gen_trait_bridge`] is the public, semver-locked 7-argument entry point;
/// this is what alef's own generation pipeline calls instead, since it has the real
/// `pyclass_absent_types` answer and already owns the precomputed fixpoint. ~keep
#[allow(clippy::too_many_arguments)]
pub(crate) fn gen_trait_bridge_with_absent_types(
    trait_type: &TypeDef,
    bridge_cfg: &TraitBridgeConfig,
    core_import: &str,
    error_type: &str,
    error_constructor: &str,
    api: &ApiSurface,
    reexported_types: &[String],
    pyclass_absent_types: &ahash::AHashSet<String>,
    core_to_binding_convertible_types: &ahash::AHashSet<String>,
) -> anyhow::Result<BridgeOutput> {
    let mut output = gen_trait_bridge_with_host_aliases(
        trait_type,
        bridge_cfg,
        core_import,
        error_type,
        error_constructor,
        api,
        reexported_types,
        pyclass_absent_types,
        core_to_binding_convertible_types,
        &std::collections::BTreeMap::new(),
        None,
        true,
    )?;
    if !is_visitor_bridge(trait_type, bridge_cfg) {
        let roots: ahash::AHashSet<String> =
            crate::backends::pyo3::gen_bindings::wire_schema::trait_wire_schema_dto_type_names(trait_type, api)
                .into_iter()
                .collect();
        let support = crate::backends::pyo3::gen_bindings::wire_schema::emit_trait_wire_schema_support(api, &roots);
        if !support.is_empty() {
            output.code.push_str("\n\n");
            output.code.push_str(&support);
        }
    }
    Ok(output)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn gen_trait_bridge_with_host_aliases(
    trait_type: &TypeDef,
    bridge_cfg: &TraitBridgeConfig,
    core_import: &str,
    error_type: &str,
    error_constructor: &str,
    api: &ApiSurface,
    reexported_types: &[String],
    pyclass_absent_types: &ahash::AHashSet<String>,
    core_to_binding_convertible_types: &ahash::AHashSet<String>,
    host_aliases: &std::collections::BTreeMap<String, String>,
    scoped_context: Option<&scoped_context::ScopedContextAccessor>,
    wire_schema_enabled: bool,
) -> anyhow::Result<BridgeOutput> {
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

    if is_visitor_bridge(trait_type, bridge_cfg) {
        let trait_path = trait_type.rust_path.replace('-', "_");
        let struct_name = crate::codegen::generators::trait_bridge::bridge_wrapper_name("Py", bridge_cfg);
        let visitor_inputs = VisitorBridgeInputs {
            core_crate: core_import,
            type_paths: &type_paths,
            api,
            pyclass_absent_types,
            core_to_binding_convertible_types,
            scoped_context,
        };
        let code = gen_visitor_bridge(trait_type, bridge_cfg, &struct_name, &trait_path, &visitor_inputs)?;
        Ok(BridgeOutput { imports: vec![], code })
    } else {
        // Python object (the `#[pyclass]`, built via the same `From<core::T>` conversion used for
        let struct_param_types =
            crate::codegen::generators::trait_bridge::native_marshalled_struct_params(trait_type, api);
        let struct_return_types =
            crate::codegen::generators::trait_bridge::native_marshalled_struct_returns(trait_type, api);
        let forwardable_defaulted =
            crate::codegen::generators::trait_bridge::forwardable_defaulted_method_names(trait_type, api);
        let options_dataclass_types =
            crate::backends::pyo3::gen_bindings::options_dataclass_type_names(api, reexported_types);
        let unit_enum_return_types: HashSet<String> = api
            .enums
            .iter()
            .filter(|e| e.variants.iter().all(|v| v.fields.is_empty()))
            .map(|e| e.name.clone())
            .collect();
        let swap_writeback_types = swap_writeback_types(api, pyclass_absent_types);
        let host_param_helpers = host_params::for_bridge(
            trait_type,
            api,
            &crate::codegen::generators::trait_bridge::bridge_wrapper_name("Py", bridge_cfg),
            &struct_param_types,
        );
        let generator = Pyo3BridgeGenerator {
            core_import: core_import.to_string(),
            type_paths: type_paths.clone(),
            error_type: error_type.to_string(),
            struct_param_types,
            opaque_param_types: crate::codegen::generators::trait_bridge::native_marshalled_opaque_params(api)
                .into_iter()
                .filter(|name| !pyclass_absent_types.contains(name))
                .collect(),
            struct_return_types,
            wire_schema_return_types: if wire_schema_enabled {
                crate::backends::pyo3::gen_bindings::wire_schema::trait_wire_schema_dto_type_names(trait_type, api)
            } else {
                HashSet::new()
            },
            forwardable_defaulted,
            options_dataclass_types,
            unit_enum_return_types,
            swap_writeback_types,
            host_param_helpers: host_param_helpers.by_type,
        };
        let lifetime_type_names: HashSet<String> = api
            .types
            .iter()
            .filter(|t| t.has_lifetime_params)
            .map(|t| t.name.clone())
            .collect();
        let spec = TraitBridgeSpec {
            trait_def: trait_type,
            bridge_config: bridge_cfg,
            core_import,
            wrapper_prefix: "Py",
            type_paths,
            lifetime_type_names,
            error_type: error_type.to_string(),
            error_constructor: error_constructor.to_string(),
        };
        let aliased = host_aliases::HostAliasGenerator {
            base: &generator,
            aliases: host_aliases,
        };
        let mut output = gen_bridge_all(&spec, &aliased);
        output.code.push_str(&writeback::gen_merge_helpers(
            trait_type,
            &spec,
            api,
            &generator.struct_param_types,
            pyclass_absent_types,
        ));
        output.code.push_str(&host_param_helpers.code);
        Ok(output)
    }
}

mod tests {
    /// Trait callbacks must run inside the caller's contextvars Context so any ContextVar
    /// set by the caller is visible inside the callback. The generated bridge body must capture
    /// `contextvars.copy_context()` and invoke the host method via `ctx.run(bound_method, ...)`
    /// (rendered as `call_method1("run", ...)`) rather than calling the method directly.
    /// Regression test for issue #137.
    #[test]
    fn trait_callback_runs_in_caller_contextvars_context() {
        use crate::codegen::generators::trait_bridge::{TraitBridgeGenerator, TraitBridgeSpec};
        use crate::core::config::TraitBridgeConfig;
        use crate::core::ir::{MethodDef, ParamDef, ReceiverKind, TypeDef, TypeRef};
        use std::collections::{HashMap, HashSet};

        let trait_def = TypeDef {
            name: "SampleService".to_owned(),
            rust_path: "sample_core::SampleService".to_owned(),
            is_trait: true,
            is_opaque: true,
            ..TypeDef::default()
        };
        let bridge_cfg = TraitBridgeConfig {
            trait_name: "SampleService".to_owned(),
            register_fn: Some("register_sample".to_owned()),
            registry_getter: Some("sample_core::registry::get".to_owned()),
            ..TraitBridgeConfig::default()
        };
        let spec = TraitBridgeSpec {
            trait_def: &trait_def,
            bridge_config: &bridge_cfg,
            core_import: "sample_core",
            wrapper_prefix: "Py",
            type_paths: HashMap::new(),
            lifetime_type_names: HashSet::new(),
            error_type: "SampleError".to_owned(),
            error_constructor: "SampleError::Message { message: {msg} }".to_owned(),
        };
        let generator = super::Pyo3BridgeGenerator {
            core_import: "sample_core".to_owned(),
            type_paths: HashMap::new(),
            error_type: "SampleError".to_owned(),
            opaque_param_types: HashSet::new(),
            struct_param_types: HashSet::new(),
            struct_return_types: HashSet::new(),
            wire_schema_return_types: HashSet::new(),
            forwardable_defaulted: HashSet::new(),
            options_dataclass_types: HashSet::new(),
            unit_enum_return_types: HashSet::new(),
            swap_writeback_types: Default::default(),
            host_param_helpers: Default::default(),
        };

        let make_method = |is_async: bool| MethodDef {
            name: "process".to_owned(),
            params: vec![ParamDef {
                name: "text".to_owned(),
                ty: TypeRef::String,
                ..ParamDef::default()
            }],
            return_type: TypeRef::String,
            is_async,
            error_type: Some("SampleError".to_owned()),
            receiver: Some(ReceiverKind::Ref),
            cfg: None,
            ..MethodDef::default()
        };

        let async_body = generator.gen_async_method_body(&make_method(true), &spec);
        assert!(
            async_body.contains("copy_context"),
            "async bridge must capture the caller's contextvars context:\n{async_body}"
        );
        assert!(
            async_body.contains("call_method1(\"run\""),
            "async bridge must invoke the host method via ctx.run:\n{async_body}"
        );

        let sync_body = generator.gen_sync_method_body(&make_method(false), &spec);
        assert!(
            sync_body.contains("copy_context"),
            "sync bridge must capture the caller's contextvars context:\n{sync_body}"
        );
        assert!(
            sync_body.contains("call_method1(\"run\""),
            "sync bridge must invoke the host method via ctx.run:\n{sync_body}"
        );
        assert!(
            sync_body.starts_with("crate::alef_run_off_worker(|| Python::attach("),
            "a sync bridge attaches the GIL off the async worker:\n{sync_body}"
        );
    }

    /// A sync trait method and its defaulted-method presence guard both acquire the GIL through
    /// the generated off-worker helper, so a core running on a Tokio worker never parks it while
    /// attaching Python.
    #[test]
    fn sync_presence_guard_attaches_off_the_async_worker() {
        use crate::codegen::generators::trait_bridge::{TraitBridgeGenerator, TraitBridgeSpec};
        use crate::core::config::TraitBridgeConfig;
        use crate::core::ir::{MethodDef, ReceiverKind, TypeDef, TypeRef};
        use std::collections::{HashMap, HashSet};

        let trait_def = TypeDef {
            name: "SampleService".to_owned(),
            rust_path: "sample_core::SampleService".to_owned(),
            is_trait: true,
            is_opaque: true,
            ..TypeDef::default()
        };
        let bridge_cfg = TraitBridgeConfig {
            trait_name: "SampleService".to_owned(),
            register_fn: Some("register_sample".to_owned()),
            ..TraitBridgeConfig::default()
        };
        let spec = TraitBridgeSpec {
            trait_def: &trait_def,
            bridge_config: &bridge_cfg,
            core_import: "sample_core",
            wrapper_prefix: "Py",
            type_paths: HashMap::new(),
            lifetime_type_names: HashSet::new(),
            error_type: "SampleError".to_owned(),
            error_constructor: "SampleError::Message { message: {msg} }".to_owned(),
        };
        let generator = super::Pyo3BridgeGenerator {
            core_import: "sample_core".to_owned(),
            type_paths: HashMap::new(),
            error_type: "SampleError".to_owned(),
            opaque_param_types: HashSet::new(),
            struct_param_types: HashSet::new(),
            struct_return_types: HashSet::new(),
            wire_schema_return_types: HashSet::new(),
            forwardable_defaulted: HashSet::from(["should_process".to_owned()]),
            options_dataclass_types: HashSet::new(),
            unit_enum_return_types: HashSet::new(),
            swap_writeback_types: Default::default(),
            host_param_helpers: Default::default(),
        };
        let method = MethodDef {
            name: "should_process".to_owned(),
            params: vec![],
            return_type: TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool),
            receiver: Some(ReceiverKind::Ref),
            has_default_impl: true,
            ..MethodDef::default()
        };

        let presence = generator
            .gen_method_presence_check(&method, &spec)
            .expect("a forwardable defaulted method must be presence-checked");
        assert!(
            presence.starts_with("crate::alef_run_off_worker(|| Python::attach("),
            "the presence guard must take the GIL off the async worker:\n{presence}"
        );
        let lifecycle = generator
            .gen_lifecycle_presence_check(&method, &spec)
            .expect("a lifecycle hook must be presence-checked");
        assert!(
            lifecycle.starts_with("crate::alef_run_off_worker(|| Python::attach("),
            "the lifecycle presence guard must take the GIL off the async worker:\n{lifecycle}"
        );
    }

    /// When a host returns a value that does not match a struct return type, the bridge
    /// deserializes it via `serde_json::from_str::<ReturnType>(...)`. The failure message must
    /// name the expected return TYPE and list the accepted shapes (native object, dataclass,
    /// mapping or JSON string), so the host can fix their return value. The serde error (`{e}`)
    /// already carries the offending field/path. Regression test for issue #138.
    #[test]
    fn trait_callback_deserialize_error_names_return_type() {
        use crate::codegen::generators::trait_bridge::{TraitBridgeGenerator, TraitBridgeSpec};
        use crate::core::config::TraitBridgeConfig;
        use crate::core::ir::{MethodDef, ReceiverKind, TypeDef, TypeRef};
        use std::collections::{HashMap, HashSet};

        let trait_def = TypeDef {
            name: "SampleService".to_owned(),
            rust_path: "sample_core::SampleService".to_owned(),
            is_trait: true,
            is_opaque: true,
            ..TypeDef::default()
        };
        let bridge_cfg = TraitBridgeConfig {
            trait_name: "SampleService".to_owned(),
            register_fn: Some("register_sample".to_owned()),
            registry_getter: Some("sample_core::registry::get".to_owned()),
            ..TraitBridgeConfig::default()
        };
        let spec = TraitBridgeSpec {
            trait_def: &trait_def,
            bridge_config: &bridge_cfg,
            core_import: "sample_core",
            wrapper_prefix: "Py",
            type_paths: HashMap::new(),
            lifetime_type_names: HashSet::new(),
            error_type: "SampleError".to_owned(),
            error_constructor: "SampleError::Message { message: {msg} }".to_owned(),
        };
        let generator = super::Pyo3BridgeGenerator {
            core_import: "sample_core".to_owned(),
            type_paths: HashMap::new(),
            error_type: "SampleError".to_owned(),
            opaque_param_types: HashSet::new(),
            struct_param_types: HashSet::new(),
            struct_return_types: HashSet::new(),
            wire_schema_return_types: HashSet::new(),
            forwardable_defaulted: HashSet::new(),
            options_dataclass_types: HashSet::new(),
            unit_enum_return_types: HashSet::new(),
            swap_writeback_types: Default::default(),
            host_param_helpers: Default::default(),
        };

        let make_method = |is_async: bool| MethodDef {
            name: "build".to_owned(),
            params: vec![],
            return_type: TypeRef::Named("Doc".to_owned()),
            is_async,
            error_type: Some("SampleError".to_owned()),
            receiver: Some(ReceiverKind::Ref),
            cfg: None,
            ..MethodDef::default()
        };

        for is_async in [true, false] {
            let body = if is_async {
                generator.gen_async_method_body(&make_method(true), &spec)
            } else {
                generator.gen_sync_method_body(&make_method(false), &spec)
            };
            assert!(
                body.contains("expected return type `Doc`"),
                "deserialize error must name the expected return type `Doc` (is_async={is_async}):\n{body}"
            );
            assert!(
                body.contains("native object, a dataclass or mapping matching the fields of `Doc`, or a JSON string"),
                "deserialize error must list the accepted return shapes (is_async={is_async}):\n{body}"
            );
        }
    }

    /// When the return type is a native-marshalled struct, the bridge tries to extract the host's
    /// native binding object first (and convert via `From<Binding>`), falling back to the JSON
    /// mapping path. Return-side counterpart to the native-arg marshalling. See issue #153.
    #[test]
    fn trait_callback_native_struct_return_extracts_native_object_first() {
        use crate::codegen::generators::trait_bridge::{TraitBridgeGenerator, TraitBridgeSpec};
        use crate::core::config::TraitBridgeConfig;
        use crate::core::ir::{MethodDef, ReceiverKind, TypeDef, TypeRef};
        use std::collections::{HashMap, HashSet};

        let trait_def = TypeDef {
            name: "SampleService".to_owned(),
            rust_path: "sample_core::SampleService".to_owned(),
            is_trait: true,
            is_opaque: true,
            ..TypeDef::default()
        };
        let bridge_cfg = TraitBridgeConfig {
            trait_name: "SampleService".to_owned(),
            register_fn: Some("register_sample".to_owned()),
            registry_getter: Some("sample_core::registry::get".to_owned()),
            ..TraitBridgeConfig::default()
        };
        let spec = TraitBridgeSpec {
            trait_def: &trait_def,
            bridge_config: &bridge_cfg,
            core_import: "sample_core",
            wrapper_prefix: "Py",
            type_paths: HashMap::new(),
            lifetime_type_names: HashSet::new(),
            error_type: "SampleError".to_owned(),
            error_constructor: "SampleError::Message { message: {msg} }".to_owned(),
        };
        let generator = super::Pyo3BridgeGenerator {
            core_import: "sample_core".to_owned(),
            type_paths: HashMap::new(),
            error_type: "SampleError".to_owned(),
            opaque_param_types: HashSet::new(),
            struct_param_types: HashSet::new(),
            struct_return_types: HashSet::from(["Doc".to_owned()]),
            wire_schema_return_types: HashSet::new(),
            forwardable_defaulted: HashSet::new(),
            options_dataclass_types: HashSet::new(),
            unit_enum_return_types: HashSet::new(),
            swap_writeback_types: Default::default(),
            host_param_helpers: Default::default(),
        };

        let make_method = |is_async: bool| MethodDef {
            name: "build".to_owned(),
            params: vec![],
            return_type: TypeRef::Named("Doc".to_owned()),
            is_async,
            error_type: Some("SampleError".to_owned()),
            receiver: Some(ReceiverKind::Ref),
            cfg: None,
            ..MethodDef::default()
        };

        for is_async in [true, false] {
            let body = if is_async {
                generator.gen_async_method_body(&make_method(true), &spec)
            } else {
                generator.gen_sync_method_body(&make_method(false), &spec)
            };
            assert!(
                body.contains("extract::<Doc>()"),
                "native return must try extracting the binding object `Doc` first (is_async={is_async}):\n{body}"
            );
            assert!(
                body.contains("::from(native)"),
                "native return must convert the extracted object via From<Binding> (is_async={is_async}):\n{body}"
            );
            assert!(
                body.contains("serde_json::from_str"),
                "the JSON/mapping fallback must remain (is_async={is_async}):\n{body}"
            );
            assert!(
                body.contains("__alef_py_to_json_ready(py, value)"),
                "a returned dataclass, mapping, or native enum must go through the recursive JSON helper (is_async={is_async}):\n{body}"
            );
            assert!(
                body.contains("py.import(\"json\")")
                    && body.contains("call_method1(\"dumps\"")
                    && body.contains("extract::<String>()"),
                "a returned mapping/dict or JSON string must serialize through json (is_async={is_async}):\n{body}"
            );
        }
    }

    /// Regression: a trait DTO return is parsed from a dataclass/mapping whose keys are Python
    /// attribute names (`model_id`, keyword-escaped `global_`) while serde expects the wire names
    /// (`modelId`, `global`). The bridge must consult the module's `__ALEF_WIRE_<TYPE>` schema
    /// before deserializing in both sync and async callbacks.
    #[test]
    fn trait_callback_dto_return_applies_wire_schema_before_deserialization() {
        use crate::core::config::TraitBridgeConfig;
        use crate::core::ir::{ApiSurface, FieldDef, MethodDef, ReceiverKind, TypeDef, TypeRef};

        let doc = TypeDef {
            name: "Doc".to_owned(),
            rust_path: "sample_core::Doc".to_owned(),
            has_serde: true,
            serde_rename_all: Some("camelCase".to_owned()),
            fields: vec![
                FieldDef {
                    name: "model_id".to_owned(),
                    ty: TypeRef::String,
                    ..FieldDef::default()
                },
                FieldDef {
                    name: "global".to_owned(),
                    ty: TypeRef::String,
                    ..FieldDef::default()
                },
            ],
            ..TypeDef::default()
        };
        let make_method = |name: &str, is_async: bool| MethodDef {
            name: name.to_owned(),
            params: vec![],
            return_type: TypeRef::Named("Doc".to_owned()),
            is_async,
            error_type: Some("SampleError".to_owned()),
            receiver: Some(ReceiverKind::Ref),
            ..MethodDef::default()
        };
        let trait_def = TypeDef {
            name: "SampleService".to_owned(),
            rust_path: "sample_core::SampleService".to_owned(),
            is_trait: true,
            is_opaque: true,
            methods: vec![make_method("build", false), make_method("build_async", true)],
            ..TypeDef::default()
        };
        let api = ApiSurface {
            types: vec![trait_def.clone(), doc],
            ..ApiSurface::default()
        };
        let bridge_cfg = TraitBridgeConfig {
            trait_name: "SampleService".to_owned(),
            register_fn: Some("register_sample".to_owned()),
            registry_getter: Some("sample_core::registry::get".to_owned()),
            ..TraitBridgeConfig::default()
        };

        let output = super::gen_trait_bridge(
            &trait_def,
            &bridge_cfg,
            "sample_core",
            "SampleError",
            "SampleError::Message { message: {msg} }",
            &api,
            &[],
        )
        .expect("generate trait bridge");
        syn::parse_file(&output.code).expect("generated trait bridge must parse as Rust");
        assert_eq!(
            output
                .code
                .matches("__alef_apply_aliases(&mut json_value, __ALEF_WIRE_DOC);")
                .count(),
            2,
            "sync and async DTO returns must both apply the emitted wire schema:\n{}",
            output.code
        );
        assert_eq!(
            output.code.matches("const __ALEF_WIRE_DOC:").count(),
            1,
            "standalone bridge output must emit the schema const it references:\n{}",
            output.code
        );
        assert_eq!(
            output.code.matches("fn __alef_apply_aliases(").count(),
            1,
            "standalone bridge output must emit the alias helper it references:\n{}",
            output.code
        );
        assert!(
            output.code.contains("struct __AlefAlias") && output.code.contains("enum __AlefKind"),
            "the alias helper definitions must be part of the standalone output:\n{}",
            output.code
        );
        assert!(
            output
                .code
                .matches("serde_json::from_value::<sample_core::Doc>")
                .count()
                >= 2,
            "both DTO return paths must deserialize the remapped JSON value:\n{}",
            output.code
        );
        assert_eq!(
            output.code.matches("fn __alef_py_to_json_ready").count(),
            1,
            "standalone bridge output must emit the recursive Python-to-JSON helper once:\n{}",
            output.code
        );
        assert!(
            output.code.contains("__dataclass_fields__")
                && output.code.contains("py.import(\"dataclasses\")")
                && output.code.contains("call_method1(\"fields\"")
                && output.code.contains("value.hasattr(\"to_json\")")
                && output.code.contains("call_method0(\"to_json\")"),
            "the helper must walk dataclasses and native enum objects through to_json:\n{}",
            output.code
        );
    }

    /// Regression (#1124): a callback returning a data-enum pyclass directly (e.g.
    /// `ConfidenceSemantics.legibility(scale_max=100.0)`) previously went through
    /// `extract::<String>()` then `json.dumps`, both of which reject a pyclass, so an infallible
    /// method silently fell back to `Default::default()`. The conversion helper must serialize
    /// native enum objects through their `to_json` wire form in both sync and async paths.
    #[test]
    fn trait_callback_direct_data_enum_return_accepts_native_enum_via_to_json() {
        use crate::core::config::TraitBridgeConfig;
        use crate::core::ir::{ApiSurface, EnumDef, EnumVariant, FieldDef, MethodDef, ReceiverKind, TypeDef, TypeRef};

        let semantics = EnumDef {
            name: "ConfidenceSemantics".to_owned(),
            rust_path: "sample_core::ConfidenceSemantics".to_owned(),
            has_serde: true,
            variants: vec![
                EnumVariant {
                    name: "Legibility".to_owned(),
                    fields: vec![FieldDef {
                        name: "scale_max".to_owned(),
                        ty: TypeRef::Primitive(crate::core::ir::PrimitiveType::F64),
                        ..FieldDef::default()
                    }],
                    ..EnumVariant::default()
                },
                EnumVariant {
                    name: "Uncalibrated".to_owned(),
                    ..EnumVariant::default()
                },
            ],
            ..EnumDef::default()
        };
        let make_method = |name: &str, is_async: bool| MethodDef {
            name: name.to_owned(),
            params: vec![],
            return_type: TypeRef::Named("ConfidenceSemantics".to_owned()),
            is_async,
            error_type: None,
            receiver: Some(ReceiverKind::Ref),
            ..MethodDef::default()
        };
        let trait_def = TypeDef {
            name: "OcrBackend".to_owned(),
            rust_path: "sample_core::OcrBackend".to_owned(),
            is_trait: true,
            is_opaque: true,
            methods: vec![
                make_method("confidence_semantics", false),
                make_method("confidence_semantics_async", true),
            ],
            ..TypeDef::default()
        };
        let api = ApiSurface {
            types: vec![trait_def.clone()],
            enums: vec![semantics],
            ..ApiSurface::default()
        };
        let bridge_cfg = TraitBridgeConfig {
            trait_name: "OcrBackend".to_owned(),
            register_fn: Some("register_ocr".to_owned()),
            registry_getter: Some("sample_core::registry::get".to_owned()),
            ..TraitBridgeConfig::default()
        };

        let output = super::gen_trait_bridge(
            &trait_def,
            &bridge_cfg,
            "sample_core",
            "SampleError",
            "SampleError::Message { message: {msg} }",
            &api,
            &[],
        )
        .expect("generate trait bridge");
        syn::parse_file(&output.code).expect("generated trait bridge must parse as Rust");
        assert_eq!(
            output.code.matches("__alef_py_to_json_ready(py, value)").count(),
            2,
            "sync and async direct data-enum returns must convert through the recursive helper:\n{}",
            output.code
        );
        assert!(
            output.code.contains("value.hasattr(\"to_json\")") && output.code.contains("call_method0(\"to_json\")"),
            "the helper must serialize native enum pyclasses through to_json:\n{}",
            output.code
        );
        assert_eq!(
            output
                .code
                .matches("serde_json::from_str::<sample_core::ConfidenceSemantics>")
                .count(),
            2,
            "both data-enum paths must deserialize the wire JSON into the core enum:\n{}",
            output.code
        );
    }

    /// Regression (#1124): a DTO return carrying a data-enum field must serialize the nested
    /// enum regardless of whether the DTO arrives as a public options dataclass, a plain dict, a
    /// native binding object, or a data-enum pyclass value, while still remapping the DTO's Python
    /// attribute names to serde wire names before deserialization.
    #[test]
    fn trait_callback_dto_return_with_data_enum_field_serializes_all_forms() {
        use crate::core::config::TraitBridgeConfig;
        use crate::core::ir::{ApiSurface, EnumDef, EnumVariant, FieldDef, MethodDef, ReceiverKind, TypeDef, TypeRef};

        let semantics = EnumDef {
            name: "ConfidenceSemantics".to_owned(),
            rust_path: "sample_core::ConfidenceSemantics".to_owned(),
            has_serde: true,
            variants: vec![EnumVariant {
                name: "Legibility".to_owned(),
                fields: vec![FieldDef {
                    name: "scale_max".to_owned(),
                    ty: TypeRef::Primitive(crate::core::ir::PrimitiveType::F64),
                    ..FieldDef::default()
                }],
                ..EnumVariant::default()
            }],
            ..EnumDef::default()
        };
        let capabilities = TypeDef {
            name: "OcrBackendCapabilities".to_owned(),
            rust_path: "sample_core::OcrBackendCapabilities".to_owned(),
            has_serde: true,
            serde_rename_all: Some("camelCase".to_owned()),
            fields: vec![
                FieldDef {
                    name: "semantics".to_owned(),
                    ty: TypeRef::Named("ConfidenceSemantics".to_owned()),
                    ..FieldDef::default()
                },
                FieldDef {
                    name: "model_id".to_owned(),
                    ty: TypeRef::String,
                    ..FieldDef::default()
                },
            ],
            ..TypeDef::default()
        };
        let make_method = |name: &str, is_async: bool| MethodDef {
            name: name.to_owned(),
            params: vec![],
            return_type: TypeRef::Named("OcrBackendCapabilities".to_owned()),
            is_async,
            error_type: Some("SampleError".to_owned()),
            receiver: Some(ReceiverKind::Ref),
            ..MethodDef::default()
        };
        let trait_def = TypeDef {
            name: "OcrBackend".to_owned(),
            rust_path: "sample_core::OcrBackend".to_owned(),
            is_trait: true,
            is_opaque: true,
            methods: vec![
                make_method("capabilities", false),
                make_method("capabilities_async", true),
            ],
            ..TypeDef::default()
        };
        let api = ApiSurface {
            types: vec![trait_def.clone(), capabilities],
            enums: vec![semantics],
            ..ApiSurface::default()
        };
        let bridge_cfg = TraitBridgeConfig {
            trait_name: "OcrBackend".to_owned(),
            register_fn: Some("register_ocr".to_owned()),
            registry_getter: Some("sample_core::registry::get".to_owned()),
            ..TraitBridgeConfig::default()
        };

        let output = super::gen_trait_bridge(
            &trait_def,
            &bridge_cfg,
            "sample_core",
            "SampleError",
            "SampleError::Message { message: {msg} }",
            &api,
            &[],
        )
        .expect("generate trait bridge");
        syn::parse_file(&output.code).expect("generated trait bridge must parse as Rust");
        assert_eq!(
            output.code.matches("extract::<OcrBackendCapabilities>()").count(),
            2,
            "sync and async DTO returns must keep the native pyclass fast path:\n{}",
            output.code
        );
        assert!(
            output.code.contains("value.hasattr(\"__dataclass_fields__\")")
                && output.code.contains("value.hasattr(\"to_json\")")
                && output.code.contains("value.cast::<pyo3::types::PyDict>()")
                && output.code.contains("value.cast::<pyo3::types::PyList>()"),
            "the helper must accept public dataclasses, dicts, sequences, and native enum objects:\n{}",
            output.code
        );
        assert_eq!(
            output
                .code
                .matches("__alef_apply_aliases(&mut json_value, __ALEF_WIRE_OCR_BACKEND_CAPABILITIES);")
                .count(),
            2,
            "sync and async DTO returns must still apply the wire schema:\n{}",
            output.code
        );
        assert!(
            output.code.contains("const __ALEF_WIRE_OCR_BACKEND_CAPABILITIES:"),
            "the wire schema const for the DTO must be emitted:\n{}",
            output.code
        );
        assert!(
            output
                .code
                .contains(r#"__AlefAlias { rust: "model_id", wire: "modelId", kind: __AlefKind::Leaf, nested: &[] }"#),
            "renamed DTO fields must still be remapped:\n{}",
            output.code
        );
    }

    /// Regression: an owned (by-value) native-struct callback param — e.g. the URI-based
    /// `ExtractInput` envelope, which the core API now passes by value — must be marshalled to
    /// the binding's native Python object via `From<core::T>`, not handed to the host raw. A raw
    /// core value has no `IntoPyObject` and fails to compile (E0277). Borrowed native-struct
    /// params were already marshalled; owned ones regressed when the param lost its `&`.
    #[test]
    fn trait_callback_owned_native_struct_param_is_marshalled() {
        use crate::codegen::generators::trait_bridge::{TraitBridgeGenerator, TraitBridgeSpec};
        use crate::core::config::TraitBridgeConfig;
        use crate::core::ir::{MethodDef, ParamDef, ReceiverKind, TypeDef, TypeRef};
        use std::collections::{HashMap, HashSet};

        let trait_def = TypeDef {
            name: "SampleExtractor".to_owned(),
            rust_path: "sample_core::SampleExtractor".to_owned(),
            is_trait: true,
            is_opaque: true,
            ..TypeDef::default()
        };
        let bridge_cfg = TraitBridgeConfig {
            trait_name: "SampleExtractor".to_owned(),
            register_fn: Some("register_sample".to_owned()),
            registry_getter: Some("sample_core::registry::get".to_owned()),
            ..TraitBridgeConfig::default()
        };
        let spec = TraitBridgeSpec {
            trait_def: &trait_def,
            bridge_config: &bridge_cfg,
            core_import: "sample_core",
            wrapper_prefix: "Py",
            type_paths: HashMap::new(),
            lifetime_type_names: HashSet::new(),
            error_type: "SampleError".to_owned(),
            error_constructor: "SampleError::Message { message: {msg} }".to_owned(),
        };
        let generator = super::Pyo3BridgeGenerator {
            core_import: "sample_core".to_owned(),
            type_paths: HashMap::new(),
            error_type: "SampleError".to_owned(),
            opaque_param_types: HashSet::new(),
            struct_param_types: HashSet::from(["Input".to_owned()]),
            struct_return_types: HashSet::new(),
            wire_schema_return_types: HashSet::new(),
            forwardable_defaulted: HashSet::new(),
            options_dataclass_types: HashSet::new(),
            unit_enum_return_types: HashSet::new(),
            swap_writeback_types: Default::default(),
            host_param_helpers: Default::default(),
        };

        let make_method = |is_async: bool| MethodDef {
            name: "handle".to_owned(),
            params: vec![ParamDef {
                name: "input".to_owned(),
                ty: TypeRef::Named("Input".to_owned()),
                is_ref: false,
                ..ParamDef::default()
            }],
            return_type: TypeRef::Unit,
            is_async,
            error_type: Some("SampleError".to_owned()),
            receiver: Some(ReceiverKind::Ref),
            cfg: None,
            ..MethodDef::default()
        };

        for is_async in [true, false] {
            let body = if is_async {
                generator.gen_async_method_body(&make_method(true), &spec)
            } else {
                generator.gen_sync_method_body(&make_method(false), &spec)
            };
            assert!(
                body.contains("Input::from("),
                "owned native-struct param must be marshalled via From<core::T> (is_async={is_async}):\n{body}"
            );
            assert!(
                !body.contains("(bound_method, input)") && !body.contains("(bound_method, input,"),
                "owned native-struct param must not be handed to the host raw (is_async={is_async}):\n{body}"
            );
        }
    }

    /// Regression: a sync (infallible) callback returning a unit-only enum (e.g.
    /// `ProcessingStage`) must accept the bare variant name (`"Early"`) that a host naturally
    /// returns from a plain Python string, in addition to the JSON-quoted form the generic
    /// mapping path required (`"\"Early\""`). Previously the bridge only tried
    /// `serde_json::from_str`, which rejects a bare/unquoted variant name as invalid JSON and
    /// silently substitutes the default via `unwrap_or_else` — turning a real host return value
    /// into a wrong-but-plausible default. The error message for this shape must also stop
    /// claiming the value "must be a mapping", since unit enums have no fields to map.
    #[test]
    fn sync_unit_enum_return_accepts_bare_variant_name() {
        use crate::codegen::generators::trait_bridge::{TraitBridgeGenerator, TraitBridgeSpec};
        use crate::core::config::TraitBridgeConfig;
        use crate::core::ir::{MethodDef, ReceiverKind, TypeDef, TypeRef};
        use std::collections::{HashMap, HashSet};

        let trait_def = TypeDef {
            name: "SamplePostProcessor".to_owned(),
            rust_path: "sample_core::SamplePostProcessor".to_owned(),
            is_trait: true,
            is_opaque: true,
            ..TypeDef::default()
        };
        let bridge_cfg = TraitBridgeConfig {
            trait_name: "SamplePostProcessor".to_owned(),
            register_fn: Some("register_sample".to_owned()),
            registry_getter: Some("sample_core::registry::get".to_owned()),
            ..TraitBridgeConfig::default()
        };
        let spec = TraitBridgeSpec {
            trait_def: &trait_def,
            bridge_config: &bridge_cfg,
            core_import: "sample_core",
            wrapper_prefix: "Py",
            type_paths: HashMap::new(),
            lifetime_type_names: HashSet::new(),
            error_type: "SampleError".to_owned(),
            error_constructor: "SampleError::Message { message: {msg} }".to_owned(),
        };
        let generator = super::Pyo3BridgeGenerator {
            core_import: "sample_core".to_owned(),
            type_paths: HashMap::new(),
            error_type: "SampleError".to_owned(),
            opaque_param_types: HashSet::new(),
            struct_param_types: HashSet::new(),
            struct_return_types: HashSet::new(),
            wire_schema_return_types: HashSet::new(),
            forwardable_defaulted: HashSet::new(),
            options_dataclass_types: HashSet::new(),
            unit_enum_return_types: HashSet::from(["ProcessingStage".to_owned()]),
            swap_writeback_types: Default::default(),
            host_param_helpers: Default::default(),
        };

        let method = MethodDef {
            name: "processing_stage".to_owned(),
            params: vec![],
            return_type: TypeRef::Named("ProcessingStage".to_owned()),
            is_async: false,
            error_type: None,
            receiver: Some(ReceiverKind::Ref),
            cfg: None,
            ..MethodDef::default()
        };

        let body = generator.gen_sync_method_body(&method, &spec);
        assert!(
            body.contains("serde_json::from_value(serde_json::Value::String"),
            "unit-enum return must fall back to treating the string as a bare variant name:\n{body}"
        );
        assert!(
            !body.contains("must be a mapping"),
            "unit-enum deserialize error must not claim the value must be a mapping:\n{body}"
        );
        assert!(
            body.contains("variant names"),
            "unit-enum deserialize error should mention variant names:\n{body}"
        );
    }

    /// Regression: async callbacks returning a named value go through the same named-return
    /// template as DTOs. Extracting a raw Python `str` directly here broke unit enums, whose bare
    /// variant name ("Early") is not valid JSON on its own; the async path must retry the raw text
    /// as a JSON string value (while still accepting an already JSON-quoted string via `from_str`).
    #[test]
    fn async_unit_enum_return_accepts_bare_variant_name() {
        use crate::codegen::generators::trait_bridge::{TraitBridgeGenerator, TraitBridgeSpec};
        use crate::core::config::TraitBridgeConfig;
        use crate::core::ir::{MethodDef, ReceiverKind, TypeDef, TypeRef};
        use std::collections::{HashMap, HashSet};

        let trait_def = TypeDef {
            name: "SamplePostProcessor".to_owned(),
            rust_path: "sample_core::SamplePostProcessor".to_owned(),
            is_trait: true,
            is_opaque: true,
            ..TypeDef::default()
        };
        let bridge_cfg = TraitBridgeConfig {
            trait_name: "SamplePostProcessor".to_owned(),
            register_fn: Some("register_sample".to_owned()),
            registry_getter: Some("sample_core::registry::get".to_owned()),
            ..TraitBridgeConfig::default()
        };
        let spec = TraitBridgeSpec {
            trait_def: &trait_def,
            bridge_config: &bridge_cfg,
            core_import: "sample_core",
            wrapper_prefix: "Py",
            type_paths: HashMap::new(),
            lifetime_type_names: HashSet::new(),
            error_type: "SampleError".to_owned(),
            error_constructor: "SampleError::Message { message: {msg} }".to_owned(),
        };
        let generator = super::Pyo3BridgeGenerator {
            core_import: "sample_core".to_owned(),
            type_paths: HashMap::new(),
            error_type: "SampleError".to_owned(),
            opaque_param_types: HashSet::new(),
            struct_param_types: HashSet::new(),
            struct_return_types: HashSet::new(),
            wire_schema_return_types: HashSet::new(),
            forwardable_defaulted: HashSet::new(),
            options_dataclass_types: HashSet::new(),
            unit_enum_return_types: HashSet::from(["ProcessingStage".to_owned()]),
            swap_writeback_types: Default::default(),
            host_param_helpers: Default::default(),
        };

        let method = MethodDef {
            name: "processing_stage".to_owned(),
            params: vec![],
            return_type: TypeRef::Named("ProcessingStage".to_owned()),
            is_async: true,
            error_type: Some("SampleError".to_owned()),
            receiver: Some(ReceiverKind::Ref),
            cfg: None,
            ..MethodDef::default()
        };

        let body = generator.gen_async_method_body(&method, &spec);
        assert!(
            body.contains("serde_json::from_str::<ProcessingStage>"),
            "typed JSON-quoted unit-enum strings must still deserialize through from_str:\n{body}"
        );
        assert!(
            body.contains("serde_json::from_value(serde_json::Value::String("),
            "async unit-enum return must fall back to treating the string as a bare variant name:\n{body}"
        );
        assert!(
            body.contains("variant names") && !body.contains("dataclass or mapping matching the fields"),
            "async unit-enum deserialize error must mention variant names, not mapping fields:\n{body}"
        );
    }

    /// Regression (#1124): a native unit-enum pyclass returned from a sync or async host callback
    /// (e.g. `ProcessingStage.EARLY`) is not extractable as `str`; the unit-enum branches must
    /// fall back to the recursive Python-to-JSON helper and its `to_json` wire form, then parse via
    /// the existing `from_str` / bare-string `from_value` path.
    #[test]
    fn unit_enum_return_accepts_native_pyclass_via_helper_sync_and_async() {
        use crate::core::config::TraitBridgeConfig;
        use crate::core::ir::{ApiSurface, EnumDef, EnumVariant, MethodDef, ReceiverKind, TypeDef, TypeRef};

        let stage = EnumDef {
            name: "ProcessingStage".to_owned(),
            rust_path: "sample_core::ProcessingStage".to_owned(),
            has_serde: true,
            variants: vec![EnumVariant {
                name: "Early".to_owned(),
                ..EnumVariant::default()
            }],
            ..EnumDef::default()
        };
        let make_method = |name: &str, is_async: bool| MethodDef {
            name: name.to_owned(),
            params: vec![],
            return_type: TypeRef::Named("ProcessingStage".to_owned()),
            is_async,
            error_type: Some("SampleError".to_owned()),
            receiver: Some(ReceiverKind::Ref),
            ..MethodDef::default()
        };
        let trait_def = TypeDef {
            name: "SamplePostProcessor".to_owned(),
            rust_path: "sample_core::SamplePostProcessor".to_owned(),
            is_trait: true,
            is_opaque: true,
            methods: vec![
                make_method("processing_stage", false),
                make_method("processing_stage_async", true),
            ],
            ..TypeDef::default()
        };
        let api = ApiSurface {
            types: vec![trait_def.clone()],
            enums: vec![stage],
            ..ApiSurface::default()
        };
        let bridge_cfg = TraitBridgeConfig {
            trait_name: "SamplePostProcessor".to_owned(),
            register_fn: Some("register_sample".to_owned()),
            registry_getter: Some("sample_core::registry::get".to_owned()),
            ..TraitBridgeConfig::default()
        };

        let output = super::gen_trait_bridge(
            &trait_def,
            &bridge_cfg,
            "sample_core",
            "SampleError",
            "SampleError::Message { message: {msg} }",
            &api,
            &[],
        )
        .expect("generate trait bridge");
        syn::parse_file(&output.code).expect("generated trait bridge must parse as Rust");
        assert_eq!(
            output.code.matches("fn __alef_py_to_json_ready").count(),
            1,
            "the recursive helper must be emitted once for the bridge:\n{}",
            output.code
        );
        assert_eq!(
            output.code.matches("__alef_py_to_json_ready(py, value)").count(),
            2,
            "sync and async unit-enum returns must fall back through the helper:\n{}",
            output.code
        );
        assert_eq!(
            output.code.matches("call_method1(\"dumps\"").count(),
            2,
            "both unit-enum branches must serialize the helper's output through json.dumps:\n{}",
            output.code
        );
        assert_eq!(
            output
                .code
                .matches("serde_json::from_value(serde_json::Value::String")
                .count(),
            2,
            "both unit-enum branches must keep the bare-string fallback:\n{}",
            output.code
        );
        assert_eq!(
            output
                .code
                .matches("serde_json::from_str::<sample_core::ProcessingStage>")
                .count(),
            2,
            "both unit-enum branches must parse the JSON-quoted wire form with from_str:\n{}",
            output.code
        );
    }

    /// Regression (#1124): an async `&mut` DTO writeback whose DTO uses serde renames must seed
    /// and apply the DTO's `__ALEF_WIRE_*` schema in both the merge and swap templates, before
    /// deserializing the host's mapping back into the core/binding value.
    #[test]
    fn async_mut_writeback_applies_wire_schema_for_renamed_dto() {
        use crate::core::config::TraitBridgeConfig;
        use crate::core::ir::{ApiSurface, FieldDef, MethodDef, ParamDef, ReceiverKind, TypeDef, TypeRef};

        for swap in [false, true] {
            let doc = TypeDef {
                name: "Document".to_owned(),
                rust_path: "sample_core::Document".to_owned(),
                has_serde: true,
                has_default: swap,
                serde_rename_all: Some("camelCase".to_owned()),
                fields: vec![
                    FieldDef {
                        name: "model_id".to_owned(),
                        ty: TypeRef::String,
                        ..FieldDef::default()
                    },
                    FieldDef {
                        name: "global".to_owned(),
                        ty: TypeRef::String,
                        ..FieldDef::default()
                    },
                ],
                ..TypeDef::default()
            };
            let method = MethodDef {
                name: "process".to_owned(),
                params: vec![ParamDef {
                    name: "document".to_owned(),
                    ty: TypeRef::Named("Document".to_owned()),
                    is_ref: true,
                    is_mut: true,
                    ..ParamDef::default()
                }],
                return_type: TypeRef::Unit,
                is_async: true,
                error_type: Some("SampleError".to_owned()),
                receiver: Some(ReceiverKind::Ref),
                ..MethodDef::default()
            };
            let trait_def = TypeDef {
                name: "SampleProcessor".to_owned(),
                rust_path: "sample_core::SampleProcessor".to_owned(),
                is_trait: true,
                is_opaque: true,
                methods: vec![method],
                ..TypeDef::default()
            };
            let api = ApiSurface {
                types: vec![trait_def.clone(), doc],
                ..ApiSurface::default()
            };
            let bridge_cfg = TraitBridgeConfig {
                trait_name: "SampleProcessor".to_owned(),
                register_fn: Some("register_sample".to_owned()),
                registry_getter: Some("sample_core::registry::get".to_owned()),
                ..TraitBridgeConfig::default()
            };

            // Swap requires a `Default` DTO that is not lifted to an options dataclass; marking it
            // reexported keeps it out of `options_dataclass_types` so the swap template is chosen.
            let reexported = if swap { vec!["Document".to_owned()] } else { Vec::new() };
            let output = super::gen_trait_bridge(
                &trait_def,
                &bridge_cfg,
                "sample_core",
                "SampleError",
                "SampleError::Message { message: {msg} }",
                &api,
                &reexported,
            )
            .expect("generate trait bridge");
            syn::parse_file(&output.code).expect("generated trait bridge must parse as Rust");
            assert_eq!(
                output.code.matches("const __ALEF_WIRE_DOCUMENT:").count(),
                1,
                "the writeback DTO schema const must be emitted once (swap={swap}):\n{}",
                output.code
            );
            assert!(
                output.code.contains(
                    r#"__AlefAlias { rust: "model_id", wire: "modelId", kind: __AlefKind::Leaf, nested: &[] }"#
                ) && output.code.contains(
                    r#"__AlefAlias { rust: "global_", wire: "global", kind: __AlefKind::Leaf, nested: &[] }"#
                ),
                "renamed and keyword-escaped writeback fields must be remapped (swap={swap}):\n{}",
                output.code
            );
            assert_eq!(
                output
                    .code
                    .matches("__alef_apply_aliases(&mut json_value, __ALEF_WIRE_DOCUMENT);")
                    .count(),
                1,
                "the writeback fallback must apply the DTO schema before deserializing (swap={swap}):\n{}",
                output.code
            );
            let from_value_ty = if swap {
                "serde_json::from_value::<Document>(json_value)"
            } else {
                "serde_json::from_value::<sample_core::Document>(json_value)"
            };
            assert!(
                output.code.contains(from_value_ty),
                "the writeback fallback must deserialize the remapped value (swap={swap}):\n{}",
                output.code
            );
        }
    }

    /// Regression: a struct return (as opposed to a unit-only enum) must keep strict mapping
    /// deserialization and error wording — a bare string can't represent a struct's fields, so
    /// the fallback added for unit enums must not apply here.
    #[test]
    fn sync_struct_return_keeps_strict_mapping_error() {
        use crate::codegen::generators::trait_bridge::{TraitBridgeGenerator, TraitBridgeSpec};
        use crate::core::config::TraitBridgeConfig;
        use crate::core::ir::{MethodDef, ReceiverKind, TypeDef, TypeRef};
        use std::collections::{HashMap, HashSet};

        let trait_def = TypeDef {
            name: "SampleService".to_owned(),
            rust_path: "sample_core::SampleService".to_owned(),
            is_trait: true,
            is_opaque: true,
            ..TypeDef::default()
        };
        let bridge_cfg = TraitBridgeConfig {
            trait_name: "SampleService".to_owned(),
            register_fn: Some("register_sample".to_owned()),
            registry_getter: Some("sample_core::registry::get".to_owned()),
            ..TraitBridgeConfig::default()
        };
        let spec = TraitBridgeSpec {
            trait_def: &trait_def,
            bridge_config: &bridge_cfg,
            core_import: "sample_core",
            wrapper_prefix: "Py",
            type_paths: HashMap::new(),
            lifetime_type_names: HashSet::new(),
            error_type: "SampleError".to_owned(),
            error_constructor: "SampleError::Message { message: {msg} }".to_owned(),
        };
        let generator = super::Pyo3BridgeGenerator {
            core_import: "sample_core".to_owned(),
            type_paths: HashMap::new(),
            error_type: "SampleError".to_owned(),
            opaque_param_types: HashSet::new(),
            struct_param_types: HashSet::new(),
            struct_return_types: HashSet::new(),
            wire_schema_return_types: HashSet::new(),
            forwardable_defaulted: HashSet::new(),
            options_dataclass_types: HashSet::new(),
            unit_enum_return_types: HashSet::new(),
            swap_writeback_types: Default::default(),
            host_param_helpers: Default::default(),
        };

        let method = MethodDef {
            name: "build".to_owned(),
            params: vec![],
            return_type: TypeRef::Named("Doc".to_owned()),
            is_async: false,
            error_type: Some("SampleError".to_owned()),
            receiver: Some(ReceiverKind::Ref),
            cfg: None,
            ..MethodDef::default()
        };

        let body = generator.gen_sync_method_body(&method, &spec);
        assert!(
            body.contains("mapping matching the fields of `Doc`"),
            "struct deserialize error must keep the mapping-fields wording:\n{body}"
        );
        assert!(
            !body.contains("serde_json::from_value(serde_json::Value::String"),
            "struct return must not gain the unit-enum bare-string fallback:\n{body}"
        );
    }

    /// Regression: mutable callback writeback must overlay the foreign-visible fields onto the
    /// original core value. Replacing the core value wholesale loses private and binding-excluded
    /// state that the host never received and therefore cannot return. ~keep
    #[test]
    fn async_mut_param_writes_back_host_return_value() {
        use crate::codegen::generators::trait_bridge::{TraitBridgeGenerator, TraitBridgeSpec};
        use crate::core::config::TraitBridgeConfig;
        use crate::core::ir::{MethodDef, ParamDef, ReceiverKind, TypeDef, TypeRef};
        use std::collections::{HashMap, HashSet};

        let trait_def = TypeDef {
            name: "SamplePostProcessor".to_owned(),
            rust_path: "sample_core::SamplePostProcessor".to_owned(),
            is_trait: true,
            is_opaque: true,
            ..TypeDef::default()
        };
        let bridge_cfg = TraitBridgeConfig {
            trait_name: "SamplePostProcessor".to_owned(),
            register_fn: Some("register_sample".to_owned()),
            registry_getter: Some("sample_core::registry::get".to_owned()),
            ..TraitBridgeConfig::default()
        };
        let spec = TraitBridgeSpec {
            trait_def: &trait_def,
            bridge_config: &bridge_cfg,
            core_import: "sample_core",
            wrapper_prefix: "Py",
            type_paths: HashMap::from([("Doc".to_owned(), "sample_core::Doc".to_owned())]),
            lifetime_type_names: HashSet::new(),
            error_type: "SampleError".to_owned(),
            error_constructor: "SampleError::Message { message: {msg} }".to_owned(),
        };
        let generator = super::Pyo3BridgeGenerator {
            core_import: "sample_core".to_owned(),
            type_paths: HashMap::from([("Doc".to_owned(), "sample_core::Doc".to_owned())]),
            error_type: "SampleError".to_owned(),
            opaque_param_types: HashSet::new(),
            struct_param_types: HashSet::from(["Doc".to_owned()]),
            struct_return_types: HashSet::new(),
            wire_schema_return_types: HashSet::new(),
            forwardable_defaulted: HashSet::new(),
            options_dataclass_types: HashSet::new(),
            unit_enum_return_types: HashSet::new(),
            swap_writeback_types: Default::default(),
            host_param_helpers: Default::default(),
        };

        let method = MethodDef {
            name: "process".to_owned(),
            params: vec![
                ParamDef {
                    name: "result".to_owned(),
                    ty: TypeRef::Named("Doc".to_owned()),
                    is_ref: true,
                    is_mut: true,
                    ..ParamDef::default()
                },
                ParamDef {
                    name: "config".to_owned(),
                    ty: TypeRef::String,
                    is_ref: true,
                    ..ParamDef::default()
                },
            ],
            return_type: TypeRef::Unit,
            is_async: true,
            error_type: Some("SampleError".to_owned()),
            receiver: Some(ReceiverKind::Ref),
            cfg: None,
            ..MethodDef::default()
        };

        let body = generator.gen_async_method_body(&method, &spec);
        assert!(
            body.contains("__alef_py_sample_post_processor_bridge_process_merge_public_fields(result, __alef_value)"),
            "the host's return value must be merged into the original &mut param:\n{body}"
        );
        assert!(
            !body.contains("*result = "),
            "writeback must not replace private or binding-excluded core state:\n{body}"
        );
        assert!(
            !body.contains(".map(|_| ())"),
            "the old discard-everything bridge shape must be gone for this method:\n{body}"
        );
        assert!(
            body.contains("py_result.is_none()"),
            "the host must be allowed to return None to mean \"unchanged\":\n{body}"
        );
        assert!(
            body.contains("py_result.extract::<Doc>()") && body.contains("serde_json::from_str::<sample_core::Doc>"),
            "native-object and mapping returns must share the preserving merge boundary:\n{body}"
        );
    }

    #[test]
    fn async_mut_param_merge_updates_only_binding_visible_public_fields() {
        use crate::core::config::TraitBridgeConfig;
        use crate::core::ir::{ApiSurface, FieldDef, MethodDef, ParamDef, ReceiverKind, TypeDef, TypeRef};

        let method = MethodDef {
            name: "process".to_owned(),
            params: vec![ParamDef {
                name: "result".to_owned(),
                ty: TypeRef::Named("Document".to_owned()),
                is_ref: true,
                is_mut: true,
                ..ParamDef::default()
            }],
            return_type: TypeRef::Unit,
            is_async: true,
            error_type: Some("SampleError".to_owned()),
            receiver: Some(ReceiverKind::Ref),
            ..MethodDef::default()
        };
        let trait_def = TypeDef {
            name: "SampleProcessor".to_owned(),
            rust_path: "sample_core::SampleProcessor".to_owned(),
            is_trait: true,
            is_opaque: true,
            methods: vec![method],
            ..TypeDef::default()
        };
        let document = TypeDef {
            name: "Document".to_owned(),
            rust_path: "sample_core::Document".to_owned(),
            has_serde: true,
            has_default: true,
            has_private_fields: true,
            private_fields: Vec::new(),
            fields: vec![
                FieldDef {
                    name: "content".to_owned(),
                    ty: TypeRef::String,
                    ..FieldDef::default()
                },
                FieldDef {
                    name: "pipeline_state".to_owned(),
                    ty: TypeRef::String,
                    serde_skip: true,
                    binding_excluded: true,
                    binding_exclusion_reason: Some("alef(skip)".to_owned()),
                    ..FieldDef::default()
                },
                FieldDef {
                    name: "wire_hidden_state".to_owned(),
                    ty: TypeRef::String,
                    serde_skip: true,
                    ..FieldDef::default()
                },
            ],
            ..TypeDef::default()
        };
        let api = ApiSurface {
            types: vec![trait_def.clone(), document],
            ..ApiSurface::default()
        };
        let bridge = TraitBridgeConfig {
            trait_name: trait_def.name.clone(),
            register_fn: Some("register_sample".to_owned()),
            registry_getter: Some("sample_core::registry::get".to_owned()),
            ..TraitBridgeConfig::default()
        };

        let output = super::gen_trait_bridge(
            &trait_def,
            &bridge,
            "sample_core",
            "SampleError",
            "SampleError::Message { message: {msg} }",
            &api,
            &[],
        )
        .expect("generate trait bridge");
        syn::parse_file(&output.code).expect("generated trait bridge must parse as Rust");

        assert!(
            output
                .code
                .contains("std::mem::swap(&mut target.content, &mut updated.content);"),
            "public binding field must be merged:\n{}",
            output.code
        );
        assert_eq!(
            output.code.matches("std::mem::swap(&mut target.").count(),
            1,
            "only the one binding-visible IR field may be merged:\n{}",
            output.code
        );
        assert!(
            !output.code.contains("target.pipeline_state"),
            "the binding-excluded public field must remain on the original core value:\n{}",
            output.code
        );
        assert!(
            !output.code.contains("target.wire_hidden_state"),
            "the serde-skipped public field must remain on the original core value:\n{}",
            output.code
        );
    }

    #[test]
    fn visitor_bridge_uses_configured_context_and_result_metadata() {
        let (mut api, trait_type, bridge) = crate::codegen::visitor_context::test_support::neutral_visitor_fixture();
        let result_enum = api
            .enums
            .iter_mut()
            .find(|enum_def| enum_def.name == "WalkOutcome")
            .expect("neutral visitor fixture should include its result enum");
        result_enum.serde_rename_all = Some("snake_case".to_string());
        result_enum.variants.push(crate::core::ir::EnumVariant {
            name: "ReplaceOutput".to_string(),
            fields: vec![crate::core::ir::FieldDef {
                name: "output".to_string(),
                ty: crate::core::ir::TypeRef::String,
                ..Default::default()
            }],
            ..Default::default()
        });
        let output = super::gen_trait_bridge(
            &trait_type,
            &bridge,
            "sample_core",
            "SampleError",
            "SampleError::Message { message: {msg} }",
            &api,
            &[],
        )
        .expect("visitor bridge should generate");

        crate::codegen::visitor_context::test_support::assert_neutral_visitor_output(&output.code);
        assert!(
            output.code.contains("crate::alef_run_off_worker(|| Python::attach("),
            "a visitor callback must attach the GIL off the async worker:\n{}",
            output.code
        );
        assert!(output.code.contains("\"display_name\""));
        assert!(output.code.contains("d.get_item(\"type\")"), "{}", output.code);
        assert!(
            output
                .code
                .contains("\"keep_going\" => return sample_core::walk::WalkOutcome::KeepGoing"),
            "{}",
            output.code
        );
        assert!(
            output.code.contains("d.get_item(\"output\")") && output.code.contains("WalkOutcome::ReplaceOutput"),
            "{}",
            output.code
        );
        assert!(
            output.code.contains("d.get_item(\"replace_output\")"),
            "{}",
            output.code
        );
    }
}
