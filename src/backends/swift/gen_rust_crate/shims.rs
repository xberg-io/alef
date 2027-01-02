//! Emits function shims that call through to the underlying Rust crate.
//!
//! Each public `FunctionDef` gets a `pub fn` wrapper that:
//!   - accepts bridge types (String for JSON-bridged params, newtypes for Named)
//!   - converts parameters to native Rust types
//!   - calls the source function
//!   - converts the return value back to a bridge type
//!   - for async fns, emits an `async fn` that spawns the work onto the process-wide Tokio runtime

use super::json_params::{bind_decoded, is_json_container, json_argument, string_argument};
use crate::backends::swift::gen_rust_crate::bridge_error::result_type;
use crate::backends::swift::gen_rust_crate::type_bridge::{
    apply_return_newtype, bridge_result_ok_type_with_handles, bridge_type_enum_aware_ref, bridge_type_with_handles,
    enum_from_string_fn_name, forces_fallible_argument_bridge, needs_json_bridge, needs_json_bridge_with_handles,
    result_ok_needs_json_bridge_with_handles, swift_bridge_rust_type,
};
use crate::backends::swift::naming::swift_rust_shim_ident as swift_ident;
use crate::codegen::conversions::helpers::{
    apply_param_newtype_to_core, is_explicit_newtype, is_legacy_scalar_newtype, is_legacy_text_newtype,
};
use crate::codegen::generators::core_bytes_from_owned;
use crate::core::ir::{CoreWrapper, FunctionDef, TypeRef};
use heck::ToSnakeCase;
use std::collections::{HashMap, HashSet};

pub(crate) struct FunctionShimContext<'a> {
    pub(crate) source_crate: &'a str,
    pub(crate) type_paths: &'a HashMap<String, String>,
    pub(crate) unit_enum_names: &'a HashSet<&'a str>,
    pub(crate) tagged_enum_names: &'a HashSet<&'a str>,
    pub(crate) no_serde_names: &'a HashSet<&'a str>,
    pub(crate) handle_returned_types: &'a HashSet<String>,
    pub(crate) capsule_types: &'a HashMap<String, crate::core::config::HostCapsuleTypeConfig>,
    pub(crate) opaque_types: &'a ahash::AHashSet<String>,
}

/// Returns true when a function can be fully bridged.
///
/// A function is unbridgeable when any parameter is an enum bridge wrapper (no reverse From),
/// any tuple-vec parameter has an unbridgeable inner type (e.g. `Vec<u8>,`), when the
/// return type requires JSON bridging but the inner Named type lacks serde, or when any
/// parameter is a Result type (Result types cannot be represented across the C FFI).
/// Collect every `Named` type appearing anywhere in a `TypeRef` (through
/// `Optional`/`Vec`/`Map` wrappers).
fn collect_named_types<'a>(ty: &'a TypeRef, out: &mut Vec<&'a str>) {
    match ty {
        TypeRef::Named(n) => out.push(n.as_str()),
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => collect_named_types(inner, out),
        TypeRef::Map(key, value) => {
            collect_named_types(key, out);
            collect_named_types(value, out);
        }
        _ => {}
    }
}

pub(crate) fn is_bridgeable_fn(
    f: &FunctionDef,
    unit_enum_names: &std::collections::HashSet<&str>,
    type_paths: &HashMap<String, String>,
    no_serde_names: &std::collections::HashSet<&str>,
    no_serde_enum_names: &std::collections::HashSet<&str>,
    bridgeable_type_names: &std::collections::HashSet<&str>,
    handle_returned_types: &HashSet<String>,
) -> bool {
    for p in &f.params {
        if matches!(&p.ty, TypeRef::Named(n) if n.starts_with("Result") || n == "Result") {
            return false;
        }
        match &p.ty {
            TypeRef::Named(n) if unit_enum_names.contains(n.as_str()) => {
                if p.is_ref || no_serde_enum_names.contains(n.as_str()) {
                    return false;
                }
            }
            TypeRef::Vec(inner) => {
                if let TypeRef::Named(n) = inner.as_ref()
                    && unit_enum_names.contains(n.as_str())
                    && (p.is_ref || no_serde_enum_names.contains(n.as_str()))
                {
                    return false;
                }
            }
            _ => {}
        }
    }
    for p in &f.params {
        let Some(original) = p.original_type.as_deref() else {
            continue;
        };
        let stripped = original
            .trim()
            .trim_start_matches('&')
            .trim_start_matches("mut ")
            .replace(' ', "");
        if stripped.starts_with("Vec(Named(\"(Vec<u8>,") {
            return false;
        }
    }
    fn inner_named(ty: &TypeRef) -> Option<&str> {
        match ty {
            TypeRef::Named(n) => Some(n.as_str()),
            TypeRef::Optional(inner) | TypeRef::Vec(inner) => inner_named(inner),
            _ => None,
        }
    }
    if needs_json_bridge_with_handles(&f.return_type, handle_returned_types)
        && let Some(inner_name) = inner_named(&f.return_type)
        && (!type_paths.contains_key(inner_name) || no_serde_names.contains(inner_name))
    {
        return false;
    }
    // ~keep A `Named` type absent from the bridgeable type set (the Swift backend's visible
    // structs + enums) has no bridge mapping: `Body`, `serde_json::Value`, `bytes::Bytes`.
    // `type_paths` cannot answer this -- it also carries `api.excluded_type_paths`, which
    // records types like `Body` precisely because they are *not* bridgeable. Without this the
    // backend degrades the signature to `String` while the wrapper body hands the raw value to
    // the real function. alef fixed sibling-module file resolution in v0.100.0, so incidental
    // `pub fn`s buried in a `pub mod` tree now reach here; skip them rather than emit broken
    // wrappers. ~keep
    let mut named_types: Vec<&str> = Vec::new();
    for param in &f.params {
        collect_named_types(&param.ty, &mut named_types);
    }
    collect_named_types(&f.return_type, &mut named_types);
    if named_types.iter().any(|name| !bridgeable_type_names.contains(*name)) {
        return false;
    }
    returns_supported_json_and_bytes(&f.return_type)
}

/// `is_bridgeable_fn`'s inputs, derived once from the IR and the same exclusion and feature
/// filters `gen_rust_crate` applies when it decides which functions get an `extern "Rust"`
/// declaration.
///
/// The Swift emitters that call `RustBridge.<fn>` (free-function forwarders, JSON-string
/// overloads, byte/path convenience wrappers) build this too, so they cannot reference a
/// function the Rust shim skipped.
pub(crate) struct BridgeabilityFilter<'a> {
    exclude_functions: &'a HashSet<String>,
    unit_enum_names: HashSet<&'a str>,
    type_paths: HashMap<String, String>,
    no_serde_names: HashSet<&'a str>,
    no_serde_enum_names: HashSet<&'a str>,
    bridgeable_type_names: HashSet<&'a str>,
    handle_returned_types: HashSet<String>,
}

impl<'a> BridgeabilityFilter<'a> {
    pub(crate) fn new(
        api: &'a crate::core::ir::ApiSurface,
        exclude_types: &HashSet<String>,
        exclude_functions: &'a HashSet<String>,
        configured_features: &HashSet<&str>,
    ) -> Self {
        Self {
            exclude_functions,
            unit_enum_names: api
                .enums
                .iter()
                .filter(|e| !exclude_types.contains(&e.name))
                .filter(|e| super::feature_gate::cfg_satisfied(e.cfg.as_deref(), configured_features))
                .filter(|e| e.variants.iter().all(|v| v.fields.is_empty()))
                .map(|e| e.name.as_str())
                .collect(),
            type_paths: crate::codegen::generators::type_paths::build_type_path_lookup(api),
            no_serde_names: api
                .types
                .iter()
                .filter(|t| !t.has_serde)
                .map(|t| t.name.as_str())
                .collect(),
            no_serde_enum_names: api
                .enums
                .iter()
                .filter(|e| !e.has_serde)
                .map(|e| e.name.as_str())
                .collect(),
            bridgeable_type_names: api
                .types
                .iter()
                .filter(|t| !t.is_trait && !exclude_types.contains(&t.name))
                .filter(|t| super::feature_gate::cfg_satisfied(t.cfg.as_deref(), configured_features))
                .map(|t| t.name.as_str())
                .chain(
                    api.enums
                        .iter()
                        .filter(|e| !exclude_types.contains(&e.name))
                        .filter(|e| super::feature_gate::cfg_satisfied(e.cfg.as_deref(), configured_features))
                        .map(|e| e.name.as_str()),
                )
                .collect(),
            handle_returned_types: super::type_bridge::compute_handle_returned_types(api),
        }
    }

    /// The functions this binding excludes from the Swift surface entirely.
    pub(crate) fn exclude_functions(&self) -> &HashSet<String> {
        self.exclude_functions
    }

    /// Whether `gen_rust_crate` bridges `f`: not excluded, and `is_bridgeable_fn` accepts its
    /// signature. A caller holding an un-filtered IR (the shim emitter itself) still applies the
    /// per-function cfg gate; the Swift side receives an already cfg-filtered IR.
    pub(crate) fn is_bridgeable(&self, f: &FunctionDef) -> bool {
        !self.exclude_functions.contains(&f.name)
            && is_bridgeable_fn(
                f,
                &self.unit_enum_names,
                &self.type_paths,
                &self.no_serde_names,
                &self.no_serde_enum_names,
                &self.bridgeable_type_names,
                &self.handle_returned_types,
            )
    }
}

/// `source` converted where the bridge cannot take the core's own value of `ty`: a byte buffer
/// becomes a `Vec<u8>` and a JSON value its text, also inside an option or a list.
fn owned_value(source: &str, ty: &TypeRef, borrowed: bool) -> Option<String> {
    let items = if borrowed { "iter" } else { "into_iter" };
    match ty {
        TypeRef::Bytes => Some(format!("{source}.to_vec()")),
        TypeRef::Json => Some(format!("{source}.to_string()")),
        TypeRef::Optional(inner) => {
            let item = owned_value("item", inner, borrowed)?;
            Some(format!("{source}.map(|item| {item})"))
        }
        TypeRef::Vec(inner) => {
            let item = owned_value("item", inner, borrowed)?;
            Some(format!("{source}.{items}().map(|item| {item}).collect::<Vec<_>>()"))
        }
        _ => None,
    }
}

/// Whether the facade can convert a return of `ty`: a JSON value or byte buffer bare or optional,
/// and a list of JSON values. A map or a nested container of them has no conversion.
fn returns_supported_json_and_bytes(ty: &TypeRef) -> bool {
    fn holds(ty: &TypeRef) -> bool {
        match ty {
            TypeRef::Json | TypeRef::Bytes => true,
            TypeRef::Optional(inner) | TypeRef::Vec(inner) => holds(inner),
            TypeRef::Map(key, value) => holds(key) || holds(value),
            _ => false,
        }
    }
    match ty {
        TypeRef::Json | TypeRef::Bytes => true,
        TypeRef::Optional(inner) if matches!(inner.as_ref(), TypeRef::Json | TypeRef::Bytes) => true,
        TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Json) => true,
        _ => !holds(ty),
    }
}

/// A `Duration`, or a list of them, crosses as milliseconds.
fn duration_argument(p: &crate::core::ir::ParamDef, name: &str) -> Option<String> {
    let millis = "std::time::Duration::from_millis";
    let (owned, slice) = match &p.ty {
        TypeRef::Duration if p.optional => (format!("{name}.map({millis})"), false),
        TypeRef::Duration => (format!("{millis}({name})"), false),
        TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Duration) => {
            let list = format!("into_iter().map({millis}).collect::<Vec<_>>()");
            if p.optional {
                (format!("{name}.map(|values| values.{list})"), true)
            } else {
                (format!("{name}.{list}"), true)
            }
        }
        _ => return None,
    };
    Some(match (p.is_ref, p.optional) {
        (false, _) => owned,
        (true, false) => format!("&{owned}"),
        (true, true) if slice => format!("{owned}.as_deref()"),
        (true, true) => format!("{owned}.as_ref()"),
    })
}

/// Build the call-site expression for a function parameter.
///
/// Handles JSON-bridged types, Path conversion, primitive casts, and reference borrows
/// based on `is_ref`/`optional`. Named types are wrapped as `pub struct T(pub SourceT)`,
/// so accessing the inner source type requires `.0` indirection.
pub(crate) fn swift_call_arg(
    p: &crate::core::ir::ParamDef,
    unit_enum_names: &HashSet<&str>,
    tagged_enum_names: &HashSet<&str>,
    type_paths: &HashMap<String, String>,
    pre_call_bindings: &mut Vec<String>,
) -> String {
    let redact = crate::codegen::secret_errors::redact_json(&crate::codegen::secret_errors::named_in(&p.ty));
    let name = p.name.to_snake_case();
    let original = p.original_type.as_deref().unwrap_or("");
    let stripped_orig = original
        .trim()
        .trim_start_matches('&')
        .trim_start_matches("mut ")
        .trim();

    if !stripped_orig.is_empty() && stripped_orig.starts_with("Vec(") && stripped_orig.contains("Named(\"(") {
        let tuple_inner = stripped_orig
            .find("Named(\"(")
            .and_then(|start| {
                let rest = &stripped_orig[start + 8..];
                rest.find(")\")")
                    .map(|end| rest[..end].trim_end_matches(')').to_string())
            })
            .unwrap_or_default();
        if tuple_inner.starts_with("PathBuf,") || tuple_inner.starts_with("PathBuf ,") {
            return format!("{name}.into_iter().map(|p| (std::path::PathBuf::from(p), None)).collect::<Vec<_>>()");
        }
        if tuple_inner.starts_with("Vec<u8>,") || tuple_inner.starts_with("Vec<u8> ,") {
            return format!(
                "{{ let _ = {name}; compile_error!(\"alef cannot bridge Vec<(Vec<u8>, ...)> through Swift; configure swift.exclude_functions for this item\") }}"
            );
        }
    }

    let source_type = |type_name: &str| {
        type_paths
            .get(type_name)
            .cloned()
            .unwrap_or_else(|| type_name.to_string())
            .replace('-', "_")
    };

    if p.newtype_wrapper.as_deref().is_some_and(|wrapper| {
        is_explicit_newtype(wrapper)
            || is_legacy_scalar_newtype(wrapper, &p.ty)
            || is_legacy_text_newtype(wrapper, &p.ty)
    }) {
        let binding_expr = if needs_json_bridge(&p.ty) {
            let binding_ty = swift_bridge_rust_type(&p.ty);
            let decoded = if p.optional {
                format!("{name}.map(|json| ::serde_json::from_str::<{binding_ty}>(&json){redact}).transpose()")
            } else {
                format!("::serde_json::from_str::<{binding_ty}>(&{name}){redact}")
            };
            bind_decoded(pre_call_bindings, &name, false, &decoded)
        } else {
            name.clone()
        };
        let converted = apply_param_newtype_to_core(&binding_expr, p).expect("explicit newtype metadata checked above");
        if p.is_ref {
            let bound = format!("__{name}_newtype");
            let mutability = if p.is_mut { "mut " } else { "" };
            pre_call_bindings.push(format!("    let {mutability}{bound} = {converted};"));
            if p.optional {
                return format!("{bound}.{}()", p.optional_borrow());
            }
            return if p.is_mut {
                format!("&mut {bound}")
            } else {
                format!("&{bound}")
            };
        }
        return converted;
    }

    if let Some(argument) = string_argument(p, &name, &redact, pre_call_bindings) {
        return argument;
    }

    if let TypeRef::Named(n) = &p.ty
        && unit_enum_names.contains(n.as_str())
    {
        let fn_name = enum_from_string_fn_name(n);
        // An unrecognised wire string used to `panic!` inside `{fn_name}`, which unwinds across
        // the swift-bridge FFI boundary -- undefined behaviour at best. The generator now emits
        // `Result<_, String>` from `{fn_name}`; bind it here with `?` and force the enclosing
        // shim to return `Result` (see `forces_fallible_enum_bridge`) instead of letting the
        // panic reach the boundary. ~keep
        let bound = format!("__{name}_enum");
        if p.optional {
            pre_call_bindings.push(format!("    let {bound} = {name}.map(|s| {fn_name}(&s)).transpose()?;"));
        } else {
            pre_call_bindings.push(format!("    let {bound} = {fn_name}(&{name})?;"));
        }
        // Only a method lends a unit enum: `is_bridgeable_fn` leaves out such a free function. ~keep
        return match (p.is_ref, p.optional) {
            (false, _) => bound,
            (true, false) => format!("&{bound}"),
            (true, true) => format!("{bound}.as_ref()"),
        };
    }

    if let TypeRef::Named(n) = &p.ty
        && tagged_enum_names.contains(n.as_str())
    {
        let native_ty = source_type(n);
        let deserialize = |value: &str| format!("::serde_json::from_str::<{native_ty}>({value}){redact}");
        let decoded = if p.optional {
            format!("{name}.as_ref().map(|value| {}).transpose()", deserialize("value"))
        } else {
            deserialize(&format!("&{name}"))
        };
        let bound = bind_decoded(pre_call_bindings, &name, p.is_ref && p.is_mut, &decoded);
        return match (p.is_ref, p.is_mut, p.optional) {
            (true, true, true) => format!("{bound}.as_mut()"),
            (true, false, true) => format!("{bound}.as_ref()"),
            (true, true, false) => format!("&mut {bound}"),
            (true, false, false) => format!("&{bound}"),
            _ => bound,
        };
    }

    if let TypeRef::Vec(inner) = &p.ty
        && let TypeRef::Named(n) = inner.as_ref()
    {
        if unit_enum_names.contains(n.as_str()) {
            let fn_name = enum_from_string_fn_name(n);
            let bound = format!("__{name}_vec_enum");
            // Same `?`-propagation rationale as the direct-enum-param branch above: a bad
            // element used to reach `{fn_name}`'s `panic!` from inside `.map(...)`. The
            // `collect::<Result<..>>()` here is deliberately left un-`?`'d in the optional arm --
            // `?` inside a closure needs an explicit `Result` return type to type-check, so the
            // closure instead hands `.transpose()` an `Option<Result<..>>` and the single `?`
            // after it does the unwrapping at this function's own scope. ~keep
            let collect_expr = format!("values.into_iter().map(|s| {fn_name}(&s)).collect::<Result<Vec<_>, String>>()");
            if p.optional {
                pre_call_bindings.push(format!(
                    "    let {bound} = {name}.map(|values| {collect_expr}).transpose()?;"
                ));
            } else {
                pre_call_bindings.push(format!("    let {bound} = {{ let values = {name}; {collect_expr}? }};"));
            }
            if p.is_ref && !p.optional {
                return format!("&{bound}");
            }
            return bound;
        }
        if tagged_enum_names.contains(n.as_str()) {
            let native_ty = source_type(n);
            let map_expr = format!(
                "values.into_iter().map(|s| ::serde_json::from_str::<{native_ty}>(&s){redact}).collect::<Result<Vec<_>, _>>()"
            );
            let decoded = if p.optional {
                format!("{name}.map(|values| {map_expr}).transpose()")
            } else {
                format!("{{ let values = {name}; {map_expr} }}")
            };
            let bound = bind_decoded(pre_call_bindings, &name, p.is_ref && p.is_mut, &decoded);
            return match (p.is_ref, p.is_mut, p.optional) {
                (true, true, true) => format!("{bound}.as_deref_mut()"),
                (true, false, true) => format!("{bound}.as_deref()"),
                (true, true, false) => format!("&mut {bound}"),
                (true, false, false) => format!("&{bound}"),
                _ => bound,
            };
        }
    }

    if let TypeRef::Map(_, _) = &p.ty
        && p.map_is_ahash
        && p.map_key_is_cow
    {
        let bound_name = format!("__{}_ahash", p.name);
        return if p.optional && p.is_ref {
            format!("{bound_name}.as_ref()")
        } else if p.is_ref {
            format!("{bound_name}.as_ref().unwrap()")
        } else {
            bound_name
        };
    }

    if needs_json_bridge(&p.ty) && is_json_container(&p.ty) {
        return json_argument(p, &name, &redact, p.optional, pre_call_bindings);
    }

    if needs_json_bridge(&p.ty) {
        let native_ty = swift_bridge_rust_type(&p.ty);
        let decoded = format!("::serde_json::from_str::<{native_ty}>(&{name}){redact}");
        let bound = bind_decoded(pre_call_bindings, &name, false, &decoded);
        if p.is_ref {
            return format!("&{bound}");
        }
        return bound;
    }

    if let Some(argument) = duration_argument(p, &name) {
        return argument;
    }

    if matches!(p.ty, TypeRef::Path) {
        if p.optional {
            if p.is_ref {
                return format!("{name}.as_ref().map(std::path::Path::new)");
            }
            return format!("{name}.map(std::path::PathBuf::from)");
        }
        if p.is_ref {
            return format!("std::path::Path::new(&{name})");
        }
        return format!("std::path::PathBuf::from({name})");
    }

    if matches!(p.ty, TypeRef::Bytes) && p.core_wrapper == CoreWrapper::Bytes {
        return core_bytes_from_owned(&name, p.optional, p.is_ref);
    }

    if let TypeRef::Named(type_name) = &p.ty {
        if unit_enum_names.contains(type_name.as_str()) {
            return name;
        }
        if p.optional {
            if p.is_ref {
                if p.is_mut {
                    return format!("{name}.as_ref().map(|w| &mut w.0)");
                }
                return format!("{name}.as_ref().map(|w| &w.0)");
            }
            return format!("{name}.map(|w| w.0)");
        }
        if p.is_ref {
            if p.is_mut {
                return format!("&mut {name}.0");
            }
            return format!("&{name}.0");
        }
        return format!("{name}.0");
    }

    if let TypeRef::Vec(inner) = &p.ty
        && let TypeRef::Named(_) = inner.as_ref()
    {
        if p.optional {
            if p.is_ref {
                return format!(
                    "{name}.as_ref().map(|v| v.iter().map(|w| w.0.clone()).collect::<Vec<_>>()).as_deref()"
                );
            }
            return format!("{name}.map(|v| v.into_iter().map(|w| w.0).collect::<Vec<_>>())");
        }
        if p.is_ref {
            return format!("&{name}.iter().map(|w| w.0.clone()).collect::<Vec<_>>()");
        }
        return format!("{name}.into_iter().map(|w| w.0).collect::<Vec<_>>()");
    }

    if p.is_ref
        && p.vec_inner_is_ref
        && matches!(&p.ty, TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::String))
    {
        return format!("&{name}.iter().map(|s| s.as_str()).collect::<Vec<_>>()");
    }

    if let TypeRef::Primitive(_) = &p.ty {
        if p.is_ref {
            return format!("&{name}");
        }
        return name;
    }

    if !p.is_ref {
        return name;
    }
    match (&p.ty, p.optional) {
        (TypeRef::Bytes, false) => format!("&{name}"),
        (TypeRef::Char, false) => format!("{name}.chars().next().unwrap_or('\\0')"),
        (TypeRef::Char, true) => format!("{name}.as_ref().and_then(|s| s.chars().next())"),
        (TypeRef::String, false) => format!("&{name}"),
        (TypeRef::String, true) => format!("{name}.as_deref()"),
        (TypeRef::Vec(_), true) => format!("{name}.as_deref()"),
        _ => format!("&{name}"),
    }
}

pub(crate) fn emit_function_shim(f: &FunctionDef, context: &FunctionShimContext<'_>) -> anyhow::Result<String> {
    let source_crate = context.source_crate;
    let type_paths = context.type_paths;
    let unit_enum_names = context.unit_enum_names;
    let tagged_enum_names = context.tagged_enum_names;
    let no_serde_names = context.no_serde_names;
    let handle_returned_types = context.handle_returned_types;
    let capsule_types = context.capsule_types;
    let opaque_types = context.opaque_types;

    crate::codegen::mut_writeback::reject_unsupported_writeback(&f.name, &f.params, &f.return_type, opaque_types)?;
    // Only a unit-returning function with exactly one `&mut` DTO param qualifies; the
    // rejection above already ruled out every other `&mut` DTO shape. The swift-bridge
    // wrapper newtype's Swift-side identifier is the same `swift_ident(snake_case(name))`
    // used to declare and reference the parameter everywhere else in this function. ~keep
    // A data enum arrives as JSON text, so what the core wrote is in the decoded local. ~keep
    let writeback_return_expr: Option<String> =
        crate::codegen::mut_writeback::writeback_param(&f.params, &f.return_type, opaque_types).map(|p| match &p.ty {
            TypeRef::Named(n) if tagged_enum_names.contains(n.as_str()) => {
                format!("{n}::from(__{}_json)", p.name.to_snake_case())
            }
            _ => swift_ident(&p.name.to_snake_case()),
        });
    let effective_return_type: TypeRef =
        crate::codegen::mut_writeback::effective_return_type(&f.params, &f.return_type, opaque_types)
            .unwrap_or_else(|| f.return_type.clone());

    let fn_name = swift_ident(&f.name.to_snake_case());

    let all_enum_names: HashSet<&str> = unit_enum_names
        .iter()
        .chain(tagged_enum_names.iter())
        .copied()
        .collect();

    let params: Vec<String> = f
        .params
        .iter()
        .map(|p| {
            let bridge_ty = bridge_type_enum_aware_ref(&p.ty, &all_enum_names);
            let bridge_ty = if p.optional {
                format!("Option<{bridge_ty}>")
            } else {
                bridge_ty
            };
            let name = swift_ident(&p.name.to_snake_case());
            let needs_mut = p.is_ref
                && p.is_mut
                && !p.optional
                && matches!(&p.ty, TypeRef::Named(n) if !all_enum_names.contains(n.as_str()));
            if needs_mut {
                format!("mut {name}: {bridge_ty}")
            } else {
                format!("{name}: {bridge_ty}")
            }
        })
        .collect();
    let params_str = params.join(", ");

    let is_capsule_return =
        matches!(&effective_return_type, TypeRef::Named(n) if capsule_types.contains_key(n.as_str()));

    // An argument decoded from Swift's text can be rejected (see `swift_call_arg`'s `?`-based
    // pre_call_bindings). When the underlying core call is
    // already fallible (`f.error_type.is_some()`) that failure rides the existing `Result`; when
    // it is not, the shim's own return type must become `Result<_, String>` purely to carry this
    // one failure mode, or the `?` in `pre_call_bindings` has nothing to propagate into.
    //
    // An async shim carries a second, independent failure mode: the work runs as a spawned
    // task (see the `f.is_async` branch below), and the task's `JoinHandle` can resolve to a
    // `JoinError` if the task panicked or was cancelled. Unwinding across the FFI boundary is
    // undefined behavior, so that `JoinError` must also become an `Err(String)`, not a `panic!`
    // -- which means every async shim needs a `Result`-shaped return type even when the wrapped
    // core call itself is infallible and has no enum param to force one. ~keep
    let forced_fallible =
        f.is_async || forces_fallible_argument_bridge(&f.params, f.error_type.as_ref(), |n| all_enum_names.contains(n));

    let (return_ty, has_explicit_return) = if is_capsule_return {
        if f.error_type.is_some() || forced_fallible {
            (result_type("usize"), true)
        } else {
            ("usize".to_string(), true)
        }
    } else if f.error_type.is_some() {
        let ok_ty = bridge_result_ok_type_with_handles(&effective_return_type, handle_returned_types);
        if matches!(effective_return_type, TypeRef::Unit) {
            (result_type("()"), true)
        } else {
            (result_type(&ok_ty), true)
        }
    } else if forced_fallible {
        let ok_ty = bridge_result_ok_type_with_handles(&effective_return_type, handle_returned_types);
        if matches!(effective_return_type, TypeRef::Unit) {
            (result_type("()"), true)
        } else {
            (result_type(&ok_ty), true)
        }
    } else if matches!(effective_return_type, TypeRef::Unit) {
        (String::new(), false)
    } else {
        (
            bridge_type_with_handles(&effective_return_type, handle_returned_types),
            true,
        )
    };

    let mut pre_call_bindings: Vec<String> = Vec::new();

    let call_args: Vec<String> = f
        .params
        .iter()
        .map(|p| {
            if let TypeRef::Map(_, _) = &p.ty
                && p.map_is_ahash && p.map_key_is_cow {
                    let bound_name = format!("__{}_ahash", p.name);
                    let name = p.name.to_snake_case();
                    pre_call_bindings.push(format!(
                        "    let {bound_name} = {name}.map(|json_str| ::serde_json::from_str::<std::collections::HashMap<String, String>>(&json_str).map(|hm| hm.into_iter().map(|(k, v)| (std::borrow::Cow::Owned(k), serde_json::Value::String(v))).collect::<ahash::AHashMap<std::borrow::Cow<'static, str>, serde_json::Value>>())).transpose().map_err(|error| format!(\"invalid JSON for {name}: {{error}}\"))?;"
                    ));
                }
            swift_call_arg(p, unit_enum_names, tagged_enum_names, type_paths, &mut pre_call_bindings)
        })
        .collect();
    let call_args_str = call_args.join(", ");

    let resolved_path = if f.rust_path.is_empty() {
        format!("{source_crate}::{fn_name}")
    } else {
        f.rust_path.replace('-', "_")
    };
    let source_call = format!("{resolved_path}({call_args_str})");

    fn inner_named_type(ty: &TypeRef) -> Option<&str> {
        match ty {
            TypeRef::Named(n) => Some(n.as_str()),
            TypeRef::Optional(inner) | TypeRef::Vec(inner) => inner_named_type(inner),
            _ => None,
        }
    }
    if needs_json_bridge_with_handles(&f.return_type, handle_returned_types)
        && let Some(inner_name) = inner_named_type(&f.return_type)
        && (!type_paths.contains_key(inner_name) || no_serde_names.contains(inner_name))
    {
        let fn_name_snake = swift_ident(&f.name.to_snake_case());
        return Ok(format!(
            "// alef: skipped — return type `{inner_name}` is excluded from codegen (no serde derive)\n\
                     pub fn {fn_name_snake}({params_str}) -> {return_ty} {{\n    \
                     compile_error!(\"alef cannot bridge Swift return type {inner_name}; configure swift.exclude_functions for {fn_name_snake} or expose serde for the type\")\n\
                     }}\n"
        ));
    }

    // `result_ok_needs_json_bridge_with_handles` widens the plain check with the u64/i64 Result
    // gap (see its doc comment), but only when this shim's return really is a `Result<_, String>`
    // (`f.error_type.is_some()` or `forced_fallible` -- see the matching `ok_ty` computation
    // above): a bare, non-`Result` `u64`/`i64` return never reaches swift-bridge-ir's panicking
    // path and must keep its native type, not be forced through JSON. ~keep
    let is_result_return = f.error_type.is_some() || forced_fallible;
    let json_wrap_ok = if is_result_return {
        result_ok_needs_json_bridge_with_handles(&effective_return_type, handle_returned_types)
    } else {
        needs_json_bridge_with_handles(&effective_return_type, handle_returned_types)
    };

    // `all_enum_names`, not `unit_enum_names`: the discriminator here is enum-vs-struct, not
    // unit-vs-tagged. `enums::emit_enum_wrapper` emits `impl From<core> for {t}` for EVERY enum
    // (a data-carrying variant is mirrored as a fieldless one and its payload dropped), while
    // only a struct wrapper is the tuple struct `{t}(inner)` that a call `{t}(source)` needs.
    // Testing unit-ness emitted a tuple-struct call against a tagged enum in return position --
    // `E0423`. ~keep
    let wrap_named = |t: &str| -> String {
        if all_enum_names.contains(t) {
            format!("{t}::from")
        } else {
            t.to_string()
        }
    };
    let wrap_named_direct = |t: &str, source: &str| -> String {
        if all_enum_names.contains(t) {
            format!("{t}::from({source})")
        } else {
            format!("{t}({source})")
        }
    };

    enum WrapShape {
        Direct(String),
        OptMap(String),
        VecMap(String),
    }
    let wrap_shape = match &f.return_type {
        TypeRef::Named(n) => Some(WrapShape::Direct(n.clone())),
        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::Named(n) => Some(WrapShape::OptMap(n.clone())),
            _ => None,
        },
        TypeRef::Vec(inner) => match inner.as_ref() {
            TypeRef::Named(n) => Some(WrapShape::VecMap(n.clone())),
            _ => None,
        },
        _ => None,
    };
    let unwrap_return = |source: &str| apply_return_newtype(source, &f.return_newtype_wrapper, &f.return_type);
    let owned = |source: &str| owned_value(source, &f.return_type, f.returns_ref);
    let value_map_string: String = if f.return_newtype_wrapper.is_some() {
        let converted = unwrap_return("v");
        if json_wrap_ok {
            format!(".map(|v| serde_json::to_string(&({converted})).expect(\"serializable return\"))")
        } else {
            format!(".map(|v| {converted})")
        }
    } else if json_wrap_ok && owned("v").is_none() {
        ".map(|v| serde_json::to_string(&v).expect(\"serializable return\"))".to_string()
    } else {
        match &wrap_shape {
            Some(WrapShape::Direct(t)) => format!(".map({})", wrap_named(t)),
            Some(WrapShape::OptMap(t)) => format!(".map(|v| v.map({}))", wrap_named(t)),
            Some(WrapShape::VecMap(t)) => {
                if f.returns_ref {
                    format!(
                        ".map(|v| v.iter().map(|x| {}).collect::<Vec<_>>())",
                        wrap_named_direct(t, "x.clone()")
                    )
                } else {
                    format!(".map(|v| v.into_iter().map({}).collect::<Vec<_>>())", wrap_named(t))
                }
            }
            None if owned("v").is_some() => {
                let converted = owned("v").unwrap_or_default();
                if json_wrap_ok {
                    format!(".map(|v| serde_json::to_string(&({converted})).expect(\"serializable return\"))")
                } else {
                    format!(".map(|v| {converted})")
                }
            }
            None => {
                let iter_method = if f.returns_ref { "iter" } else { "into_iter" };
                match &f.return_type {
                    TypeRef::String => ".map(|s| s.to_string())".to_string(),
                    TypeRef::Path => ".map(|s| s.display().to_string())".to_string(),
                    TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::String) => {
                        format!(".map(|v| v.{iter_method}().map(|s| s.to_string()).collect::<Vec<_>>())")
                    }
                    TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Path) => {
                        format!(".map(|v| v.{iter_method}().map(|s| s.display().to_string()).collect::<Vec<_>>())")
                    }
                    _ => String::new(),
                }
            }
        }
    };
    let value_map = value_map_string.as_str();
    let direct_wrap = |source: String| -> String {
        if f.return_newtype_wrapper.is_some() {
            let converted = unwrap_return(&source);
            return if json_wrap_ok {
                format!("serde_json::to_string(&({converted})).expect(\"serializable return\")")
            } else {
                converted
            };
        }
        if json_wrap_ok {
            let value = owned(&source).unwrap_or(source);
            return format!("serde_json::to_string(&({value})).expect(\"serializable return\")");
        }
        if let Some(converted) = owned(&source) {
            return converted;
        }
        match &wrap_shape {
            Some(WrapShape::Direct(t)) => wrap_named_direct(t, &source),
            Some(WrapShape::OptMap(t)) => format!("({source}).map({})", wrap_named(t)),
            Some(WrapShape::VecMap(t)) => {
                if f.returns_ref {
                    format!(
                        "({source}).iter().map(|x| {}).collect::<Vec<_>>()",
                        wrap_named_direct(t, "x.clone()")
                    )
                } else {
                    format!("({source}).into_iter().map({}).collect::<Vec<_>>()", wrap_named(t))
                }
            }
            None => {
                let iter_method = if f.returns_ref { "iter" } else { "into_iter" };
                match &f.return_type {
                    TypeRef::String => format!("{source}.to_string()"),
                    TypeRef::Path => format!("{source}.display().to_string()"),
                    TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::String) => {
                        format!("{source}.{iter_method}().map(|s| s.to_string()).collect::<Vec<_>>()")
                    }
                    TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Path) => {
                        format!("{source}.{iter_method}().map(|s| s.display().to_string()).collect::<Vec<_>>()")
                    }
                    _ => source,
                }
            }
        }
    };
    let body = if let Some(return_expr) = &writeback_return_expr {
        crate::backends::swift::template_env::render(
            "rust_writeback_body.rs.jinja",
            crate::alef_context! {
                call => &source_call,
                is_async => f.is_async,
                has_error => f.error_type.is_some(),
                // The writeback path's own success value never needed `Ok(...)` before -- it is
                // needed only when something else forces the *shim's* return type to `Result`
                // while the core call itself stays infallible: a fallible enum param, or (see
                // `forced_fallible` above) every async shim now that a spawned task's `JoinError`
                // must surface as `Err(..)` rather than unwind across the FFI boundary. ~keep
                force_ok => forced_fallible,
                return_expr => return_expr,
            },
        )
        .trim_end()
        .to_string()
    } else if is_capsule_return {
        if f.is_async {
            if f.error_type.is_some() {
                format!("{source_call}.await.map_err(alef_bridge_error).map(|__cap| __cap.into_raw() as usize)")
            } else {
                format!("Ok({source_call}.await.into_raw() as usize)")
            }
        } else if f.error_type.is_some() {
            format!("{source_call}.map_err(alef_bridge_error).map(|__cap| __cap.into_raw() as usize)")
        } else if forced_fallible {
            format!("Ok({source_call}.into_raw() as usize)")
        } else {
            format!("{source_call}.into_raw() as usize")
        }
    } else if f.is_async {
        let mut chain = format!("{source_call}.await");
        if f.error_type.is_some() {
            chain = format!("{chain}.map_err(alef_bridge_error){value_map}");
        } else if forced_fallible {
            chain = format!("Ok({})", direct_wrap(chain));
        } else {
            chain = direct_wrap(chain);
        }
        chain
    } else if f.error_type.is_some() {
        format!("{source_call}.map_err(alef_bridge_error){value_map}")
    } else if forced_fallible {
        if matches!(f.return_type, TypeRef::Unit) {
            format!("{source_call};\n    Ok(())")
        } else {
            format!("Ok({})", direct_wrap(source_call))
        }
    } else {
        if matches!(f.return_type, TypeRef::Unit) {
            format!("{source_call};")
        } else {
            direct_wrap(source_call)
        }
    };

    let bindings_str = if !pre_call_bindings.is_empty() {
        pre_call_bindings.join("\n") + "\n    "
    } else {
        String::new()
    };

    let cfg_prefix = f.cfg.as_deref().map(|c| format!("#[cfg({c})]\n")).unwrap_or_default();

    let catch_panic = !f.is_async && (f.error_type.is_some() || forced_fallible);

    let return_annotation = if has_explicit_return {
        format!(" -> {return_ty}")
    } else {
        String::new()
    };

    if f.is_async {
        // Declared `async fn` in the matching `extern "Rust"` block, so swift-bridge emits a Swift
        // `async` function that suspends on a continuation and is resumed from the callback it
        // passes in -- no Swift thread is parked while the work runs. swift-bridge polls the
        // returned future on its own internal runtime (default 2 MiB worker stacks), which is
        // too shallow for a deep extraction future, so the real work is handed to
        // `Runtime::spawn` on the process-wide runtime (large worker stacks, see
        // `RUNTIME_STACK_SIZE_BYTES`) and this future only awaits the resulting `JoinHandle`.
        //
        // A spawned task's `JoinHandle` resolves to `Err(JoinError)` if the task panicked or
        // was cancelled; unwinding that across the FFI boundary is undefined behavior and a
        // panic inside swift-bridge's task would leave the Swift continuation unresumed forever,
        // so it is converted to an ordinary `Err(String)`. This is why `forced_fallible` above is
        // `true` for every async shim: the body this closure wraps always evaluates to
        // `Result<_, String>`, giving the join failure somewhere to land. A task panicking does
        // not poison the shared runtime or affect other in-flight or future calls -- tokio's own
        // task harness polls every spawned task inside `catch_unwind` and reports the panic
        // through that one task's `JoinHandle` only. ~keep
        Ok(crate::backends::swift::template_env::render(
            "rust_function_shim.rs.jinja",
            crate::alef_context! {
                cfg_prefix => cfg_prefix, fn_name => fn_name, params => params_str,
                return_annotation => return_annotation, bindings => bindings_str,
                body => body, is_async => true, runtime => ALEF_TOKIO_RUNTIME_ACCESSOR,
            },
        ))
    } else {
        Ok(crate::backends::swift::template_env::render(
            "rust_function_shim.rs.jinja",
            crate::alef_context! {
                cfg_prefix => cfg_prefix, fn_name => fn_name, params => params_str,
                return_annotation => return_annotation, bindings => bindings_str,
                body => body, is_async => false, catch_panic => catch_panic,
            },
        ))
    }
}

/// Snippet that resolves the process-wide tokio runtime. Emitted alongside the shim
/// functions so async wrappers can `.spawn(...)` the real work onto a large-stack worker
/// thread and await only the resulting `JoinHandle`, without rebuilding the runtime per call.
pub(crate) const ALEF_TOKIO_RUNTIME_ACCESSOR: &str = "crate::__alef_tokio_runtime()";

/// Top-of-crate snippet that defines `__alef_tokio_runtime()`, a lazily-
/// initialized process-wide multi-thread runtime. Embedded once per crate.
pub(crate) const ALEF_TOKIO_RUNTIME_DEFINITION: &str = r#"
/// Process-wide tokio runtime shared across every swift-bridge async wrapper.
///
/// alef-emitted; see shims.rs for the rationale (orphaned reqwest connection
/// pools when each call creates and drops its own current-thread runtime).
fn __alef_tokio_runtime() -> &'static ::tokio::runtime::Runtime {
    use std::sync::OnceLock;
    // 16 MiB: tokio's ~2 MB default worker stack can overflow on a deep extraction
    // future (a nested archive member, a multi-stage OCR pipeline), and a stack overflow
    // aborts the process with SIGBUS instead of raising a catchable panic.
    const RUNTIME_STACK_SIZE_BYTES: usize = 16 * 1024 * 1024;
    static RT: OnceLock<::tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        ::tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_stack_size(RUNTIME_STACK_SIZE_BYTES)
            .build()
            .expect("build process-wide alef tokio runtime")
    })
}
"#;

#[cfg(test)]
mod enum_return_tests;
#[cfg(test)]
mod tests;
