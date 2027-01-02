use crate::backends::php::type_map::PhpMapper;
use crate::codegen::conversions::containers::{Ints, converts_elements, mapped as mapped_elements, rekeyed};
use crate::codegen::conversions::helpers::map_holds_named;
use crate::codegen::generators::binding_helpers::map_argument;
use crate::codegen::generators::binding_helpers::opaque_optional_arg;
use crate::codegen::generators::core_bytes_from_owned;
use crate::codegen::naming::to_php_name;
use crate::codegen::shared::binding_fields;
use crate::codegen::type_mapper::TypeMapper;
use crate::core::ir::{CoreWrapper, ParamDef, PrimitiveType, TypeRef};
use ahash::AHashSet;

use super::primitives::{core_prim_str, needs_i64_cast};
use super::text_args::{json_argument, json_list_as_text, text_element_argument};
use crate::codegen::checked_int::{checked_int_expr, checked_millis_expr};

/// Return true if any field of the type (recursively through Optional/Vec) is a Named type
/// that is an enum. PHP maps enum Named types to String, so From/Into impls would need
/// From<String> for the core enum which doesn't exist -- skip generation for such types.
/// Check if a TypeRef references any type in the given set (transitively through containers).
pub(crate) fn references_named_type(ty: &crate::core::ir::TypeRef, names: &AHashSet<String>) -> bool {
    use crate::core::ir::TypeRef;
    match ty {
        TypeRef::Named(name) => names.contains(name.as_str()),
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => references_named_type(inner, names),
        TypeRef::Map(k, v) => references_named_type(k, names) || references_named_type(v, names),
        _ => false,
    }
}

/// True when a param's binding→core conversion can fail (emits `return Err(...)`), which forces
/// the enclosing function to return `PhpResult<T>` even if the core function is infallible.
///
/// This is the case for `Vec<StructType>` params: the PHP array is decoded element-by-element via
/// `FromZval`, and a non-convertible element triggers `return Err(...)` (see
/// `php_vec_named_struct_let_binding.jinja`). `Vec<enum>` (string round-trip) and `Vec<opaque>` do
/// not fail this way.
///
/// Also the case for a bare `Json` param: it crosses the FFI boundary as a `String` (see
/// `gen_php_function_params`'s `Json` arm), decoded back via `serde_json::from_str`, which fails
/// on malformed input (see `representable_field_init` in `types/structs/constructor_init.rs`,
/// the constructor-specific caller this predicate exists for). `p.ty` is already the UNWRAPPED
/// type for an optional field (the extractor's `optional: true` + bare `ty` convention), so this
/// covers `Option<Json>` too without a separate check.
pub(crate) fn param_conversion_is_fallible(
    p: &crate::core::ir::ParamDef,
    opaque_types: &AHashSet<String>,
    enum_names: &AHashSet<String>,
) -> bool {
    use crate::core::ir::TypeRef;
    if nested_vec_plain_struct_name(&p.ty, opaque_types, enum_names).is_some() {
        return true;
    }
    if let TypeRef::Vec(inner) = &p.ty
        && let TypeRef::Named(name) = inner.as_ref()
    {
        return !opaque_types.contains(name.as_str()) && !enum_names.contains(name.as_str());
    }
    matches!(p.ty, TypeRef::Json) || map_holds_named(&p.ty)
}

/// The class name of a map value that is a plain struct or a list of them, and whether it is a list.
fn struct_map_value<'a>(
    value: &'a TypeRef,
    opaque_types: &AHashSet<String>,
    enum_names: &AHashSet<String>,
) -> Option<(&'a str, bool)> {
    let (element, in_list) = match value {
        TypeRef::Vec(element) => (element.as_ref(), true),
        other => (other, false),
    };
    match element {
        TypeRef::Named(name) if !opaque_types.contains(name) && !enum_names.contains(name) => Some((name, in_list)),
        _ => None,
    }
}

/// The conversion of the key `k` from the `i64` PHP holds it as. `None` for a key that needs none.
fn checked_key(primitive: &PrimitiveType, name: &str) -> Option<String> {
    use PrimitiveType::{Bool, F32, F64, I64};
    (!matches!(primitive, Bool | I64 | F32 | F64)).then(|| {
        checked_int_expr(
            "k",
            crate::codegen::conversions::helpers::core_prim_str(primitive),
            name,
        )
    })
}

/// The argument for a map of named values. An array of `#[php_class]` objects is decoded into a map of
/// borrowed objects, each cloned into the core's type; enum values arrive as strings and are decoded
/// like an enum parameter.
fn named_value_map_argument(
    p: &crate::core::ir::ParamDef,
    php_name: &str,
    opaque_types: &AHashSet<String>,
    enum_names: &AHashSet<String>,
) -> Option<String> {
    let TypeRef::Map(key, value) = &p.ty else {
        return None;
    };
    let (element, in_list) = match value.as_ref() {
        TypeRef::Vec(element) => (element.as_ref(), true),
        other => (other, false),
    };
    let TypeRef::Named(name) = element else {
        return None;
    };
    if p.sanitized || p.newtype_wrapper.is_some() || opaque_types.contains(name) {
        return None;
    }
    let mut decoded = p.clone();
    decoded.name = php_name.to_string();
    let element_expr = if enum_names.contains(name) {
        super::required_enum_expr(name, php_name)
    } else {
        let class = format!("ext_php_rs::types::ClassRef<{name}>");
        let class = if in_list { format!("Vec<{class}>") } else { class };
        let keyed_by = match key.as_ref() {
            TypeRef::Primitive(primitive) if checked_key(primitive, &p.name).is_some() => "i64",
            _ => "String",
        };
        let decode = format!("std::collections::HashMap::<{keyed_by}, {class}>::try_from");
        let refuse = format!(
            "map_err(|e| PhpException::from_message(format!(\"invalid `{}`: {{e}}\")))?",
            p.name
        );
        decoded.name = if p.optional {
            format!("{php_name}.map({decode}).transpose().{refuse}")
        } else {
            format!("{decode}({php_name}).{refuse}")
        };
        format!("{php_name}.clone().into()")
    };
    // PHP holds every integer key as `i64`, so each is range-checked before the values are read. ~keep
    if let TypeRef::Primitive(primitive) = key.as_ref()
        && let Some(checked) = checked_key(primitive, &p.name)
    {
        let rekey = format!("into_iter().map(|(k, v)| ({checked}, v)).collect::<std::collections::HashMap<_, _>>()");
        decoded.name = if p.optional {
            format!("{}.map(|m| m.{rekey})", decoded.name)
        } else {
            format!("{}.{rekey}", decoded.name)
        };
    }
    // The element binding takes the parameter's name, so an enum's decode error names it.
    let value_expr = if in_list {
        format!("v.into_iter().map(|{php_name}| {element_expr}).collect()")
    } else {
        format!("{{ let {php_name} = v; {element_expr} }}")
    };
    Some(crate::codegen::generators::map_values_argument(
        &decoded,
        &value_expr,
        false,
    ))
}

/// The argument for a map of `Json` or bytes with integer keys PHP holds as `i64`.
fn rekeyed_argument(p: &ParamDef, php_name: &str, enum_names: &AHashSet<String>) -> Option<String> {
    let ty = if p.optional {
        TypeRef::Optional(Box::new(p.ty.clone()))
    } else {
        p.ty.clone()
    };
    let ints = Ints::ToCore(&p.name, Some(enum_names));
    let mut rekeyed_param = p.clone();
    rekeyed_param.name = enum_keyed_json(p, php_name, enum_names, ints).or_else(|| rekeyed(php_name, &ty, ints))?;
    map_argument(&rekeyed_param, &rekeyed_param.name, true).or_else(|| {
        let borrow = if p.is_ref { "&" } else { "" };
        Some(format!("{borrow}{}", rekeyed_param.name))
    })
}

/// A map of JSON values keyed by a unit enum, which PHP holds as its wire string, with the keys
/// decoded. The values are converted as for any other map of JSON values.
fn enum_keyed_json(p: &ParamDef, php_name: &str, enum_names: &AHashSet<String>, ints: Ints) -> Option<String> {
    let TypeRef::Map(key, value) = &p.ty else {
        return None;
    };
    let keyed_by_enum = matches!(key.as_ref(), TypeRef::Named(name) if enum_names.contains(name));
    if !keyed_by_enum || !matches!(value.as_ref(), TypeRef::Json) {
        return None;
    }
    // A core `BTreeMap` asks its key only to be `Ord`. ~keep
    let map = if p.map_is_btree { "BTreeMap" } else { "HashMap" };
    let entries = format!(
        "into_iter().map(|(k, v)| ({}, v)).collect::<std::collections::{map}<_, _>>()",
        ints.key(key)
    );
    Some(if p.optional {
        format!("{php_name}.map(|m| m.{entries})")
    } else {
        format!("{php_name}.{entries}")
    })
}

/// The argument for a list or map whose elements PHP holds as another type: a `Duration` as integer
/// milliseconds and the integers of a map as `i64`. The collected type is named where the core signature cannot supply it through a borrow.
fn container_argument(p: &ParamDef, php_name: &str, enum_names: &AHashSet<String>) -> Option<String> {
    let turbofish = match &p.ty {
        TypeRef::Vec(_) => "::<Vec<_>>",
        TypeRef::Map(_, _) if p.map_is_btree => "::<std::collections::BTreeMap<_, _>>",
        // The binding crate names no `ahash` type, so the core signature has to supply it. ~keep
        TypeRef::Map(_, _) if p.map_is_ahash => "",
        TypeRef::Map(_, _) => "::<std::collections::HashMap<_, _>>",
        _ => return None,
    };
    let ints = Ints::ToCore(&p.name, Some(enum_names));
    let converts = converts_elements(&p.ty, ints) || holds_wide_list(&p.ty);
    if !converts || map_holds_named(&p.ty) || p.sanitized || p.newtype_wrapper.is_some() {
        return None;
    }
    let value = if p.optional { "v" } else { php_name };
    let converted = mapped_elements(value, &p.ty, &checked_millis_expr("v", &p.name), ints);
    let converted = format!("{}.collect{turbofish}()", converted.strip_suffix(".collect()")?);
    let borrow = match (p.is_ref, p.is_mut) {
        (_, true) => "&mut ",
        (true, false) => "&",
        _ => "",
    };
    Some(if !p.optional {
        format!("{borrow}{converted}")
    } else {
        let lend = match (&p.ty, p.is_ref, p.is_mut) {
            (TypeRef::Vec(_), _, true) => ".as_deref_mut()",
            (TypeRef::Vec(_), true, false) => ".as_deref()",
            (_, _, true) => ".as_mut()",
            (_, true, false) => ".as_ref()",
            _ => "",
        };
        format!("{php_name}.map(|v| {converted}){lend}")
    })
}

/// Whether `ty` is a list, possibly nested, of integers PHP holds as `i64`.
fn holds_wide_list(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Optional(inner) => holds_wide_list(inner),
        TypeRef::Vec(inner) => match inner.as_ref() {
            TypeRef::Primitive(primitive) => needs_i64_cast(primitive),
            inner => holds_wide_list(inner),
        },
        _ => false,
    }
}

/// The struct name of a `Vec<Vec<Struct>>` type whose element is a plain `#[php_class]` struct
/// (not opaque, not an enum). ext-php-rs has no `FromZval` impl for a nested `Vec` of such a
/// class, so the parameter is taken as a `ZendHashTable` of `ZendHashTable` rows and decoded
/// per element.
pub(crate) fn nested_vec_plain_struct_name<'a>(
    ty: &'a TypeRef,
    opaque_types: &AHashSet<String>,
    enum_names: &AHashSet<String>,
) -> Option<&'a str> {
    if let TypeRef::Vec(outer) = ty
        && let TypeRef::Vec(inner) = outer.as_ref()
        && let TypeRef::Named(name) = inner.as_ref()
        && !opaque_types.contains(name.as_str())
        && !enum_names.contains(name.as_str())
    {
        return Some(name.as_str());
    }
    None
}

/// Decode the JSON text a PHP caller passes for a `Json` parameter. Text that does not parse is
/// refused with an error that names the parameter; it never reaches the core call as a default
/// value. The `?` needs a wrapper that returns `PhpResult`: see [`has_json_param`].
pub(crate) fn php_json_decode_expr(php_name: &str, param: &str, optional: bool) -> String {
    let refuse = format!("map_err(|e| PhpException::from_message(format!(\"invalid JSON in `{param}`: {{e}}\")))?");
    if optional {
        format!("{php_name}.as_deref().map(serde_json::from_str).transpose().{refuse}")
    } else {
        format!("serde_json::from_str(&{php_name}).{refuse}")
    }
}

/// True when a parameter is decoded in the wrapper body, from JSON text or from a PHP array of
/// objects, so the wrapper must return `PhpResult`.
pub(crate) fn has_json_param(params: &[crate::core::ir::ParamDef]) -> bool {
    params
        .iter()
        .any(|p| matches!(p.ty, TypeRef::Json) || map_holds_named(&p.ty))
}

/// Wrap a body that cannot fail so far in `Ok`, for a wrapper whose JSON decoding can fail.
pub(crate) fn wrap_body_in_ok(body: &str) -> String {
    format!("Ok({{\n    {body}\n    }})")
}

pub(crate) fn has_enum_named_field(typ: &crate::core::ir::TypeDef, enum_names: &AHashSet<String>) -> bool {
    fn type_ref_has_enum_named(ty: &crate::core::ir::TypeRef, enum_names: &AHashSet<String>) -> bool {
        use crate::core::ir::TypeRef;
        match ty {
            TypeRef::Named(name) => enum_names.contains(name.as_str()),
            TypeRef::Optional(inner) | TypeRef::Vec(inner) => type_ref_has_enum_named(inner, enum_names),
            TypeRef::Map(k, v) => type_ref_has_enum_named(k, enum_names) || type_ref_has_enum_named(v, enum_names),
            _ => false,
        }
    }
    binding_fields(&typ.fields).any(|f| type_ref_has_enum_named(&f.ty, enum_names))
}

/// Generate PHP-specific function parameter list.
/// Non-opaque Named types use `&T` (the `php_impl` macro accepts a `&T` parameter for a
/// `#[php_class]` type; 0.17 decodes its `FromZval` through `ClassRef<T>`, not an owned `T`).
/// Vec<NonOpaqueCustomType> also needs &Vec<T> since the elements are php_class types.
/// Bridge type aliases (like VisitorHandle) are mapped to raw PHP object types `&mut ZendObject`.
pub(crate) fn gen_php_function_params(
    params: &[crate::core::ir::ParamDef],
    mapper: &PhpMapper,
    opaque_types: &AHashSet<String>,
    bridge_type_aliases: &AHashSet<String>,
) -> String {
    params
        .iter()
        .map(|p| {
            let as_text = json_list_as_text(&p.ty);
            let base_ty = mapper.map_type(as_text.as_ref().unwrap_or(&p.ty));
            let ty = match &p.ty {
                TypeRef::Named(name) => {
                    if bridge_type_aliases.contains(name.as_str()) {
                        if p.optional {
                            "Option<&mut ext_php_rs::types::ZendObject>".to_string()
                        } else {
                            "&mut ext_php_rs::types::ZendObject".to_string()
                        }
                    } else if mapper.enum_names.contains(name.as_str()) {
                        if p.optional {
                            format!("Option<{base_ty}>")
                        } else {
                            base_ty
                        }
                    } else if p.optional {
                        format!("Option<&{base_ty}>")
                    } else {
                        format!("&{base_ty}")
                    }
                }
                TypeRef::Vec(inner) => {
                    // Vec<T> when T is a #[php_class] type. Use &ZendHashTable instead and
                    if nested_vec_plain_struct_name(&p.ty, opaque_types, &mapper.enum_names).is_some() {
                        if p.optional {
                            "Option<&ext_php_rs::types::ZendHashTable>".to_string()
                        } else {
                            "&ext_php_rs::types::ZendHashTable".to_string()
                        }
                    } else if let TypeRef::Named(name) = inner.as_ref() {
                        if !opaque_types.contains(name.as_str()) && !mapper.enum_names.contains(name.as_str()) {
                            if p.optional {
                                "Option<&ext_php_rs::types::ZendHashTable>".to_string()
                            } else {
                                "&ext_php_rs::types::ZendHashTable".to_string()
                            }
                        } else {
                            if p.optional {
                                format!("Option<{base_ty}>")
                            } else {
                                base_ty
                            }
                        }
                    } else {
                        if p.optional {
                            format!("Option<{base_ty}>")
                        } else {
                            base_ty
                        }
                    }
                }
                TypeRef::Bytes => {
                    if p.optional {
                        "Option<PhpBytes>".to_string()
                    } else {
                        "PhpBytes".to_string()
                    }
                }
                // A `#[php_class]` converts from PHP by reference only, so the array is decoded in the body. ~keep
                TypeRef::Map(_, value) if struct_map_value(value, opaque_types, &mapper.enum_names).is_some() => {
                    if p.optional {
                        "Option<&ext_php_rs::types::ZendHashTable>".to_string()
                    } else {
                        "&ext_php_rs::types::ZendHashTable".to_string()
                    }
                }
                // ext-php-rs decodes no `serde_json::Value`, so JSON map values arrive as strings. ~keep
                TypeRef::Map(key, value) if matches!(value.as_ref(), TypeRef::Json) => {
                    let map = mapper.map(&mapper.map_type(key), "String");
                    if p.optional { format!("Option<{map}>") } else { map }
                }
                TypeRef::Map(_, value)
                    if p.map_is_ahash && p.map_key_is_cow && matches!(value.as_ref(), TypeRef::String) =>
                {
                    if p.optional {
                        "Option<std::collections::HashMap<String, String>>".to_string()
                    } else {
                        "std::collections::HashMap<String, String>".to_string()
                    }
                }
                TypeRef::Json => {
                    if p.optional {
                        "Option<String>".to_string()
                    } else {
                        "String".to_string()
                    }
                }
                _ => {
                    if p.optional {
                        format!("Option<{base_ty}>")
                    } else {
                        base_ty
                    }
                }
            };
            format!("{}: {}", to_php_name(&p.name), ty)
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Generate PHP-specific call arguments.
/// Non-opaque Named types are passed as `&T`, so we clone before `.into()`.
/// Handles i64->usize/u64 casts for primitive types that need conversion.
fn php_core_bytes_argument(php_name: &str, p: &ParamDef) -> String {
    let owned = if p.optional {
        format!("{php_name}.map(|b| b.0)")
    } else {
        format!("{php_name}.0")
    };
    core_bytes_from_owned(&owned, p.optional, p.is_ref)
}

fn php_newtype_argument(php_name: &str, p: &ParamDef) -> Option<String> {
    crate::codegen::generators::binding_helpers::apply_param_newtype_argument(php_name, p, false)
}

/// The argument for a map keyed or valued by newtypes: the map converted as one of the wrapped types,
/// then each newtype put back around it.
fn newtype_map_argument(
    p: &ParamDef,
    opaque_types: &AHashSet<String>,
    enum_names: &AHashSet<String>,
) -> Option<String> {
    if !matches!(p.ty, TypeRef::Map(_, _)) || p.newtype_wrapper.is_none() {
        return None;
    }
    let mut plain = p.clone();
    plain.newtype_wrapper = None;
    plain.is_ref = false;
    plain.is_mut = false;
    let converted = gen_php_call_args(&[plain], opaque_types, enum_names);
    crate::codegen::generators::binding_helpers::apply_param_newtype_argument(&converted, p, false)
}

pub(crate) fn gen_php_call_args(
    params: &[crate::core::ir::ParamDef],
    opaque_types: &AHashSet<String>,
    enum_names: &AHashSet<String>,
) -> String {
    gen_php_call_args_vec(params, opaque_types, enum_names).join(", ")
}

/// Per-parameter form of [`gen_php_call_args`]. Use this when each expression must be paired with its
/// source param (e.g. building `field: <expr>` core struct-literals) so there is no need to re-split a
/// comma-joined string — some expressions (`Map`/`BTreeMap`) contain top-level commas.
pub(crate) fn gen_php_call_args_vec(
    params: &[crate::core::ir::ParamDef],
    opaque_types: &AHashSet<String>,
    enum_names: &AHashSet<String>,
) -> Vec<String> {
    params
        .iter()
        .map(|p| {
            let argument = (|| {
                let php_name = to_php_name(&p.name);
                if let Some(argument) = crate::codegen::str_slices::str_slice_argument(p, &php_name) {
                    return argument;
                }
                if let Some(argument) = newtype_map_argument(p, opaque_types, enum_names) {
                    return argument;
                }
                if let Some(converted) = php_newtype_argument(&php_name, p) {
                    return converted;
                }
                if let Some(argument) = container_argument(p, &php_name, enum_names) {
                    return argument;
                }
                if let Some(argument) = named_value_map_argument(p, &php_name, opaque_types, enum_names) {
                    return argument;
                }
                if let Some(argument) = rekeyed_argument(p, &php_name, enum_names) {
                    return argument;
                }
                if let Some(argument) = map_argument(p, &php_name, true) {
                    return argument;
                }
                if let Some(argument) = text_element_argument(p, &php_name) {
                    return argument;
                }
                match &p.ty {
                    TypeRef::Primitive(prim) if needs_i64_cast(prim) => {
                        let core_ty = core_prim_str(prim);
                        if p.optional {
                            format!("{php_name}.map(|v| {})", checked_int_expr("v", core_ty, &p.name))
                        } else {
                            checked_int_expr(&php_name, core_ty, &p.name)
                        }
                    }
                    TypeRef::Named(name) if opaque_types.contains(name.as_str()) => {
                        if p.optional {
                            opaque_optional_arg(&php_name, p)
                        } else {
                            format!("&{php_name}.inner")
                        }
                    }
                    TypeRef::Named(name) if enum_names.contains(name.as_str()) => {
                        if p.optional {
                            super::optional_enum_expr(name, &php_name)
                        } else {
                            super::required_enum_expr(name, &php_name)
                        }
                    }
                    TypeRef::Named(_) => {
                        if p.optional {
                            format!("{php_name}.map(|v| v.clone().into())")
                        } else {
                            format!("{php_name}.clone().into()")
                        }
                    }
                    TypeRef::String | TypeRef::Char => {
                        if p.optional {
                            if p.is_ref {
                                format!("{php_name}.as_deref()")
                            } else {
                                php_name
                            }
                        } else if p.is_ref {
                            format!("&{php_name}")
                        } else {
                            php_name
                        }
                    }
                    TypeRef::Path => {
                        if p.optional {
                            if p.is_ref {
                                format!("{php_name}.as_deref().map(std::path::Path::new)")
                            } else {
                                format!("{php_name}.map(std::path::PathBuf::from)")
                            }
                        } else if p.is_ref {
                            format!("std::path::Path::new(&{php_name})")
                        } else {
                            format!("std::path::PathBuf::from({php_name})")
                        }
                    }
                    TypeRef::Bytes if p.core_wrapper == CoreWrapper::Bytes => php_core_bytes_argument(&php_name, p),
                    TypeRef::Bytes => {
                        if p.optional {
                            if p.is_ref {
                                format!("{php_name}.as_ref().map(|s| &s.0[..])")
                            } else {
                                format!("{php_name}.map(|b| b.0)")
                            }
                        } else if p.is_ref {
                            format!("&{php_name}.0[..]")
                        } else {
                            format!("{php_name}.0")
                        }
                    }
                    TypeRef::Vec(inner) => {
                        if let TypeRef::Named(name) = inner.as_ref() {
                            if !opaque_types.contains(name.as_str()) {
                                if p.is_ref {
                                    if p.optional {
                                        format!("{php_name}_core.as_ref().map(|v| &v[..])")
                                    } else {
                                        format!("&{php_name}_core")
                                    }
                                } else {
                                    format!("{php_name}_core")
                                }
                            } else {
                                if p.optional {
                                    if p.is_ref {
                                        format!("{php_name}.as_deref()")
                                    } else {
                                        php_name
                                    }
                                } else if p.is_ref {
                                    format!("&{php_name}[..]")
                                } else {
                                    php_name
                                }
                            }
                        } else {
                            if p.optional {
                                if p.is_ref {
                                    format!("{php_name}.as_deref()")
                                } else {
                                    php_name
                                }
                            } else if p.is_ref {
                                format!("&{php_name}[..]")
                            } else {
                                php_name
                            }
                        }
                    }
                    TypeRef::Map(_, _) if p.map_is_btree => {
                        let collect = "iter().map(|(k, v)| (k.clone(), v.clone()))\
                        .collect::<std::collections::BTreeMap<_, _>>()";
                        if p.optional {
                            format!("{php_name}.as_ref().map(|m| m.{collect})")
                        } else if p.is_ref {
                            format!("&{php_name}.{collect}")
                        } else {
                            format!("{php_name}.{collect}")
                        }
                    }
                    TypeRef::Duration => {
                        if p.optional {
                            format!("{php_name}.map(|v| {})", checked_millis_expr("v", &p.name))
                        } else {
                            checked_millis_expr(&php_name, &p.name)
                        }
                    }
                    TypeRef::Json => json_argument(p, &php_name),
                    _ => php_name,
                }
            })();
            crate::codegen::borrow_shapes::rewrap(p, opaque_types, argument)
        })
        .collect::<Vec<_>>()
}

/// Generate let bindings for non-opaque Named params in free functions.
/// Creates `let {name}_core: {core_import}::{TypeName} = {name}.clone().into();`
/// so the function body can pass `&{name}_core` instead of `{name}.clone().into()`.
/// Also handles Vec<NonOpaqueCustomType> by iterating PHP arrays and extracting each element.
pub(crate) fn gen_php_named_let_bindings(
    params: &[crate::core::ir::ParamDef],
    opaque_types: &AHashSet<String>,
    enum_names: &AHashSet<String>,
    core_import: &str,
    type_paths: Option<&std::collections::HashMap<String, String>>,
) -> String {
    let mut out = String::new();

    for p in params {
        let php_param_name = to_php_name(&p.name);
        match &p.ty {
            TypeRef::Named(name) if !opaque_types.contains(name.as_str()) && enum_names.contains(name.as_str()) => {
                out.push_str(&crate::backends::php::template_env::render(
                    "php_named_enum_serde_let_binding.jinja",
                    crate::alef_context! {
                        decode_expr => if p.optional {
                            super::optional_enum_expr(name, &php_param_name)
                        } else {
                            super::required_enum_expr(name, &php_param_name)
                        },
                        php_name => &php_param_name,
                        core_path => crate::codegen::generators::type_paths::resolve_type_path_opt(name, core_import, type_paths),
                        is_optional => p.optional,
                        is_mut => p.is_ref && p.is_mut,
                    },
                ));
            }
            TypeRef::Named(name) if !opaque_types.contains(name.as_str()) => {
                out.push_str(&crate::backends::php::template_env::render(
                    "php_named_let_binding.jinja",
                    crate::alef_context! {
                        php_name => &php_param_name,
                        core_import => core_import,
                        core_path => crate::codegen::generators::type_paths::resolve_type_path_opt(name, core_import, type_paths),
                        type_name => name.as_str(),
                        is_optional => p.optional,
                        is_mut => p.is_mut,
                    },
                ));
            }
            TypeRef::Vec(inner) => {
                if let Some(name) = nested_vec_plain_struct_name(&p.ty, opaque_types, enum_names) {
                    out.push_str(&crate::backends::php::template_env::render(
                        "php_vec_vec_named_struct_let_binding.jinja",
                        crate::alef_context! {
                            php_name => &php_param_name,
                            core_path => crate::codegen::generators::type_paths::resolve_type_path_opt(name, core_import, type_paths),
                            struct_name => name,
                            is_optional => p.optional,
                            to_core => true,
                        },
                    ));
                } else if let TypeRef::Named(name) = inner.as_ref() {
                    if !opaque_types.contains(name.as_str()) {
                        if enum_names.contains(name.as_str()) {
                            out.push_str(&crate::backends::php::template_env::render(
                                "php_let_binding_vec_named.jinja",
                                crate::alef_context! {
                                    pname => php_param_name.as_str(),
                                    core_path => crate::codegen::generators::type_paths::resolve_type_path_opt(name, core_import, type_paths),
                                    decode => super::enum_params::required_enum_expr(name, "item"),
                                    is_optional => p.optional,
                                },
                            ));
                        } else {
                            out.push_str(&crate::backends::php::template_env::render(
                                "php_vec_named_struct_let_binding.jinja",
                                crate::alef_context! {
                                    php_name => &php_param_name,
                                    core_import => core_import,
                                    struct_name => name,
                                    is_optional => p.optional,
                                    to_core => true,
                                },
                            ));
                        }
                    }
                } else if matches!(inner.as_ref(), TypeRef::String) && p.sanitized && p.original_type.is_some() {
                    out.push_str(&crate::backends::php::template_env::render(
                        "php_sanitized_vec_let_binding.jinja",
                        crate::alef_context! {
                            php_name => &php_param_name,
                            original_type => &p.original_type,
                            is_optional => p.optional,
                        },
                    ));
                }
            }
            _ => {}
        }
    }
    out
}

/// Generate call args using pre-bound let bindings for non-opaque Named params.
pub(crate) fn gen_php_call_args_with_let_bindings(
    params: &[crate::core::ir::ParamDef],
    opaque_types: &AHashSet<String>,
    enum_names: &AHashSet<String>,
    mutex_types: &AHashSet<String>,
) -> String {
    gen_php_call_args_with_let_bindings_vec(params, opaque_types, enum_names, mutex_types).join(", ")
}

/// Per-parameter form of [`gen_php_call_args_with_let_bindings`]. Use this when each expression must
/// be paired with its source param (e.g. building `field: <expr>` core struct-literals) so there is
/// no need to re-split a comma-joined string — some expressions (`Map`/`BTreeMap`) contain top-level
/// commas.
pub(crate) fn gen_php_call_args_with_let_bindings_vec(
    params: &[crate::core::ir::ParamDef],
    opaque_types: &AHashSet<String>,
    enum_names: &AHashSet<String>,
    mutex_types: &AHashSet<String>,
) -> Vec<String> {
    params
        .iter()
        .map(|p| {
            let argument = (|| {
                let php_name = to_php_name(&p.name);
                if let Some(argument) = crate::codegen::str_slices::str_slice_argument(p, &php_name) {
                    return argument;
                }
                if let Some(argument) = newtype_map_argument(p, opaque_types, enum_names) {
                    return argument;
                }
                if let Some(converted) = php_newtype_argument(&php_name, p) {
                    return converted;
                }
                if let Some(argument) = container_argument(p, &php_name, enum_names) {
                    return argument;
                }
                if let Some(argument) = named_value_map_argument(p, &php_name, opaque_types, enum_names) {
                    return argument;
                }
                if let Some(argument) = rekeyed_argument(p, &php_name, enum_names) {
                    return argument;
                }
                if let Some(argument) = map_argument(p, &php_name, true) {
                    return argument;
                }
                if let Some(argument) = text_element_argument(p, &php_name) {
                    return argument;
                }
                match &p.ty {
                    TypeRef::Primitive(prim) if needs_i64_cast(prim) => {
                        let core_ty = core_prim_str(prim);
                        if p.optional {
                            format!("{php_name}.map(|v| {})", checked_int_expr("v", core_ty, &p.name))
                        } else {
                            checked_int_expr(&php_name, core_ty, &p.name)
                        }
                    }
                    TypeRef::Named(name) if opaque_types.contains(name.as_str()) => {
                        let is_mutex = mutex_types.contains(name.as_str());
                        if p.optional {
                            if p.is_mut && is_mutex {
                                format!("{php_name}.as_ref().map(|v| &mut *v.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner))")
                            } else {
                                opaque_optional_arg(&php_name, p)
                            }
                        } else if p.is_mut && is_mutex {
                            format!("&mut *{php_name}.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)")
                        } else {
                            format!("&{php_name}.inner")
                        }
                    }
                    TypeRef::Named(_) => {
                        if p.is_ref {
                            if p.optional {
                                if p.is_mut {
                                    format!("{php_name}_core.as_mut()")
                                } else {
                                    format!("{php_name}_core.as_ref()")
                                }
                            } else if p.is_mut {
                                format!("&mut {php_name}_core")
                            } else {
                                format!("&{php_name}_core")
                            }
                        } else {
                            format!("{php_name}_core")
                        }
                    }
                    TypeRef::String | TypeRef::Char => {
                        if p.optional {
                            if p.is_ref {
                                format!("{php_name}.as_deref()")
                            } else {
                                php_name
                            }
                        } else if p.is_ref {
                            format!("&{php_name}")
                        } else {
                            php_name
                        }
                    }
                    TypeRef::Path => {
                        if p.optional {
                            if p.is_ref {
                                format!("{php_name}.as_deref().map(std::path::Path::new)")
                            } else {
                                format!("{php_name}.map(std::path::PathBuf::from)")
                            }
                        } else if p.is_ref {
                            format!("std::path::Path::new(&{php_name})")
                        } else {
                            format!("std::path::PathBuf::from({php_name})")
                        }
                    }
                    TypeRef::Bytes if p.core_wrapper == CoreWrapper::Bytes => php_core_bytes_argument(&php_name, p),
                    TypeRef::Bytes => {
                        if p.optional {
                            if p.is_ref {
                                format!("{php_name}.as_ref().map(|s| &s.0[..])")
                            } else {
                                format!("{php_name}.map(|b| b.0)")
                            }
                        } else if p.is_ref {
                            format!("&{php_name}.0[..]")
                        } else {
                            format!("{php_name}.0")
                        }
                    }
                    TypeRef::Vec(inner) => {
                        let uses_binding = if let TypeRef::Named(name) = inner.as_ref() {
                            !opaque_types.contains(name.as_str())
                        } else {
                            false
                        };
                        let uses_sanitized_binding =
                            matches!(inner.as_ref(), TypeRef::String) && p.sanitized && p.original_type.is_some();

                        if uses_binding || uses_sanitized_binding {
                            if p.is_ref {
                                if p.optional {
                                    format!("{php_name}_core.as_ref().map(|v| &v[..])")
                                } else {
                                    format!("&{php_name}_core")
                                }
                            } else {
                                format!("{php_name}_core")
                            }
                        } else {
                            if p.optional {
                                if p.is_ref {
                                    format!("{php_name}.as_deref()")
                                } else {
                                    php_name
                                }
                            } else if p.is_ref {
                                format!("&{php_name}[..]")
                            } else {
                                php_name
                            }
                        }
                    }
                    TypeRef::Map(_, _) if p.map_is_btree => {
                        let collect = "iter().map(|(k, v)| (k.clone(), v.clone()))\
                        .collect::<std::collections::BTreeMap<_, _>>()";
                        if p.optional {
                            format!("{php_name}.as_ref().map(|m| m.{collect})")
                        } else if p.is_ref {
                            format!("&{php_name}.{collect}")
                        } else {
                            format!("{php_name}.{collect}")
                        }
                    }
                    TypeRef::Map(_, _) => {
                        if p.optional {
                            if p.is_ref {
                                format!("{php_name}.as_ref()")
                            } else {
                                php_name
                            }
                        } else if p.is_ref {
                            format!("&{php_name}")
                        } else {
                            php_name
                        }
                    }
                    TypeRef::Duration => {
                        if p.optional {
                            format!("{php_name}.map(|v| {})", checked_millis_expr("v", &p.name))
                        } else {
                            checked_millis_expr(&php_name, &p.name)
                        }
                    }
                    TypeRef::Json => json_argument(p, &php_name),
                    _ => php_name,
                }
            })();
            crate::codegen::borrow_shapes::rewrap(p, opaque_types, argument)
        })
        .collect::<Vec<_>>()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn optional_handle(original_type: Option<&str>) -> Vec<ParamDef> {
        vec![ParamDef {
            name: "handle".to_string(),
            ty: TypeRef::Named("Foo".to_string()),
            optional: true,
            is_ref: true,
            original_type: original_type.map(str::to_string),
            ..ParamDef::default()
        }]
    }

    fn call_args(params: &[ParamDef]) -> [String; 2] {
        let empty = AHashSet::new();
        let opaque = AHashSet::from_iter(["Foo".to_string()]);
        [
            gen_php_call_args(params, &opaque, &empty),
            gen_php_call_args_with_let_bindings(params, &opaque, &empty, &empty),
        ]
    }

    #[test]
    fn should_reborrow_through_the_arc_for_an_optional_borrowed_handle() {
        assert_eq!(
            call_args(&optional_handle(None)),
            ["handle.as_ref().map(|v| &*v.inner)"; 2]
        );
    }

    #[test]
    fn should_pass_the_arc_itself_for_an_optional_borrowed_arc() {
        let params = optional_handle(Some("Option<&Arc<Foo>>"));
        assert_eq!(call_args(&params), ["handle.as_ref().map(|v| &v.inner)"; 2]);
    }
}
