//! Lists and maps whose elements a binding holds as another type: a `Duration` as integer
//! milliseconds, and for some hosts the integers of a map as `i64`.

use super::ConversionConfig;
use super::helpers::{core_prim_str, needs_i64_cast};
use crate::codegen::checked_int::checked_int_expr;
use crate::core::ir::{PrimitiveType, TypeRef};
use ahash::AHashSet;

/// How the integers of a map cross: as the core declares them, or, for a host that holds every map
/// key and every `u64` and `usize` as `i64`, range-checked towards one side. The name is that of the
/// value an error reports.
#[derive(Clone, Copy)]
pub(crate) enum Ints<'a> {
    Kept,
    ToCore(&'a str, Enums<'a>),
    FromCore(&'a str, Enums<'a>),
}

/// The unit enums the host holds as their wire strings.
pub(crate) type Enums<'a> = Option<&'a AHashSet<String>>;

impl<'a> Ints<'a> {
    pub(super) fn to_core(name: &'a str, config: &ConversionConfig<'a>) -> Self {
        if config.map_integers_as_i64 {
            Self::ToCore(name, config.enum_string_names)
        } else {
            Self::Kept
        }
    }

    pub(super) fn from_core(name: &'a str, config: &ConversionConfig<'a>) -> Self {
        if config.map_integers_as_i64 {
            Self::FromCore(name, config.enum_string_names)
        } else {
            Self::Kept
        }
    }

    /// The checked conversion of `value`, which the core holds as `primitive`.
    fn checked(self, value: &str, primitive: &PrimitiveType) -> Option<String> {
        match self {
            Self::Kept => None,
            Self::ToCore(name, _) => Some(checked_int_expr(value, core_prim_str(primitive), name)),
            Self::FromCore(name, _) => Some(checked_int_expr(value, "i64", name)),
        }
    }

    /// The conversion of `value`, a unit enum on one side of the map and a string on the other.
    fn enum_side(self, value: &str, ty: &TypeRef) -> Option<String> {
        let TypeRef::Named(enum_name) = ty else {
            return None;
        };
        let holds = |enums: Enums| enums.is_some_and(|enums| enums.contains(enum_name));
        match self {
            Self::ToCore(name, enums) if holds(enums) => Some(format!(
                "serde_json::from_value(serde_json::Value::String({value})).unwrap_or_else(|_| panic!(\"`{name}` is not a valid {enum_name}\"))"
            )),
            Self::FromCore(_, enums) if holds(enums) => Some(format!(
                "serde_json::to_value({value}).ok().and_then(|s| s.as_str().map(String::from)).unwrap_or_default()"
            )),
            _ => None,
        }
    }

    /// The expression converting the key `k` of a map keyed by `key`.
    pub(crate) fn key(self, key: &TypeRef) -> String {
        match key {
            TypeRef::Primitive(primitive) if is_recast_key(primitive) => self.checked("k", primitive),
            _ => self.enum_side("k", key),
        }
        .unwrap_or_else(|| "k.into()".to_string())
    }

    /// Whether `ty` holds a map with an integer this host holds as another type. A map holding
    /// `Json` or bytes has its own conversion.
    fn recasts(self, ty: &TypeRef) -> bool {
        fn has_map(ty: &TypeRef) -> bool {
            match ty {
                TypeRef::Map(key, value) => has_recast_map(key, value),
                TypeRef::Optional(inner) | TypeRef::Vec(inner) => has_map(inner),
                _ => false,
            }
        }
        !matches!(self, Self::Kept) && has_map(ty) && !has_own_conversion(ty)
    }

    /// Whether the map value `ty` holds an integer this host holds as another type.
    fn recasts_value(self, ty: &TypeRef) -> bool {
        !matches!(self, Self::Kept) && has_wide(ty) && !has_own_conversion(ty)
    }
}

/// Whether `ty` holds a map whose conversion to `i64` can reject a value: one keyed by, or holding, a
/// `u64`, `usize` or `isize`.
pub(crate) fn holds_wide_map(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => holds_wide_map(inner),
        TypeRef::Map(key, value) => has_wide(key) || has_wide(value) || holds_wide_map(value),
        _ => false,
    }
}

fn has_own_conversion(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Json | TypeRef::Bytes => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) | TypeRef::Map(_, inner) => has_own_conversion(inner),
        _ => false,
    }
}

fn has_wide(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Primitive(primitive) => needs_i64_cast(primitive),
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => has_wide(inner),
        TypeRef::Map(key, value) => has_recast_map(key, value),
        _ => false,
    }
}

fn has_recast_map(key: &TypeRef, value: &TypeRef) -> bool {
    matches!(key, TypeRef::Primitive(primitive) if is_recast_key(primitive)) || has_wide(value)
}

fn is_recast_key(primitive: &PrimitiveType) -> bool {
    !matches!(
        primitive,
        PrimitiveType::Bool | PrimitiveType::I64 | PrimitiveType::F32 | PrimitiveType::F64
    )
}

/// The conversion of one side of a map, held in `var` (`k` or `v`), when it holds an integer this
/// host holds as another type.
pub(super) fn recast_side(var: &str, ty: &TypeRef, ints: Ints) -> Option<String> {
    match ty {
        TypeRef::Primitive(primitive) if var == "k" => {
            is_recast_key(primitive).then(|| ints.checked(var, primitive))?
        }
        _ if var == "v" && ints.recasts_value(ty) => Some(mapped(var, ty, var, ints)),
        _ => None,
    }
}

/// `source`, holding `ty`, with the keys of its maps recast, for a map of `Json` or bytes: its values
/// have a conversion of their own, which then applies unchanged. `None` when nothing needs recasting.
pub(crate) fn rekeyed(source: &str, ty: &TypeRef, ints: Ints) -> Option<String> {
    match ty {
        _ if matches!(ints, Ints::Kept) => None,
        TypeRef::Optional(inner) => rekeyed("v", inner, ints).map(|inner| format!("{source}.map(|v| {inner})")),
        TypeRef::Vec(inner) => {
            rekeyed("v", inner, ints).map(|inner| format!("{source}.into_iter().map(|v| {inner}).collect::<Vec<_>>()"))
        }
        TypeRef::Map(key, value) if has_own_conversion(value) => {
            let key = match key.as_ref() {
                TypeRef::Primitive(primitive) if is_recast_key(primitive) => ints.checked("k", primitive),
                _ => None,
            };
            let value = rekeyed("v", value, ints);
            if key.is_none() && value.is_none() {
                return None;
            }
            let (key, value) = (key.as_deref().unwrap_or("k"), value.as_deref().unwrap_or("v"));
            Some(format!(
                "{source}.into_iter().map(|(k, v)| ({key}, {value})).collect::<std::collections::HashMap<_, _>>()"
            ))
        }
        _ => None,
    }
}

/// [`rekeyed`] for a field, whose `optional` flag stands for an `Option` around `ty`.
pub(crate) fn rekeyed_field(source: &str, ty: &TypeRef, optional: bool, ints: Ints) -> Option<String> {
    match ty {
        TypeRef::Optional(_) => rekeyed(source, ty, ints),
        _ if optional => rekeyed(source, &TypeRef::Optional(Box::new(ty.clone())), ints),
        _ => rekeyed(source, ty, ints),
    }
}

/// Whether the elements of the list or map `ty` need converting one by one.
pub(crate) fn converts_elements(ty: &TypeRef, ints: Ints) -> bool {
    holds_duration(ty) || ints.recasts(ty)
}

/// [`conversion`] to the core type, decoding first where `config` holds the container as a
/// `JsValue` or as JSON text. `None` also for a map held as `Debug` text, which has its own arm.
pub(super) fn to_core(
    name: &str,
    ty: &TypeRef,
    optional: bool,
    leaf: &str,
    config: &ConversionConfig,
) -> Option<String> {
    let converted = conversion(name, ty, optional, leaf, Ints::to_core(name, config))?;
    let value = format!("val.{name}");
    if config.map_uses_jsvalue && held_as_jsvalue(ty) {
        let body = |ty: &TypeRef| mapped("v", ty, leaf, Ints::Kept);
        return Some(match ty {
            _ if optional => format!(
                "{name}: {value}.as_ref().and_then(|v| {}).map(|v| {})",
                decoded("v", ty),
                body(ty)
            ),
            TypeRef::Optional(inner) => format!(
                "{name}: {value}.as_ref().and_then(|v| {}).map(|v| {})",
                decoded("v", inner),
                body(inner)
            ),
            _ => format!(
                "{name}: {{ let v = &{value}; {} }}.map(|v| {}).unwrap_or_default()",
                decoded("v", ty),
                body(ty)
            ),
        });
    }
    if holds_map(ty) && config.map_flatten_to_string {
        let decode = |value: &str, map: &TypeRef| {
            let TypeRef::Map(_, inner) = map else {
                return value.to_string();
            };
            let text = format!("serde_json::from_str::<{}>(&{value}).unwrap_or_default()", repr(map));
            format!(
                "{text}.into_iter().map(|(k, v)| (k.into(), {})).collect()",
                mapped("v", inner, leaf, Ints::Kept)
            )
        };
        return Some(field(name, ty, optional, |value, ty| {
            through_maps(value, ty, leaf, &decode)
        }));
    }
    (!(holds_map(ty) && config.map_as_string)).then_some(converted)
}

/// [`conversion`] from the core type, encoding afterwards where `config` holds the container as a
/// `JsValue` or as JSON text.
pub(super) fn from_core(
    name: &str,
    ty: &TypeRef,
    optional: bool,
    leaf: &str,
    config: &ConversionConfig,
) -> Option<String> {
    let converted = conversion(name, ty, optional, leaf, Ints::from_core(name, config))?;
    if config.map_uses_jsvalue && held_as_jsvalue(ty) {
        let value = format!("val.{name}");
        let encode = |value: &str, ty: &TypeRef| {
            format!(
                "{{ let v: {} = {}; serde_json::to_string(&v).ok().and_then(|s| js_sys::JSON::parse(&s).ok()) }}",
                repr(ty),
                mapped(value, ty, leaf, Ints::Kept)
            )
        };
        return Some(match ty {
            _ if optional => format!("{name}: {value}.and_then(|v| {})", encode("v", ty)),
            TypeRef::Optional(inner) => format!("{name}: {value}.and_then(|v| {})", encode("v", inner)),
            _ => {
                let encoded = encode(&value, ty);
                let encoded = encoded.strip_suffix(" }").unwrap_or(&encoded);
                format!("{name}: {encoded}.unwrap_or(JsValue::NULL) }}")
            }
        });
    }
    if holds_map(ty) && config.map_flatten_to_string {
        let encode = |value: &str, map: &TypeRef| {
            format!(
                "{{ let v: {} = {}; serde_json::to_string(&v).unwrap_or_default() }}",
                repr(map),
                mapped(value, map, leaf, Ints::Kept)
            )
        };
        return Some(field(name, ty, optional, |value, ty| {
            through_maps(value, ty, leaf, &encode)
        }));
    }
    (!(holds_map(ty) && config.map_as_string)).then_some(converted)
}

fn field(name: &str, ty: &TypeRef, optional: bool, render: impl Fn(&str, &TypeRef) -> String) -> String {
    let value = format!("val.{name}");
    if optional {
        format!("{name}: {value}.map(|v| {})", render("v", ty))
    } else {
        format!("{name}: {}", render(&value, ty))
    }
}

/// [`mapped`] with each outermost map handed to `map` whole.
fn through_maps(value: &str, ty: &TypeRef, leaf: &str, map: &dyn Fn(&str, &TypeRef) -> String) -> String {
    match ty {
        TypeRef::Map(_, _) => map(value, ty),
        TypeRef::Vec(inner) => format!(
            "{value}.into_iter().map(|v| {}).collect()",
            through_maps("v", inner, leaf, map)
        ),
        TypeRef::Optional(inner) => format!("{value}.map(|v| {})", through_maps("v", inner, leaf, map)),
        _ => mapped(value, ty, leaf, Ints::Kept),
    }
}

/// The shapes wasm-bindgen has no ABI for: a map, and a list of lists, maps or options.
fn held_as_jsvalue(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Map(_, _) => true,
        TypeRef::Vec(inner) => matches!(
            inner.as_ref(),
            TypeRef::Vec(_) | TypeRef::Map(_, _) | TypeRef::Optional(_)
        ),
        TypeRef::Optional(inner) => held_as_jsvalue(inner),
        _ => false,
    }
}

fn holds_map(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Map(_, _) => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => holds_map(inner),
        _ => false,
    }
}

/// An `Option` of the representation of `ty` read out of the `JsValue` behind `value`.
fn decoded(value: &str, ty: &TypeRef) -> String {
    format!("serde_wasm_bindgen::from_value::<{}>({value}.clone()).ok()", repr(ty))
}

/// `ty` with milliseconds for its durations, as the other side of the binding writes it.
fn repr(ty: &TypeRef) -> String {
    match ty {
        TypeRef::Duration => "u64".to_string(),
        TypeRef::Vec(inner) => format!("Vec<{}>", repr(inner)),
        TypeRef::Optional(inner) => format!("Option<{}>", repr(inner)),
        TypeRef::Map(key, value) => {
            let key = match key.as_ref() {
                TypeRef::String | TypeRef::Char | TypeRef::Path => "String".to_string(),
                TypeRef::Primitive(primitive) => core_prim_str(primitive).to_string(),
                _ => "_".to_string(),
            };
            format!("std::collections::HashMap<{key}, {}>", repr(value))
        }
        _ => "_".to_string(),
    }
}

/// The field initializer for a container of durations, `leaf` converting the element `v`.
pub(super) fn conversion(name: &str, ty: &TypeRef, optional: bool, leaf: &str, ints: Ints) -> Option<String> {
    let container = match ty {
        TypeRef::Optional(inner) if !optional => inner,
        other => other,
    };
    if !matches!(container, TypeRef::Vec(_) | TypeRef::Map(_, _)) || !converts_elements(ty, ints) {
        return None;
    }
    let value = format!("val.{name}");
    Some(if optional {
        format!("{name}: {value}.map(|v| {})", mapped("v", ty, leaf, ints))
    } else {
        format!("{name}: {}", mapped(&value, ty, leaf, ints))
    })
}

/// [`conversion`] for a method receiver, which reads the field off a borrowed `self`.
pub(crate) fn from_self(name: &str, ty: &TypeRef, optional: bool, leaf: &str, ints: Ints) -> Option<String> {
    let value = format!("self.{name}.clone()");
    // The binding holds one `Option` where an optionalized core field has two. ~keep
    if optional && let TypeRef::Optional(inner) = ty {
        return from_self(name, &TypeRef::Optional(inner.clone()), false, leaf, ints)
            .map(|expr| format!("({expr}).map(Some)"));
    }
    let converted = conversion(name, ty, optional, leaf, ints)?;
    let converted = converted.strip_prefix(&format!("{name}: "))?;
    Some(converted.replacen(&format!("val.{name}"), &value, 1))
}

pub(crate) fn holds_duration(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Duration => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) | TypeRef::Map(_, inner) => holds_duration(inner),
        _ => false,
    }
}

/// `value` with every `Duration` below `ty` converted by `leaf`, an expression over `v`.
pub(crate) fn mapped(value: &str, ty: &TypeRef, leaf: &str, ints: Ints) -> String {
    match ty {
        TypeRef::Vec(inner) => format!(
            "{value}.into_iter().map(|v| {}).collect()",
            mapped("v", inner, leaf, ints)
        ),
        TypeRef::Map(key, inner) => format!(
            "{value}.into_iter().map(|(k, v)| ({}, {})).collect()",
            ints.key(key),
            mapped("v", inner, leaf, ints)
        ),
        TypeRef::Optional(inner) => format!("{value}.map(|v| {})", mapped("v", inner, leaf, ints)),
        TypeRef::Duration if value == "v" => leaf.to_string(),
        // Only reached inside a container that is converted, where a wide integer or a struct ~keep
        // differs between the two sides. ~keep
        TypeRef::Primitive(primitive) if value == "v" && needs_i64_cast(primitive) => {
            ints.checked(value, primitive).unwrap_or_else(|| value.to_string())
        }
        TypeRef::Named(_) if value == "v" && !matches!(ints, Ints::Kept) => {
            ints.enum_side(value, ty).unwrap_or_else(|| "v.into()".to_string())
        }
        _ => value.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::{Ints, conversion};
    use crate::codegen::conversions::{ConversionConfig, field_conversion_from_core_cfg, field_conversion_to_core_cfg};
    use crate::core::ir::TypeRef;

    fn durations_map() -> TypeRef {
        TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::Duration))
    }

    fn nested_durations() -> TypeRef {
        TypeRef::Vec(Box::new(TypeRef::Vec(Box::new(TypeRef::Duration))))
    }

    fn from_core(ty: &TypeRef, optional: bool, config: &ConversionConfig) -> String {
        field_conversion_from_core_cfg("x", ty, optional, false, &ahash::AHashSet::new(), config)
    }

    #[test]
    fn a_jsvalue_container_of_durations_is_decoded_before_it_is_converted() {
        let wasm = ConversionConfig {
            map_uses_jsvalue: true,
            ..Default::default()
        };

        assert_eq!(
            field_conversion_to_core_cfg("x", &durations_map(), false, &wasm),
            "x: { let v = &val.x; \
             serde_wasm_bindgen::from_value::<std::collections::HashMap<String, u64>>(v.clone()).ok() }\
             .map(|v| v.into_iter().map(|(k, v)| (k.into(), std::time::Duration::from_millis(v))).collect())\
             .unwrap_or_default()"
        );
        assert_eq!(
            field_conversion_to_core_cfg("x", &nested_durations(), true, &wasm),
            "x: val.x.as_ref().and_then(|v| serde_wasm_bindgen::from_value::<Vec<Vec<u64>>>(v.clone()).ok())\
             .map(|v| v.into_iter().map(|v| v.into_iter().map(|v| std::time::Duration::from_millis(v)).collect())\
             .collect())"
        );
        assert_eq!(
            from_core(&durations_map(), false, &wasm),
            "x: { let v: std::collections::HashMap<String, u64> = \
             val.x.into_iter().map(|(k, v)| (k.into(), v.as_millis() as u64)).collect(); \
             serde_json::to_string(&v).ok().and_then(|s| js_sys::JSON::parse(&s).ok()).unwrap_or(JsValue::NULL) }"
        );
        assert!(
            from_core(&nested_durations(), true, &wasm).starts_with("x: val.x.and_then(|v| { let v: Vec<Vec<u64>> = "),
            "{}",
            from_core(&nested_durations(), true, &wasm)
        );
    }

    #[test]
    fn a_duration_map_held_as_json_text_round_trips_through_it() {
        let magnus = ConversionConfig {
            map_flatten_to_string: true,
            ..Default::default()
        };

        assert_eq!(
            field_conversion_to_core_cfg("x", &durations_map(), false, &magnus),
            "x: serde_json::from_str::<std::collections::HashMap<String, u64>>(&val.x).unwrap_or_default()\
             .into_iter().map(|(k, v)| (k.into(), std::time::Duration::from_millis(v))).collect()"
        );
        assert_eq!(
            from_core(&durations_map(), true, &magnus),
            "x: val.x.map(|v| { let v: std::collections::HashMap<String, u64> = \
             v.into_iter().map(|(k, v)| (k.into(), v.as_millis() as u64)).collect(); \
             serde_json::to_string(&v).unwrap_or_default() })"
        );
    }

    #[test]
    fn an_optionalized_optional_list_of_durations_is_wrapped_once_more() {
        let ty = TypeRef::Optional(Box::new(TypeRef::Vec(Box::new(TypeRef::Duration))));

        assert_eq!(
            field_conversion_to_core_cfg("x", &ty, true, &ConversionConfig::default()),
            "x: (val.x.map(|v| v.into_iter().map(|v| std::time::Duration::from_millis(v)).collect())).map(Some)"
        );
    }

    #[test]
    fn a_list_or_map_of_durations_converts_each_element() {
        let list = TypeRef::Vec(Box::new(TypeRef::Duration));
        let map = TypeRef::Map(Box::new(TypeRef::String), Box::new(list.clone()));

        assert_eq!(
            conversion("delays", &list, true, "f(v)", Ints::Kept).as_deref(),
            Some("delays: val.delays.map(|v| v.into_iter().map(|v| f(v)).collect())")
        );
        assert_eq!(
            conversion("named", &map, false, "f(v)", Ints::Kept).as_deref(),
            Some(
                "named: val.named.into_iter().map(|(k, v)| (k.into(), v.into_iter().map(|v| f(v)).collect())).collect()"
            )
        );
        assert_eq!(conversion("wait", &TypeRef::Duration, false, "f(v)", Ints::Kept), None);
    }

    /// The text assertions above cannot see a type the compiler cannot infer, so each conversion is
    /// built and run, both ways, against stand-ins for the two JS crates.
    #[test]
    fn held_containers_of_durations_compile_and_round_trip() {
        use crate::test_support::cargo_artifacts::{add_dependency_search_paths, dependency_rlibs};

        let map = durations_map();
        let lists = TypeRef::Vec(Box::new(map.clone()));
        let optional_map = TypeRef::Optional(Box::new(map.clone()));
        let std_map = "std::collections::HashMap<String, Duration>";
        let wasm = ConversionConfig {
            map_uses_jsvalue: true,
            ..Default::default()
        };
        let magnus = ConversionConfig {
            map_flatten_to_string: true,
            ..Default::default()
        };
        let text = |held: &str| format!("JsValue({held:?}.to_string())");
        let cases = [
            (&wasm, &map, false, "JsValue", std_map.to_string(), text(r#"{"a":3}"#)),
            (
                &wasm,
                &map,
                true,
                "Option<JsValue>",
                format!("Option<{std_map}>"),
                format!("Some({})", text(r#"{"a":3}"#)),
            ),
            (
                &wasm,
                &optional_map,
                false,
                "Option<JsValue>",
                format!("Option<{std_map}>"),
                format!("Some({})", text(r#"{"a":3}"#)),
            ),
            (
                &wasm,
                &nested_durations(),
                false,
                "JsValue",
                "Vec<Vec<Duration>>".to_string(),
                text("[[3]]"),
            ),
            (
                &wasm,
                &lists,
                false,
                "JsValue",
                format!("Vec<{std_map}>"),
                text(r#"[{"a":3}]"#),
            ),
            (
                &magnus,
                &map,
                false,
                "String",
                std_map.to_string(),
                r##"r#"{"a":3}"#.to_string()"##.to_string(),
            ),
            (
                &magnus,
                &map,
                true,
                "Option<String>",
                format!("Option<{std_map}>"),
                r##"Some(r#"{"a":3}"#.to_string())"##.to_string(),
            ),
            (
                &magnus,
                &optional_map,
                false,
                "Option<String>",
                format!("Option<{std_map}>"),
                r##"Some(r#"{"a":3}"#.to_string())"##.to_string(),
            ),
            (
                &magnus,
                &lists,
                false,
                "Vec<String>",
                format!("Vec<{std_map}>"),
                r##"vec![r#"{"a":3}"#.to_string()]"##.to_string(),
            ),
        ];
        let checks: String = cases
            .iter()
            .enumerate()
            .map(|(index, (config, ty, optional, held, core, value))| {
                let into_core = field_conversion_to_core_cfg("x", ty, *optional, config);
                let from = from_core(ty, *optional, config);
                format!(
                    "fn case_{index}() {{
                        struct Binding {{ x: {held} }}
                        struct Core {{ x: {core} }}
                        let val = Binding {{ x: {value} }};
                        let core = Core {{ {into_core} }};
                        let seen = format!(\"{{:?}}\", core.x);
                        assert!(seen.contains('3'), \"case {index}: {{seen}}\");
                        let val = core;
                        let back = Binding {{ {from} }};
                        let val = back;
                        let again = Core {{ {into_core} }};
                        assert_eq!(format!(\"{{:?}}\", again.x), seen, \"case {index}\");
                    }}\n"
                )
            })
            .collect();
        let calls: String = (0..cases.len()).map(|index| format!("case_{index}();")).collect();
        let program = format!(
            "#![allow(non_snake_case, unused)]
             use std::time::Duration;
             #[derive(Clone)]
             pub struct JsValue(String);
             impl JsValue {{ pub const NULL: JsValue = JsValue(String::new()); }}
             mod serde_wasm_bindgen {{
                 pub fn from_value<T: serde::de::DeserializeOwned>(value: super::JsValue) -> Result<T, ()> {{
                     serde_json::from_str(&value.0).map_err(|_| ())
                 }}
             }}
             mod js_sys {{
                 pub mod JSON {{
                     pub fn parse(text: &str) -> Result<crate::JsValue, ()> {{ Ok(crate::JsValue(text.to_string())) }}
                 }}
             }}
             {checks}
             fn main() {{ {calls} }}"
        );
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("probe.rs");
        let binary = root.path().join(if cfg!(windows) { "probe.exe" } else { "probe" });
        std::fs::write(&source, &program).unwrap();
        let mut command = std::process::Command::new("rustc");
        command.arg("--edition=2024").arg(&source).arg("-o").arg(&binary);
        for name in ["serde", "serde_json"] {
            let library = dependency_rlibs(name).into_iter().next().expect("compiled dependency");
            command.arg("--extern").arg(format!("{name}={}", library.display()));
        }
        let built = add_dependency_search_paths(&mut command).output().unwrap();
        assert!(
            built.status.success(),
            "{}\n{program}",
            String::from_utf8_lossy(&built.stderr)
        );
        assert!(
            std::process::Command::new(binary).status().unwrap().success(),
            "{program}"
        );
    }

    #[test]
    fn a_host_with_signed_integers_checks_the_keys_of_a_duration_map() {
        use crate::core::ir::PrimitiveType;

        let keyed = |primitive| TypeRef::Map(Box::new(TypeRef::Primitive(primitive)), Box::new(TypeRef::Duration));
        let convert = |ty: &TypeRef, keys| conversion("waits", ty, false, "f(v)", keys).unwrap_or_default();

        let wide = keyed(PrimitiveType::U64);
        assert!(convert(&wide, Ints::ToCore("waits", None)).contains("(u64::try_from(k).unwrap_or_else("));
        assert!(convert(&wide, Ints::FromCore("waits", None)).contains("(i64::try_from(k).unwrap_or_else("));
        assert!(convert(&wide, Ints::Kept).contains("(k.into(), f(v))"));
        assert!(
            convert(&keyed(PrimitiveType::U32), Ints::ToCore("waits", None))
                .contains("(u32::try_from(k).unwrap_or_else(")
        );
        assert!(convert(&keyed(PrimitiveType::I64), Ints::ToCore("waits", None)).contains("(k.into(), f(v))"));
    }
}
