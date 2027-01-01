//! Lists and maps of `Duration`, which a binding holds as integer milliseconds.

use crate::core::ir::TypeRef;

/// The field initializer for a container of durations, `leaf` converting the element `v`.
pub(super) fn conversion(name: &str, ty: &TypeRef, optional: bool, leaf: &str) -> Option<String> {
    let container = match ty {
        TypeRef::Optional(inner) if !optional => inner,
        other => other,
    };
    if !matches!(container, TypeRef::Vec(_) | TypeRef::Map(_, _)) || !holds_duration(ty) {
        return None;
    }
    let value = format!("val.{name}");
    Some(if optional {
        format!("{name}: {value}.map(|v| {})", mapped("v", ty, leaf))
    } else {
        format!("{name}: {}", mapped(&value, ty, leaf))
    })
}

pub(crate) fn holds_duration(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Duration => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) | TypeRef::Map(_, inner) => holds_duration(inner),
        _ => false,
    }
}

/// `value` with every `Duration` below `ty` converted by `leaf`, an expression over `v`.
pub(crate) fn mapped(value: &str, ty: &TypeRef, leaf: &str) -> String {
    match ty {
        TypeRef::Vec(inner) => format!("{value}.into_iter().map(|v| {}).collect()", mapped("v", inner, leaf)),
        TypeRef::Map(_, inner) => format!(
            "{value}.into_iter().map(|(k, v)| (k.into(), {})).collect()",
            mapped("v", inner, leaf)
        ),
        TypeRef::Optional(inner) => format!("{value}.map(|v| {})", mapped("v", inner, leaf)),
        _ if value == "v" => leaf.to_string(),
        _ => value.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::conversion;
    use crate::core::ir::TypeRef;

    #[test]
    fn a_list_or_map_of_durations_converts_each_element() {
        let list = TypeRef::Vec(Box::new(TypeRef::Duration));
        let map = TypeRef::Map(Box::new(TypeRef::String), Box::new(list.clone()));

        assert_eq!(
            conversion("delays", &list, true, "f(v)").as_deref(),
            Some("delays: val.delays.map(|v| v.into_iter().map(|v| f(v)).collect())")
        );
        assert_eq!(
            conversion("named", &map, false, "f(v)").as_deref(),
            Some(
                "named: val.named.into_iter().map(|(k, v)| (k.into(), v.into_iter().map(|v| f(v)).collect())).collect()"
            )
        );
        assert_eq!(conversion("wait", &TypeRef::Duration, false, "f(v)"), None);
    }
}
