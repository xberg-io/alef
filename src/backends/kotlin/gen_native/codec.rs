//! The structs and data enums that cross the C ABI as handles, and their serde JSON codecs.
//!
//! The FFI crate builds a value with `{prefix}_{type}_from_json` and reads one with `_to_json`, so a
//! type is only carried when its JSON shape can be written and read from the IR alone. ~keep

use std::collections::{BTreeMap, BTreeSet};

use crate::backends::kotlin::gen_bindings::{kotlin_field_name, to_screaming_snake};
use crate::codegen::naming::{pascal_to_snake, wire_field_name, wire_variant_value};
use crate::core::ir::{ApiSurface, EnumDef, EnumVariant, FieldDef, PrimitiveType, TypeDef, TypeRef};

const RUNTIME: &str = include_str!("json_runtime.kt");

/// A type with a JSON codec, and which directions the FFI crate exports for it.
#[derive(Clone, Copy)]
pub(crate) struct Record {
    pub(crate) from_json: bool,
    pub(crate) to_json: bool,
}

/// What a `Named` type can do at the C boundary. Empty for bindings that carry none.
#[derive(Default)]
pub(crate) struct Records<'a> {
    records: BTreeMap<&'a str, Record>,
    types: BTreeMap<&'a str, &'a TypeDef>,
    enums: BTreeMap<&'a str, &'a EnumDef>,
    opaques: BTreeSet<&'a str>,
    exports: BTreeSet<String>,
    prefix: String,
}

impl<'a> Records<'a> {
    /// The codable types of `api` whose symbols are among the FFI crate's `exports`.
    pub(crate) fn new(
        api: &'a ApiSurface,
        enums: &'a [EnumDef],
        excluded: &[String],
        prefix: &str,
        exports: &BTreeSet<String>,
    ) -> Self {
        let mut types: BTreeMap<&str, &TypeDef> = api
            .types
            .iter()
            .filter(|ty| !excluded.contains(&ty.name) && is_plain_struct(ty))
            .filter(|ty| {
                let policy = &ty.serde_deserialization.skipped_when_empty;
                let known = ty
                    .fields
                    .iter()
                    .all(|field| absence_is_known(field, policy.contains(&field.name)));
                if !known {
                    warn_unknown_absence(&ty.name);
                }
                known
            })
            .map(|ty| (ty.name.as_str(), ty))
            .collect();
        let mut codable_enums: BTreeMap<&str, &EnumDef> = enums
            .iter()
            .filter(|en| is_plain_enum(en))
            .filter(|en| {
                // The IR does not record a variant field's predicate, so only `Option` is safe.
                let known = en
                    .variants
                    .iter()
                    .flat_map(|variant| &variant.fields)
                    .all(|field| absence_is_known(field, false));
                if !known {
                    warn_unknown_absence(&en.name);
                }
                known
            })
            .map(|en| (en.name.as_str(), en))
            .collect();
        // Drop every type with a field of a dropped type, until none is left.
        loop {
            let known: BTreeSet<&str> = types.keys().chain(codable_enums.keys()).copied().collect();
            let fields_ok = |fields: &[FieldDef]| fields.iter().all(|field| codable(&field.ty, &known));
            let before = known.len();
            types.retain(|_, ty| fields_ok(&ty.fields));
            codable_enums.retain(|_, en| en.variants.iter().all(|variant| fields_ok(&variant.fields)));
            if types.len() + codable_enums.len() == before {
                break;
            }
        }
        let records = types
            .keys()
            .chain(codable_enums.keys())
            .map(|name| {
                let symbol = |suffix: &str| format!("{prefix}_{}_{suffix}", pascal_to_snake(name));
                let free = exports.contains(&symbol("free"));
                let record = Record {
                    from_json: free && exports.contains(&symbol("from_json")),
                    to_json: free && exports.contains(&symbol("to_json")),
                };
                (*name, record)
            })
            .collect();
        let opaques = api
            .types
            .iter()
            .filter(|ty| ty.is_opaque && !ty.is_trait && !excluded.contains(&ty.name))
            .filter(|ty| exports.contains(&format!("{prefix}_{}_free", pascal_to_snake(&ty.name))))
            .map(|ty| ty.name.as_str())
            .collect();
        Self {
            records,
            types,
            enums: codable_enums,
            opaques,
            exports: exports.clone(),
            prefix: prefix.to_owned(),
        }
    }

    pub(crate) fn get(&self, name: &str) -> Option<Record> {
        self.records.get(name).copied()
    }

    /// Whether `name` is a type Kotlin holds by its handle.
    pub(crate) fn is_opaque(&self, name: &str) -> bool {
        self.opaques.contains(name)
    }

    /// Whether the FFI crate defines the function `symbol`.
    pub(crate) fn exports(&self, symbol: &str) -> bool {
        self.exports.contains(symbol)
    }

    /// `{prefix}_{type}_{suffix}`.
    pub(crate) fn symbol(&self, name: &str, suffix: &str) -> String {
        format!("{}_{}_{suffix}", self.prefix, pascal_to_snake(name))
    }

    /// The runtime, the codecs of `used` and of everything they hold, and the handle helpers.
    pub(crate) fn emit(&self, used: &BTreeSet<String>) -> String {
        if used.is_empty() {
            return String::new();
        }
        let mut pending: Vec<&str> = used.iter().map(String::as_str).collect();
        let mut seen = BTreeSet::new();
        while let Some(name) = pending.pop() {
            if !seen.insert(name.to_owned()) {
                continue;
            }
            let fields: Vec<&FieldDef> = match (self.types.get(name), self.enums.get(name)) {
                (Some(ty), _) => ty.fields.iter().collect(),
                (None, Some(en)) => en.variants.iter().flat_map(|variant| &variant.fields).collect(),
                (None, None) => continue,
            };
            for field in fields {
                named_in(&field.ty, &mut pending);
            }
        }
        let mut out = String::from(RUNTIME);
        out.push_str(&handle_helpers(&self.prefix));
        for name in &seen {
            if let Some(ty) = self.types.get(name.as_str()) {
                emit_struct_codec(ty, &mut out);
            } else if let Some(en) = self.enums.get(name.as_str()) {
                emit_enum_codec(en, &mut out);
            }
        }
        out
    }
}

fn warn_unknown_absence(type_name: &str) {
    tracing::warn!(
        type_name,
        "type left out of the Kotlin/Native bindings: a skipped field's absent value is unknown"
    );
}

fn is_plain_struct(ty: &TypeDef) -> bool {
    ty.has_serde
        && !ty.is_opaque
        && !ty.is_trait
        && !ty.binding_excluded
        && !ty.has_lifetime_params
        && !ty.has_stripped_cfg_fields
        && !ty.has_private_fields
        && ty.serde_container_conversion == Default::default()
        && ty.serde_deserialization.unsupported_field_attributes.is_empty()
        && ty.fields.iter().all(is_plain_field)
}

/// Whether the value of `field` is known when its key is absent: an `Option` is then `null`, and a
/// string or collection skipped by the standard `is_empty` is empty.
fn absence_is_known(field: &FieldDef, skipped_when_empty: bool) -> bool {
    !field.serde_skip_serializing_if
        || matches!(field_type(field), TypeRef::Optional(_))
        || (skipped_when_empty && empty_value(&field.ty).is_some())
}

fn empty_value(ty: &TypeRef) -> Option<&'static str> {
    match ty {
        TypeRef::Vec(_) => Some("emptyList()"),
        TypeRef::Map(_, _) => Some("emptyMap()"),
        TypeRef::Bytes => Some("byteArrayOf()"),
        TypeRef::String => Some("\"\""),
        _ => None,
    }
}

fn is_plain_field(field: &FieldDef) -> bool {
    !field.sanitized
        && !field.binding_excluded
        && !field.serde_skip
        && !field.serde_flatten
        && field.serde_with.is_none()
}

fn is_plain_enum(en: &EnumDef) -> bool {
    en.has_serde
        && !en.binding_excluded
        && !en.serde_untagged
        && en.variants.iter().all(|variant| {
            !variant.serde_untagged
                && !variant.binding_excluded
                && !(variant.originally_had_data_fields && variant.fields.is_empty())
                && variant.fields.iter().all(is_plain_field)
        })
}

fn codable(ty: &TypeRef, known: &BTreeSet<&str>) -> bool {
    match ty {
        TypeRef::Named(name) => known.contains(name.as_str()),
        TypeRef::Optional(inner) => !matches!(inner.as_ref(), TypeRef::Optional(_)) && codable(inner, known),
        TypeRef::Vec(inner) => codable(inner, known),
        TypeRef::Map(key, value) => matches!(key.as_ref(), TypeRef::String) && codable(value, known),
        TypeRef::Unit => false,
        _ => true,
    }
}

fn named_in<'a>(ty: &'a TypeRef, out: &mut Vec<&'a str>) {
    match ty {
        TypeRef::Named(name) => out.push(name),
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => named_in(inner, out),
        TypeRef::Map(_, value) => named_in(value, out),
        _ => {}
    }
}

fn handle_helpers(prefix: &str) -> String {
    format!(
        r#"private fun alefHandle(value: Any?, create: (String) -> ULong): ULong {{
    if (value == null) return 0uL
    val handle = create(alefWrite(value))
    if (handle == 0uL) {{
        val message = {prefix}_last_error_context()?.toKString()
        throw RuntimeException("[${{{prefix}_last_error_code()}}] $message")
    }}
    return handle
}}

private fun alefTake(handle: ULong, toJson: (ULong) -> CPointer<ByteVar>?, free: (ULong) -> Unit): Any? {{
    if (handle == 0uL) return null
    try {{
        val text = toJson(handle) ?: throw RuntimeException("[${{{prefix}_last_error_code()}}] serialization failed")
        try {{
            return alefParse(text.toKString())
        }} finally {{
            {prefix}_free_string(text)
        }}
    }} finally {{
        free(handle)
    }}
}}

"#
    )
}

/// The JSON tree of `expr`, a value of the Kotlin type of `ty`.
fn encode(ty: &TypeRef, expr: &str, depth: usize) -> String {
    let item = format!("v{depth}");
    match ty {
        TypeRef::Primitive(PrimitiveType::U8) => format!("AlefNumber({expr}.toUByte().toString())"),
        TypeRef::Primitive(PrimitiveType::U16) => format!("AlefNumber({expr}.toUShort().toString())"),
        TypeRef::Primitive(PrimitiveType::U32) => format!("AlefNumber({expr}.toUInt().toString())"),
        TypeRef::Primitive(PrimitiveType::U64 | PrimitiveType::Usize) => {
            format!("AlefNumber({expr}.toULong().toString())")
        }
        TypeRef::Bytes => format!("{expr}.map {{ AlefNumber(it.toUByte().toString()) }}"),
        TypeRef::Duration => {
            format!("mapOf(\"secs\" to {expr} / 1000, \"nanos\" to ({expr} % 1000) * 1_000_000)")
        }
        TypeRef::Json => format!("alefParse({expr})"),
        TypeRef::Named(_) => format!("{expr}.alefEncode()"),
        TypeRef::Optional(inner) => format!("{expr}?.let {{ {item} -> {} }}", encode(inner, &item, depth + 1)),
        TypeRef::Vec(inner) => format!("{expr}.map {{ {item} -> {} }}", encode(inner, &item, depth + 1)),
        TypeRef::Map(_, value) => format!(
            "{expr}.mapValues {{ {item} -> {} }}",
            encode(value, &format!("{item}.value"), depth + 1)
        ),
        _ => expr.to_owned(),
    }
}

/// The Kotlin value of the parsed JSON `expr`.
fn decode(ty: &TypeRef, expr: &str, depth: usize) -> String {
    let item = format!("v{depth}");
    let number = |conversion: &str| format!("alefNumber({expr}).{conversion}");
    match ty {
        TypeRef::Primitive(prim) => match prim {
            PrimitiveType::Bool => format!("({expr} as Boolean)"),
            PrimitiveType::U8 => number("toUByte().toByte()"),
            PrimitiveType::U16 => number("toUShort().toShort()"),
            PrimitiveType::U32 => number("toUInt().toInt()"),
            PrimitiveType::U64 | PrimitiveType::Usize => number("toULong().toLong()"),
            PrimitiveType::I8 => number("toByte()"),
            PrimitiveType::I16 => number("toShort()"),
            PrimitiveType::I32 => number("toInt()"),
            PrimitiveType::I64 | PrimitiveType::Isize => number("toLong()"),
            PrimitiveType::F32 => format!("alefDouble({expr}).toFloat()"),
            PrimitiveType::F64 => format!("alefDouble({expr})"),
        },
        TypeRef::Char => format!("({expr} as String).single()"),
        TypeRef::Bytes => format!("alefList({expr}).map {{ alefNumber(it).toUByte().toByte() }}.toByteArray()"),
        TypeRef::Duration => format!(
            "alefMap({expr}).let {{ {item} -> alefNumber({item}[\"secs\"]).toLong() * 1000 + \
             alefNumber({item}[\"nanos\"]).toLong() / 1_000_000 }}"
        ),
        TypeRef::Json => format!("alefWrite({expr})"),
        TypeRef::Named(name) => format!("alefDecode{name}({expr})"),
        TypeRef::Optional(inner) => format!("{expr}?.let {{ {item} -> {} }}", decode(inner, &item, depth + 1)),
        TypeRef::Vec(inner) => format!(
            "alefList({expr}).map {{ {item} -> {} }}",
            decode(inner, &item, depth + 1)
        ),
        TypeRef::Map(_, value) => format!(
            "alefMap({expr}).entries.associate {{ {item} -> ({item}.key as String) to {} }}",
            decode(value, &format!("{item}.value"), depth + 1)
        ),
        _ => format!("({expr} as String)"),
    }
}

/// The field's type, with the `Option` the IR records beside it folded in.
fn field_type(field: &FieldDef) -> TypeRef {
    match &field.ty {
        TypeRef::Optional(_) => field.ty.clone(),
        ty if field.optional => TypeRef::Optional(Box::new(ty.clone())),
        ty => ty.clone(),
    }
}

/// `"wire" to value` for each field, read from `receiver`.
fn encode_entries(fields: &[FieldDef], rename_all: Option<&str>, receiver: &str) -> String {
    fields
        .iter()
        .enumerate()
        .map(|(idx, field)| {
            let wire = wire_field_name(&field.name, field.serde_rename.as_deref(), rename_all);
            let value = format!("{receiver}.{}", kotlin_field_name(&field.name, idx));
            let ty = field_type(field);
            format!("\"{wire}\" to {}", encode(&ty, &value, 0))
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The constructor argument for one field of the object `map`.
fn decode_field(field: &FieldDef, idx: usize, rename_all: Option<&str>, map: &str) -> String {
    let wire = wire_field_name(&field.name, field.serde_rename.as_deref(), rename_all);
    let source = format!("{map}[\"{wire}\"]");
    let ty = field_type(field);
    let value = decode(&ty, &source, 0);
    let absent = empty_value(&ty).filter(|_| field.serde_skip_serializing_if);
    let name = kotlin_field_name(&field.name, idx);
    match absent {
        Some(absent) => format!("{name} = if ({source} == null) {absent} else {value}"),
        None => format!("{name} = {value}"),
    }
}

fn construct(class: &str, fields: &[FieldDef], rename_all: Option<&str>, map: &str) -> String {
    let args: Vec<String> = fields
        .iter()
        .enumerate()
        .map(|(idx, field)| decode_field(field, idx, rename_all, map))
        .collect();
    format!("{class}({})", args.join(", "))
}

fn emit_struct_codec(ty: &TypeDef, out: &mut String) {
    let name = &ty.name;
    let rename_all = ty.serde_rename_all.as_deref();
    let entries = encode_entries(&ty.fields, rename_all, "this");
    out.push_str(&format!(
        "private fun {name}.alefEncode(): Any? = mapOf<String, Any?>({entries})\n\n"
    ));
    let value = construct(name, &ty.fields, rename_all, "map");
    let map = if ty.fields.is_empty() {
        String::new()
    } else {
        "    val map = alefMap(value)\n".to_owned()
    };
    out.push_str(&format!(
        "private fun alefDecode{name}(value: Any?): {name} {{\n{map}    return {value}\n}}\n\n"
    ));
}

/// The three serde representations of an enum that this codec writes.
enum Tagging<'a> {
    External,
    Internal(&'a str),
    Adjacent(&'a str, &'a str),
}

fn emit_enum_codec(en: &EnumDef, out: &mut String) {
    let name = &en.name;
    let tagging = match (en.serde_tag.as_deref(), en.serde_content.as_deref()) {
        (Some(tag), Some(content)) => Tagging::Adjacent(tag, content),
        (Some(tag), None) => Tagging::Internal(tag),
        _ => Tagging::External,
    };
    let unit_only = en.variants.iter().all(|variant| variant.fields.is_empty());
    let mut encoders = String::new();
    let mut decoders = String::new();
    let mut units = String::new();
    for variant in &en.variants {
        let wire = wire_variant_value(
            &variant.name,
            variant.serde_rename.as_deref(),
            en.serde_rename_all.as_deref(),
        );
        let class = if unit_only {
            format!("{name}.{}", to_screaming_snake(&variant.name))
        } else {
            format!("{name}.{}", variant.name)
        };
        let pattern = if variant.fields.is_empty() {
            class.clone()
        } else {
            format!("is {class}")
        };
        encoders.push_str(&format!(
            "    {pattern} -> {}\n",
            encode_variant(en, variant, &tagging, &wire)
        ));
        let decoded = decode_variant(en, variant, &tagging, &class);
        if variant.fields.is_empty() && matches!(tagging, Tagging::External) {
            units.push_str(&format!("        \"{wire}\" -> {decoded}\n"));
        } else {
            decoders.push_str(&format!("        \"{wire}\" -> {decoded}\n"));
        }
    }
    out.push_str(&format!(
        "private fun {name}.alefEncode(): Any? = when (this) {{\n{encoders}}}\n\n"
    ));

    let unknown = format!("        else -> throw IllegalStateException(\"unknown {name} variant: $tag\")\n");
    let body = match tagging {
        Tagging::External => {
            let strings = format!(
                "    if (value is String) {{\n        return when (val tag = value) {{\n{units}{unknown}        }}\n    }}\n"
            );
            if decoders.is_empty() {
                format!("    return when (val tag = value) {{\n{units}{unknown}    }}\n")
            } else {
                format!(
                    "{strings}    val entry = alefMap(value).entries.single()\n    val body = entry.value\n    \
                     return when (val tag = entry.key) {{\n{decoders}{unknown}    }}\n"
                )
            }
        }
        Tagging::Internal(tag) => format!(
            "    val body = alefMap(value)\n    return when (val tag = body[\"{tag}\"]) {{\n{decoders}{unknown}    }}\n"
        ),
        Tagging::Adjacent(tag, content) => format!(
            "    val map = alefMap(value)\n    val body = map[\"{content}\"]\n    \
             return when (val tag = map[\"{tag}\"]) {{\n{decoders}{unknown}    }}\n"
        ),
    };
    out.push_str(&format!(
        "private fun alefDecode{name}(value: Any?): {name} {{\n{body}}}\n\n"
    ));
}

/// The payload of a data variant: a newtype's value, a tuple's list or a struct variant's object.
fn payload(en: &EnumDef, variant: &EnumVariant) -> String {
    let values: Vec<String> = variant
        .fields
        .iter()
        .enumerate()
        .map(|(idx, field)| {
            encode(
                &field_type(field),
                &format!("this.{}", kotlin_field_name(&field.name, idx)),
                0,
            )
        })
        .collect();
    match (variant.is_tuple, values.as_slice()) {
        (true, [value]) => value.clone(),
        (true, _) => format!("listOf<Any?>({})", values.join(", ")),
        (false, _) => format!(
            "mapOf<String, Any?>({})",
            encode_entries(&variant.fields, en.rename_all_fields.as_deref(), "this")
        ),
    }
}

fn encode_variant(en: &EnumDef, variant: &EnumVariant, tagging: &Tagging<'_>, wire: &str) -> String {
    let unit = variant.fields.is_empty();
    match tagging {
        Tagging::External if unit => format!("\"{wire}\""),
        Tagging::External => format!("mapOf(\"{wire}\" to {})", payload(en, variant)),
        Tagging::Internal(tag) | Tagging::Adjacent(tag, _) if unit => format!("mapOf(\"{tag}\" to \"{wire}\")"),
        Tagging::Adjacent(tag, content) => {
            format!(
                "mapOf<String, Any?>(\"{tag}\" to \"{wire}\", \"{content}\" to {})",
                payload(en, variant)
            )
        }
        // A newtype variant of an internally tagged enum holds a struct, whose fields join the tag.
        Tagging::Internal(tag) if variant.is_tuple => {
            let without_tag = tag_beside_keys(variant, tagging)
                .map_or_else(String::new, |tag| format!(".filterKeys {{ it != \"{tag}\" }}"));
            format!(
                "mapOf<String, Any?>(\"{tag}\" to \"{wire}\") + alefMap({}).mapKeys {{ it.key as String }}{without_tag}",
                payload(en, variant)
            )
        }
        Tagging::Internal(tag) => format!(
            "mapOf<String, Any?>(\"{tag}\" to \"{wire}\") + {}",
            payload(en, variant)
        ),
    }
}

/// The tag of an internally tagged newtype variant over a map, which shares the map's keys.
fn tag_beside_keys<'a>(variant: &EnumVariant, tagging: &Tagging<'a>) -> Option<&'a str> {
    match tagging {
        Tagging::Internal(tag)
            if variant.is_tuple
                && variant
                    .fields
                    .iter()
                    .any(|field| matches!(field.ty, TypeRef::Map(_, _) | TypeRef::Json)) =>
        {
            Some(tag)
        }
        _ => None,
    }
}

fn decode_variant(en: &EnumDef, variant: &EnumVariant, tagging: &Tagging<'_>, class: &str) -> String {
    if variant.fields.is_empty() {
        return class.to_owned();
    }
    let rename_all = en.rename_all_fields.as_deref();
    if !variant.is_tuple {
        return construct(class, &variant.fields, rename_all, "alefMap(body)");
    }
    let args: Vec<String> = variant
        .fields
        .iter()
        .enumerate()
        .map(|(idx, field)| {
            let source = if let Some(tag) = tag_beside_keys(variant, tagging) {
                format!("body.filterKeys {{ it != \"{tag}\" }}")
            } else if variant.fields.len() == 1 {
                "body".to_owned()
            } else {
                format!("alefList(body)[{idx}]")
            };
            let value = decode(&field_type(field), &source, 0);
            format!("{} = {value}", kotlin_field_name(&field.name, idx))
        })
        .collect();
    format!("{class}({})", args.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skipped(ty: TypeRef, optional: bool) -> FieldDef {
        FieldDef {
            name: "value".to_owned(),
            ty,
            optional,
            serde_skip_serializing_if: true,
            ..FieldDef::default()
        }
    }

    #[test]
    fn should_know_an_absent_option_and_a_value_skipped_when_empty() {
        let tags = TypeRef::Vec(Box::new(TypeRef::String));
        assert!(absence_is_known(&skipped(TypeRef::Duration, true), false));
        assert!(absence_is_known(&skipped(tags.clone(), false), true));
        assert!(!absence_is_known(&skipped(tags, false), false));
    }

    #[test]
    fn should_not_guess_an_absent_scalar_or_named_value() {
        for ty in [
            TypeRef::Primitive(PrimitiveType::Bool),
            TypeRef::Primitive(PrimitiveType::U32),
            TypeRef::Duration,
            TypeRef::Char,
            TypeRef::Named("Inner".to_owned()),
        ] {
            assert!(!absence_is_known(&skipped(ty, false), true));
        }
    }
}
