//! Enum-valued forwarder parameter routing.
//!
//! A serde enum is not an opaque bridge type: the generated Rust shim reconstructs it from a
//! `String` (`__alef_{enum}_from_swift_string` for a fieldless enum's bare wire name,
//! `serde_json::from_str` for a data-carrying one). A facade that passed the opaque
//! `RustBridge.{Enum}` handle handed the bridge a class where it declared `String`, so the call
//! did not compile. This module owns the conversion and the type sets it needs.

use crate::backends::swift::naming::swift_rust_shim_ident as swift_ident;
use crate::core::ir::TypeRef;
use std::collections::HashSet;

/// The serde enums a forwarder parameter may reference, split by bridge form.
///
/// `all` holds every serde enum; `unit` selects the fieldless ones, which cross as their bare
/// wire name. Both empty means no enum handling.
#[derive(Clone, Copy)]
pub(in crate::backends::swift::gen_bindings) struct EnumParamTypes<'a> {
    pub all: &'a HashSet<String>,
    pub unit: &'a HashSet<String>,
}

impl EnumParamTypes<'_> {
    /// Whether `name` is an enum with data, whose Swift form is decoded from the bridge value's JSON.
    pub(super) fn is_data(&self, name: &str) -> bool {
        self.all.contains(name) && !self.unit.contains(name)
    }

    #[cfg(test)]
    pub(super) fn empty() -> Self {
        static EMPTY: std::sync::OnceLock<HashSet<String>> = std::sync::OnceLock::new();
        let empty = EMPTY.get_or_init(HashSet::new);
        Self {
            all: empty,
            unit: empty,
        }
    }
}

/// The type sets a forwarder parameter needs to choose its Swift type and conversion.
#[derive(Clone, Copy)]
pub(in crate::backends::swift::gen_bindings) struct ForwarderParamTypes<'a> {
    pub known_dto_names: &'a HashSet<String>,
    pub owned_vector_types: &'a HashSet<String>,
    pub enums: EnumParamTypes<'a>,
}

/// A Swift expression evaluating to the wire string of one enum value.
///
/// A fieldless serde enum is emitted as `String`-backed `RawRepresentable`, and its `rawValue` is
/// the serde wire name the shim's `from_swift_string` matches. A data-carrying enum has no raw
/// value; its `Codable` encoding is the JSON `serde_json::from_str` consumes.
fn enum_wire_value_expr(expr: &str, unit: bool) -> String {
    if unit {
        format!("{expr}.rawValue")
    } else {
        format!("String(data: JSONEncoder().encode({expr}), encoding: .utf8) ?? \"null\"")
    }
}

/// The Swift `enum_name` value of the data enum the bridge handed back as `local`. The bridge class
/// holds the Rust value, and its `to_string()` is the JSON the Swift enum decodes.
pub(in crate::backends::swift::gen_bindings) fn data_enum_from_bridge(enum_name: &str, local: &str) -> String {
    format!("try JSONDecoder().decode({enum_name}.self, from: Data({local}.to_string().toString().utf8))")
}

/// The suffix that turns a bridged `Option<enum>` or `Vec<enum>` value into the Swift enum values.
/// The bridge hands back `RustBridge` handles, whose `to_string()` is the wire name of a fieldless
/// enum and the JSON of a data enum.
pub(in crate::backends::swift::gen_bindings) fn enum_container_suffix(
    ty: &TypeRef,
    enums: EnumParamTypes<'_>,
) -> Option<String> {
    let (TypeRef::Optional(inner) | TypeRef::Vec(inner)) = ty else {
        return None;
    };
    let TypeRef::Named(name) = inner.as_ref() else {
        return None;
    };
    if !enums.all.contains(name) {
        return None;
    }
    let text = if enums.unit.contains(name) {
        "JSONEncoder().encode($0.to_string().toString())"
    } else {
        "Data($0.to_string().toString().utf8)"
    };
    let name = swift_ident(name);
    Some(format!(
        ".map {{ try JSONDecoder().decode({name}.self, from: {text}) }}"
    ))
}

/// The conversion line that turns a map or nested list argument into the JSON text the bridge takes.
pub(super) fn json_param_conversion(swift_param_name: &str, local: &str, optional: bool) -> String {
    let value = if optional { "$0" } else { swift_param_name };
    let text = format!("RustString(String(decoding: try JSONEncoder().encode({value}), as: UTF8.self))");
    if optional {
        format!("let {local} = try {swift_param_name}.map {{ {text} }}")
    } else {
        format!("let {local} = {text}")
    }
}

/// The conversion line that turns an enum or enum-vector argument into the bridge's string form.
pub(super) fn enum_param_conversion(
    swift_param_name: &str,
    local: &str,
    vec: bool,
    optional: bool,
    unit: bool,
) -> String {
    if vec {
        let push = if unit {
            "__alefVec.push(value: RustString(item.rawValue))".to_string()
        } else {
            "let data = try JSONEncoder().encode(item); __alefVec.push(value: RustString(String(data: data, encoding: .utf8) ?? \"null\"))".to_string()
        };
        if optional {
            let try_kw = if unit { "" } else { "try " };
            format!(
                "let {local} = {try_kw}{swift_param_name}.map {{ items -> RustVec<RustString> in let __alefVec = RustVec<RustString>(); for item in items {{ {push} }}; return __alefVec }}"
            )
        } else if unit {
            format!(
                "let {local}: RustVec<RustString> = {{ let __alefVec = RustVec<RustString>(); for item in {swift_param_name} {{ {push} }}; return __alefVec }}()"
            )
        } else {
            format!(
                "let {local}: RustVec<RustString> = try {{ let __alefVec = RustVec<RustString>(); for item in {swift_param_name} {{ {push} }}; return __alefVec }}()"
            )
        }
    } else {
        let value = enum_wire_value_expr("$0", unit);
        if optional {
            let try_kw = if unit { "" } else { "try " };
            // The outer `try` does not reach into the closure. ~keep
            format!("let {local} = {try_kw}{swift_param_name}.map {{ RustString({try_kw}{value}) }}")
        } else if unit {
            format!("let {local} = RustString({swift_param_name}.rawValue)")
        } else {
            format!(
                "let {local} = RustString(try {})",
                enum_wire_value_expr(swift_param_name, unit)
            )
        }
    }
}
