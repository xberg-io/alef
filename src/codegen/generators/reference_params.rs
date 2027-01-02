//! Parameters extendr cannot take as the binding declares them: opaque handles, which it converts to
//! a reference of the wrapper class only, and values it has no conversion for at all.

use crate::core::ir::{ParamDef, PrimitiveType, TypeRef};
use ahash::AHashSet;

/// Declare every opaque handle among `params` as a reference in `signature`, the parameter
/// declarations in the same order, and return the statements the body starts with.
///
/// An optional handle is a `Nullable`, turned back into the `Option` the call arguments are written
/// for. An `owned` body moves the handles into a `'static` future, so it clones them first.
pub(crate) fn take_by_reference(
    signature: &mut [String],
    params: &[ParamDef],
    opaque_types: &AHashSet<String>,
    owned: bool,
) -> String {
    let mut prelude = String::new();
    let mut seen_optional = false;
    for (declaration, p) in signature.iter_mut().zip(params) {
        seen_optional |= p.optional;
        if let Some(conversion) = take_as_host_value(declaration, p) {
            prelude.push_str(&conversion);
            continue;
        }
        let (ty, wrapped) = match &p.ty {
            TypeRef::Optional(inner) => (inner.as_ref(), true),
            ty => (ty, false),
        };
        let TypeRef::Named(type_name) = ty else { continue };
        if !opaque_types.contains(type_name) {
            continue;
        }
        let name = &p.name;
        if wrapped || seen_optional {
            *declaration = format!("{name}: extendr_api::Nullable<&{type_name}>");
            // `Nullable::into` asks for a conversion from an owned `Robj`, which a reference lacks. ~keep
            prelude.push_str(&format!(
                "let {name}: Option<&{type_name}> = match {name} {{ extendr_api::Nullable::NotNull(v) => Some(v), \
                 extendr_api::Nullable::Null => None }};\n    "
            ));
            if owned {
                prelude.push_str(&format!("let {name} = {name}.cloned();\n    "));
            }
        } else {
            *declaration = format!("{name}: &{type_name}");
            if owned {
                prelude.push_str(&format!("let {name} = {name}.clone();\n    "));
            }
        }
    }
    prelude
}

/// Declare a parameter extendr has no conversion for as a type it converts, and return the statement
/// that rebinds it to the declared type. A list of booleans is taken as R logicals. A list of lists
/// and a map keyed by anything but a string are taken as JSON text.
fn take_as_host_value(declaration: &mut String, p: &ParamDef) -> Option<String> {
    let (ty, wrapped) = match &p.ty {
        TypeRef::Optional(inner) => (inner.as_ref(), true),
        ty => (ty, false),
    };
    let name = &p.name;
    let declared = declaration.split_once(": ")?.1.to_string();
    let optional = p.optional || wrapped || declared.starts_with("Option<");
    let (host, convert) = host_value(ty, name)?;
    let target = declared
        .strip_prefix("Option<")
        .and_then(|inner| inner.strip_suffix('>'))
        .unwrap_or(&declared)
        .to_string();
    if optional {
        let (host, value) = optional_host_value(host, name);
        *declaration = format!("{name}: {host}");
        Some(format!(
            "let {name}: Option<{target}> = {value}.map(|value| {convert});\n    "
        ))
    } else {
        *declaration = format!("{name}: {host}");
        Some(format!(
            "let {name}: {target} = {{ let value = {name}; {convert} }};\n    "
        ))
    }
}

/// The declaration of an optional parameter of the [`host_value`] type `host`, and the expression
/// reading `name` of that type as an `Option`. extendr reads no `Option` of an R object type.
pub(crate) fn optional_host_value(host: &str, name: &str) -> (String, String) {
    if host == "String" {
        (format!("Option<{host}>"), name.to_string())
    } else {
        (
            format!("extendr_api::Nullable<{host}>"),
            format!("Option::<{host}>::from({name})"),
        )
    }
}

/// The type extendr takes a value of `ty` as when it has no conversion for `ty` itself, and the
/// expression converting `value` of that type.
pub(crate) fn host_value(ty: &TypeRef, name: &str) -> Option<(&'static str, String)> {
    match ty {
        TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Primitive(PrimitiveType::Bool)) => Some((
            "extendr_api::Logicals",
            format!(
                "value.iter().map(|flag| {{ if flag.is_na() {{ panic!(\"`{name}` must not hold NA\") }} flag.is_true() }}) \
                 .collect::<Vec<_>>()"
            ),
        )),
        TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Vec(element) if !matches!(element.as_ref(), TypeRef::Named(_))) => {
            Some(("String", from_json_text(name)))
        }
        TypeRef::Map(key, value)
            if !matches!(key.as_ref(), TypeRef::String | TypeRef::Char | TypeRef::Named(_))
                && !matches!(value.as_ref(), TypeRef::Named(_)) =>
        {
            Some(("String", from_json_text(name)))
        }
        _ => None,
    }
}

fn from_json_text(name: &str) -> String {
    format!("serde_json::from_str(&value).unwrap_or_else(|error| panic!(\"`{name}` is not valid JSON: {{error}}\"))")
}
