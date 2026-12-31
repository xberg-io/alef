use crate::backends::dart::gen_rust_crate::conversions::{Held, holds_named, needs_widening, to_frb};
use crate::backends::dart::gen_rust_crate::trait_types::checked_from_frb;
use crate::codegen::naming;
use crate::core::config::Language;
use crate::core::ir::{ApiSurface, ParamDef, TypeRef};

pub(super) fn excluded_carrier_name(type_name: &str) -> String {
    format!(
        "{}Bridge",
        naming::public_host_identifier(Language::Dart, naming::PublicIdentifierKind::Type, type_name)
    )
}

fn needs_excluded_carrier(ty: &TypeRef, excluded_type_paths: &std::collections::BTreeMap<String, String>) -> bool {
    match ty {
        TypeRef::Named(name) => excluded_type_paths.contains_key(name),
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => needs_excluded_carrier(inner, excluded_type_paths),
        TypeRef::Map(key, value) => {
            needs_excluded_carrier(key, excluded_type_paths) || needs_excluded_carrier(value, excluded_type_paths)
        }
        _ => false,
    }
}

/// Whether `ty` holds an excluded type inside an option or a container. The bare type crosses
/// through the single-value carrier paths.
fn wraps_excluded(ty: &TypeRef, excluded_type_paths: &std::collections::BTreeMap<String, String>) -> bool {
    !matches!(ty, TypeRef::Named(_)) && needs_excluded_carrier(ty, excluded_type_paths)
}

/// The statement turning a parameter holding excluded types in an option or a container into the
/// shape the callback takes, or `None` for every other parameter.
pub(super) fn carrier_param_conversion(
    p: &ParamDef,
    excluded_type_paths: &std::collections::BTreeMap<String, String>,
    fallible: bool,
) -> Option<String> {
    let flat = match &p.ty {
        TypeRef::Optional(inner) if p.optional => inner.as_ref(),
        ty => ty,
    };
    let ty = if p.optional {
        TypeRef::Optional(Box::new(flat.clone()))
    } else {
        flat.clone()
    };
    if !wraps_excluded(&ty, excluded_type_paths) {
        return None;
    }
    let name = &p.name;
    let encoded = to_carriers(&ty, name, excluded_type_paths);
    let finish = if fallible {
        "?"
    } else {
        ".expect(\"serialize excluded Dart trait bridge value\")"
    };
    Some(format!("let {name} = {encoded}{finish};"))
}

/// The suffix turning a callback result holding excluded types in an option or a container into the
/// trait's types, or `None` for every other return type.
pub(super) fn carrier_return_conversion(
    ty: &TypeRef,
    source_crate_name: &str,
    excluded_type_paths: &std::collections::BTreeMap<String, String>,
    fallible: bool,
) -> Option<String> {
    if !wraps_excluded(ty, excluded_type_paths) {
        return None;
    }
    // With an empty value the conversion reads as a suffix.
    let decoded = from_carriers(ty, "", source_crate_name, excluded_type_paths);
    let finish = if fallible {
        "?"
    } else {
        ".expect(\"deserialize excluded Dart trait bridge value\")"
    };
    Some(format!("{decoded}{finish}"))
}

/// `value`, borrowed or owned core values, as a `Result` of what the callback takes.
fn to_carriers(ty: &TypeRef, value: &str, excluded: &std::collections::BTreeMap<String, String>) -> String {
    const OK: &str = "Ok::<_, serde_json::Error>";
    if !needs_excluded_carrier(ty, excluded) {
        return format!("{OK}({})", to_frb(ty, value, Held::Borrowed));
    }
    match ty {
        TypeRef::Named(name) => format!(
            "serde_json::to_string(&{value}).map(|json| {} {{ json }})",
            excluded_carrier_name(name)
        ),
        TypeRef::Optional(inner) => format!(
            "{value}.as_ref().map(|x| {}).transpose()",
            to_carriers(inner, "x", excluded)
        ),
        TypeRef::Vec(element) => format!(
            "{value}.iter().map(|x| {}).collect::<Result<Vec<_>, _>>()",
            to_carriers(element, "x", excluded)
        ),
        TypeRef::Map(key, item) => format!(
            "{value}.iter().map(|(k, v)| {OK}(({}?, {}?)))\
             .collect::<Result<std::collections::HashMap<_, _>, _>>()",
            to_carriers(key, "k", excluded),
            to_carriers(item, "v", excluded)
        ),
        _ => format!("{OK}({value}.to_owned())"),
    }
}

/// `value`, a callback result, as a `Result` of the trait's types.
fn from_carriers(
    ty: &TypeRef,
    value: &str,
    source_crate_name: &str,
    excluded: &std::collections::BTreeMap<String, String>,
) -> String {
    const OK: &str = "Ok::<_, serde_json::Error>";
    if !needs_excluded_carrier(ty, excluded) {
        return if needs_widening(ty) || holds_named(ty) {
            format!(
                "{}.map_err(<serde_json::Error as serde::de::Error>::custom)",
                checked_from_frb(ty, value)
            )
        } else {
            format!("{OK}({value})")
        };
    }
    let convert = |ty: &TypeRef, value: &str| from_carriers(ty, value, source_crate_name, excluded);
    match ty {
        TypeRef::Named(name) => {
            let path = excluded_type_core_path(name, source_crate_name, excluded);
            let redact = crate::codegen::secret_errors::redact_serde(&path);
            format!("serde_json::from_str::<{path}>(&{value}.json){redact}")
        }
        TypeRef::Optional(inner) => format!("{value}.map(|x| {}).transpose()", convert(inner, "x")),
        TypeRef::Vec(element) => format!(
            "{value}.into_iter().map(|x| {}).collect::<Result<Vec<_>, _>>()",
            convert(element, "x")
        ),
        TypeRef::Map(key, item) => format!(
            "{value}.into_iter().map(|(k, v)| {OK}(({}?, {}?)))\
             .collect::<Result<std::collections::HashMap<_, _>, _>>()",
            convert(key, "k"),
            convert(item, "v")
        ),
        _ => format!("{OK}({value})"),
    }
}

fn replace_token(input: &str, needle: &str, replacement: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(index) = rest.find(needle) {
        let (before, after_start) = rest.split_at(index);
        out.push_str(before);
        let after = &after_start[needle.len()..];
        let before_ok = out.chars().last().is_none_or(|c| !c.is_alphanumeric() && c != '_');
        let after_ok = after.chars().next().is_none_or(|c| !c.is_alphanumeric() && c != '_');
        if before_ok && after_ok {
            out.push_str(replacement);
        } else {
            out.push_str(needle);
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Substitute excluded concrete types with JSON-backed carrier types in binding-facing
/// closure signatures. The exact type names come from the extracted API, not from
/// downstream project conventions.
pub(super) fn substitute_excluded_carriers_in_rust_type(
    rust_type: &str,
    source_crate_name: &str,
    excluded_type_paths: &std::collections::BTreeMap<String, String>,
) -> String {
    let mut rendered = rust_type.to_string();
    // Longest-path-first: the `.replace()` calls below are plain substring replacement, not
    // token-boundary aware, so when one excluded type's path is a prefix of another's (e.g.
    // `mycrate::Config` / `mycrate::ConfigBuilder`) the *order* they're substituted in decides
    // whether the longer identifier gets corrupted by a partial match on the shorter one first.
    // Processing the longest path first guarantees the longer identifier is substituted whole
    // before any shorter prefix of it can match inside it. Ties broken by name for a stable
    // order between equal-length paths. ~keep
    let mut entries: Vec<(&String, &String)> = excluded_type_paths.iter().collect();
    entries
        .sort_by(|(name_a, path_a), (name_b, path_b)| path_b.len().cmp(&path_a.len()).then_with(|| name_a.cmp(name_b)));
    for (type_name, path) in entries {
        let carrier = excluded_carrier_name(type_name);
        if !path.is_empty() {
            let normalized_path = path.replace('-', "_");
            rendered = rendered.replace(&normalized_path, &carrier);
        }
        let partial_qualified = format!("{source_crate_name}::{type_name}");
        rendered = rendered.replace(&partial_qualified, &carrier);
        rendered = replace_token(&rendered, type_name, &carrier);
    }
    rendered
}

pub(crate) fn needs_excluded_bridge_type(
    ty: &TypeRef,
    excluded_type_paths: &std::collections::BTreeMap<String, String>,
) -> bool {
    needs_excluded_carrier(ty, excluded_type_paths)
}

pub(crate) fn emit_excluded_bridge_types(out: &mut String, api: &ApiSurface) {
    let mut carriers = std::collections::BTreeSet::new();
    for trait_def in api.types.iter().filter(|t| t.is_trait) {
        for method in &trait_def.methods {
            for param in &method.params {
                collect_excluded_carriers(&param.ty, &api.excluded_type_paths, &mut carriers);
            }
            collect_excluded_carriers(&method.return_type, &api.excluded_type_paths, &mut carriers);
        }
    }
    for (type_name, carrier_name) in carriers {
        out.push_str(&crate::backends::dart::template_env::render(
            "rust_excluded_carrier.rs.jinja",
            crate::alef_context! {
                type_name => type_name.as_str(),
                carrier_name => carrier_name.as_str(),
            },
        ));
    }
}

fn collect_excluded_carriers(
    ty: &TypeRef,
    excluded_type_paths: &std::collections::BTreeMap<String, String>,
    carriers: &mut std::collections::BTreeSet<(String, String)>,
) {
    match ty {
        TypeRef::Named(name) if excluded_type_paths.contains_key(name) => {
            carriers.insert((name.clone(), excluded_carrier_name(name)));
        }
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => {
            collect_excluded_carriers(inner, excluded_type_paths, carriers)
        }
        TypeRef::Map(key, value) => {
            collect_excluded_carriers(key, excluded_type_paths, carriers);
            collect_excluded_carriers(value, excluded_type_paths, carriers);
        }
        _ => {}
    }
}

pub(super) fn excluded_type_core_path(
    name: &str,
    source_crate_name: &str,
    excluded_type_paths: &std::collections::BTreeMap<String, String>,
) -> String {
    excluded_type_paths
        .get(name)
        .filter(|p| !p.is_empty())
        .map(|p| p.replace('-', "_"))
        .unwrap_or_else(|| format!("{source_crate_name}::{name}"))
}
