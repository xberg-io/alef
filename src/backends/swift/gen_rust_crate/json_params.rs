//! The core argument for a list or map parameter that crosses swift-bridge as JSON text.

use crate::core::ir::{ParamDef, TypeRef};

/// Whether `ty` is a container [`json_argument`] can decode.
pub(crate) fn is_json_container(ty: &TypeRef) -> bool {
    matches!(ty, TypeRef::Vec(_) | TypeRef::Map(_, _))
}

/// Decode `name` into the type the core declares and lend it as the core does. Element types are left
/// to inference: the binding types they would name have no `Deserialize`, and an `AHashMap`, collected
/// from a `HashMap`, needs neither the `ahash` crate nor its `serde` feature.
///
/// `bound_is_option` says the shim parameter is an `Option<String>`, not the JSON text of an option.
pub(crate) fn json_argument(p: &ParamDef, name: &str, redact: &str, bound_is_option: bool) -> String {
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
    let decode =
        |text: &str| format!("::serde_json::from_str::<{target}>({text}){redact}.expect(\"valid JSON for {name}\")");
    let collects = matches!(p.ty, TypeRef::Map(_, _)) && p.map_is_ahash;
    let rebuild = |map: String| {
        if collects {
            format!("{map}.into_iter().collect()")
        } else {
            map
        }
    };
    if !p.optional {
        let value = rebuild(decode(&format!("&{name}")));
        return match (p.is_ref, p.is_mut) {
            (_, true) => format!("&mut {value}"),
            (true, false) => format!("&{value}"),
            _ => value,
        };
    }
    let decoded = if bound_is_option {
        format!("{name}.map(|json| {})", decode("&json"))
    } else {
        decode(&format!("&{name}"))
    };
    let value = if collects {
        format!("{decoded}.map(|map| {})", rebuild("map".to_string()))
    } else {
        decoded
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
