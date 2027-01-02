//! The core argument for a list or map parameter that crosses swift-bridge as JSON text.

use crate::core::ir::{ParamDef, TypeRef};

/// Whether `ty` is a container [`json_argument`] can decode.
pub(crate) fn is_json_container(ty: &TypeRef) -> bool {
    matches!(ty, TypeRef::Vec(_) | TypeRef::Map(_, _))
}

/// Bind `decoded`, a `Result`, before the call and return the local's name. A rejected argument is
/// returned to the host as an error.
pub(crate) fn bind_decoded(bindings: &mut Vec<String>, name: &str, mutable: bool, decoded: &str) -> String {
    let bound = format!("__{name}_json");
    let mutability = if mutable { "mut " } else { "" };
    bindings.push(format!(
        "    let {mutability}{bound} = {decoded}.map_err(|error| format!(\"invalid JSON for {name}: {{error}}\"))?;"
    ));
    bound
}

/// The core argument for a `char` or JSON value, or a list of `char`, JSON or path values, which cross
/// swift-bridge as plain strings. `None` for any other parameter.
pub(crate) fn string_argument(p: &ParamDef, name: &str, redact: &str, bindings: &mut Vec<String>) -> Option<String> {
    let (element, is_list) = match &p.ty {
        TypeRef::Vec(element) => (element.as_ref(), true),
        other => (other, false),
    };
    let one = match element {
        _ if p.sanitized => return None,
        TypeRef::Char => "value.parse::<char>()".to_string(),
        TypeRef::Json => format!("::serde_json::from_str::<::serde_json::Value>(&value){redact}"),
        TypeRef::Path if is_list => "std::path::PathBuf::from(value)".to_string(),
        _ => return None,
    };
    let bound = format!("__{name}_value");
    let rejects = !matches!(element, TypeRef::Path);
    let all = if rejects { "Result<Vec<_>, _>" } else { "Vec<_>" };
    let list = |values: &str| format!("{values}.into_iter().map(|value| {one}).collect::<{all}>()");
    let converted = match (is_list, p.optional) {
        (false, false) if matches!(element, TypeRef::Char) => format!("{name}.parse::<char>()"),
        (false, false) => format!("::serde_json::from_str::<::serde_json::Value>(&{name}){redact}"),
        (false, true) => format!("{name}.map(|value| {one}).transpose()"),
        (true, false) => list(name),
        (true, true) if rejects => format!("{name}.map(|values| {}).transpose()", list("values")),
        (true, true) => format!("{name}.map(|values| {})", list("values")),
    };
    let checked = match element {
        TypeRef::Char => format!("{converted}.map_err(|_| \"one character for {name}\".to_string())?"),
        TypeRef::Json => format!("{converted}.map_err(|error| format!(\"invalid JSON for {name}: {{error}}\"))?"),
        _ => converted,
    };
    let mutability = if p.is_mut { "mut " } else { "" };
    bindings.push(format!("    let {mutability}{bound} = {checked};"));
    Some(match (p.is_ref, p.optional) {
        (true, true) if p.is_mut && is_list => format!("{bound}.as_deref_mut()"),
        (true, true) if p.is_mut => format!("{bound}.as_mut()"),
        (true, false) if p.is_mut => format!("&mut {bound}"),
        (true, true) if is_list => format!("{bound}.as_deref()"),
        (true, true) => format!("{bound}.as_ref()"),
        (true, false) => format!("&{bound}"),
        _ => bound,
    })
}

/// Decode `name` into the type the core declares and lend it as the core does. Element types are left
/// to inference: the binding types they would name have no `Deserialize`, and an `AHashMap`, collected
/// from a `HashMap`, needs neither the `ahash` crate nor its `serde` feature.
///
/// `bound_is_option` says the shim parameter is an `Option<String>`, not the JSON text of an option.
pub(crate) fn json_argument(
    p: &ParamDef,
    name: &str,
    redact: &str,
    bound_is_option: bool,
    bindings: &mut Vec<String>,
) -> String {
    let collection = match &p.ty {
        TypeRef::Map(_, _) if p.map_is_btree && !p.map_is_ahash => "std::collections::BTreeMap<_, _>",
        TypeRef::Map(_, _) => "std::collections::HashMap<_, _>",
        _ => "Vec<_>",
    };
    let target = if p.optional && !bound_is_option {
        format!("Option<{collection}>")
    } else {
        collection.to_string()
    };
    let decode = |text: &str| format!("::serde_json::from_str::<{target}>({text}){redact}");
    let collects = matches!(p.ty, TypeRef::Map(_, _)) && p.map_is_ahash;
    let decoded = if p.optional && bound_is_option {
        format!("{name}.map(|json| {}).transpose()", decode("&json"))
    } else {
        decode(&format!("&{name}"))
    };
    let bound = bind_decoded(bindings, name, p.is_mut && !collects, &decoded);
    if !p.optional {
        let value = if collects {
            format!("{bound}.into_iter().collect()")
        } else {
            bound
        };
        return match (p.is_ref, p.is_mut) {
            (_, true) => format!("&mut {value}"),
            (true, false) => format!("&{value}"),
            _ => value,
        };
    }
    let value = if collects {
        format!("{bound}.map(|map| map.into_iter().collect())")
    } else {
        bound
    };
    let slice = matches!(p.ty, TypeRef::Vec(_));
    match (p.is_ref, p.is_mut) {
        (_, true) if slice => format!("{value}.as_deref_mut()"),
        (_, true) => format!("{value}.as_mut()"),
        (true, false) if slice => format!("{value}.as_deref()"),
        (true, false) => format!("{value}.as_ref()"),
        _ => value,
    }
}
