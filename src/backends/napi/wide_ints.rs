//! How 64-bit integers cross the napi boundary (issues #1031, #1232, #1228).
//!
//! Every `i64`, `u64` and `usize` is declared in the binding as a generated wrapper type. The
//! wrapper validates what JavaScript passes in and, for the unsigned types, refuses to return a
//! value a JS number cannot hold exactly. With `[crates.node] u64_as_bigint` the `u64` wrapper
//! crosses as a `bigint` instead.

use crate::backends::napi::type_map::{ALEF_NAPI_UINT64, ALEF_NAPI_USIZE};
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{ApiSurface, PrimitiveType, TypeRef};

/// The `.d.ts` marker a `u64` is rewritten to when the crate opts in to `bigint`.
pub(crate) const DTS_BIGINT: &str = "AlefDtsBigInt";

pub(crate) fn u64_as_bigint(config: &ResolvedCrateConfig) -> bool {
    config.node.as_ref().is_some_and(|node| node.u64_as_bigint)
}

/// The generated wrapper definitions the binding module needs.
pub(crate) fn integer_support_def(config: &ResolvedCrateConfig) -> String {
    let unsigned = if u64_as_bigint(config) {
        "integer_uint64_bigint.rs.jinja"
    } else {
        "integer_uint64_number.rs.jinja"
    };
    [
        "integer_common.rs.jinja",
        "integer_int64.rs.jinja",
        unsigned,
        "integer_usize.rs.jinja",
    ]
    .iter()
    .map(|name| crate::backends::napi::template_env::render(name, crate::alef_context! {}))
    .collect::<Vec<_>>()
    .join("\n\n")
}

/// Whether `ty` holds a `u64` or `usize` in a position [`wrap_core_value`] can wrap.
pub(crate) fn holds_unsigned_wide(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Primitive(PrimitiveType::U64 | PrimitiveType::Usize) => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => holds_unsigned_wide(inner),
        TypeRef::Map(_, value) => holds_unsigned_wide(value),
        _ => false,
    }
}

/// Wrap a core value into its binding wrappers. `by_ref` says the expression (and every value
/// reached through it) is borrowed. Returns `None` when `ty` holds no unsigned wide integer.
pub(crate) fn wrap_core_value(expr: &str, ty: &TypeRef, by_ref: bool) -> Option<String> {
    if !holds_unsigned_wide(ty) {
        return None;
    }
    let iterate = if by_ref { "iter" } else { "into_iter" };
    Some(match ty {
        TypeRef::Primitive(primitive) => {
            let deref = if by_ref { "*" } else { "" };
            format!("{}({deref}{expr})", wrapper_name(primitive))
        }
        TypeRef::Optional(inner) => format!("{expr}.map({})", wrap_function(inner, by_ref)),
        TypeRef::Vec(inner) => format!(
            "{expr}.{iterate}().map({}).collect::<Vec<_>>()",
            wrap_function(inner, by_ref)
        ),
        TypeRef::Map(_, value) => {
            let key = if by_ref { "k.clone()" } else { "k" };
            let wrapped = wrap_core_value("v", value, by_ref)?;
            format!("{expr}.{iterate}().map(|(k, v)| ({key}, {wrapped})).collect()")
        }
        _ => return None,
    })
}

fn wrapper_name(primitive: &PrimitiveType) -> &'static str {
    if matches!(primitive, PrimitiveType::U64) {
        ALEF_NAPI_UINT64
    } else {
        ALEF_NAPI_USIZE
    }
}

/// The argument of a `map` over values of `ty`: the wrapper itself where it applies directly.
fn wrap_function(ty: &TypeRef, by_ref: bool) -> String {
    match ty {
        TypeRef::Primitive(primitive) if !by_ref => wrapper_name(primitive).to_string(),
        _ => format!(
            "|v| {}",
            wrap_core_value("v", ty, by_ref).unwrap_or_else(|| "v".to_string())
        ),
    }
}

/// An expression of type `napi::Result<()>` that fails when a `u64`/`usize` inside `expr` cannot
/// be handed to JavaScript. Callbacks check their arguments with it before converting them: a
/// failed conversion there has no error path of its own.
pub(crate) fn check_value(expr: &str, ty: &TypeRef, by_ref: bool) -> Option<String> {
    if !holds_unsigned_wide(ty) {
        return None;
    }
    Some(match ty {
        TypeRef::Primitive(primitive) => {
            let deref = if by_ref { "*" } else { "" };
            format!("{}({deref}{expr}).check()", wrapper_name(primitive))
        }
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => {
            format!("{expr}.iter().try_for_each(|v| {})", check_value("v", inner, true)?)
        }
        TypeRef::Map(_, value) => {
            format!("{expr}.values().try_for_each(|v| {})", check_value("v", value, true)?)
        }
        _ => return None,
    })
}

/// [`check_value`] over every parameter of a callback that needs it.
pub(crate) fn check_params(params: &[crate::core::ir::ParamDef]) -> Vec<String> {
    params
        .iter()
        .filter_map(|p| check_value(&p.name, &declared_type(p), p.is_ref))
        .collect()
}

/// A parameter's type with the optionality the IR carries beside it.
pub(crate) fn declared_type(param: &crate::core::ir::ParamDef) -> TypeRef {
    if param.optional && !matches!(param.ty, TypeRef::Optional(_)) {
        TypeRef::Optional(Box::new(param.ty.clone()))
    } else {
        param.ty.clone()
    }
}

/// The argument of `.map(..)` over a core result `val` whose wrapped form is `wrapped`: the
/// wrapper itself when that is all the closure would do (`clippy::redundant_closure`).
pub(crate) fn map_argument(wrapped: &str) -> String {
    match wrapped.strip_suffix("(val)") {
        Some(name) if name == ALEF_NAPI_UINT64 || name == ALEF_NAPI_USIZE => name.to_string(),
        _ => format!("|val| {wrapped}"),
    }
}

/// The `.map(..)` call itself, empty when the core result needs no conversion.
pub(crate) fn map_call(wrapped: &str) -> String {
    if wrapped == "val" {
        String::new()
    } else {
        format!(".map({})", map_argument(wrapped))
    }
}

/// The TypeScript type a wrapper or the `bigint` marker stands for.
pub(crate) fn dts_scalar(name: &str) -> Option<&'static str> {
    if name == DTS_BIGINT {
        return Some("bigint");
    }
    crate::backends::napi::type_map::is_validated_integer_wrapper(name).then_some("number")
}

/// Does the binding declare any 64-bit integer, in an input or an output position?
pub(crate) fn needs_integer_support(api: &ApiSurface) -> bool {
    fn contains(ty: &TypeRef) -> bool {
        match ty {
            TypeRef::Primitive(primitive) => {
                crate::backends::napi::type_map::validated_integer_wrapper(primitive).is_some()
            }
            TypeRef::Optional(inner) | TypeRef::Vec(inner) => contains(inner),
            TypeRef::Map(key, value) => contains(key) || contains(value),
            _ => false,
        }
    }
    let method_has = |method: &crate::core::ir::MethodDef| {
        contains(&method.return_type) || method.params.iter().any(|param| contains(&param.ty))
    };

    api.types
        .iter()
        .any(|typ| typ.fields.iter().any(|field| contains(&field.ty)) || typ.methods.iter().any(method_has))
        || api
            .functions
            .iter()
            .any(|function| contains(&function.return_type) || function.params.iter().any(|param| contains(&param.ty)))
        || api.enums.iter().any(|definition| {
            definition
                .variants
                .iter()
                .flat_map(|variant| &variant.fields)
                .any(|field| contains(&field.ty))
        })
}

/// The surface the `.d.ts` is rendered from when `u64` is exposed as `bigint`.
///
/// Serde passthrough enums keep their declaration: their values cross as raw JSON, not through
/// the wrapper.
pub(crate) fn bigint_declaration_surface(api: &ApiSurface) -> ApiSurface {
    fn rewrite(ty: &mut TypeRef) {
        match ty {
            TypeRef::Primitive(PrimitiveType::U64) => *ty = TypeRef::Named(DTS_BIGINT.to_string()),
            TypeRef::Optional(inner) | TypeRef::Vec(inner) => rewrite(inner),
            TypeRef::Map(_, value) => rewrite(value),
            _ => {}
        }
    }
    let rewrite_method = |method: &mut crate::core::ir::MethodDef| {
        rewrite(&mut method.return_type);
        method.params.iter_mut().for_each(|param| rewrite(&mut param.ty));
    };

    let mut surface = api.clone();
    for typ in &mut surface.types {
        typ.fields.iter_mut().for_each(|field| rewrite(&mut field.ty));
        typ.methods.iter_mut().for_each(rewrite_method);
    }
    for function in &mut surface.functions {
        rewrite(&mut function.return_type);
        function.params.iter_mut().for_each(|param| rewrite(&mut param.ty));
    }
    for definition in &mut surface.enums {
        if crate::backends::napi::gen_bindings::enums::is_json_passthrough_data_enum(definition, &api.types)
            && !crate::backends::napi::gen_bindings::enums::is_tagged_data_enum(definition, &api.types)
        {
            continue;
        }
        for variant in &mut definition.variants {
            variant.fields.iter_mut().for_each(|field| rewrite(&mut field.ty));
        }
    }
    surface
}
