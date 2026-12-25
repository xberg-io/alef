//! How each IR type crosses `kotlinx.cinterop`, matched to the C signatures the FFI backend emits.
//!
//! cinterop maps `uint32_t` to `UInt`, `uint64_t` and `uintptr_t` to `ULong`, and a handle to
//! `ULong`, while the Kotlin wrapper keeps the signed types the JVM bindings expose, so every
//! unsigned value is converted on the way in and out. A shape with no conversion is refused, and
//! the caller omits that function instead of emitting code that cannot compile. ~keep

use std::collections::BTreeSet;

use super::codec::Records;
use super::native_type_str;
use crate::backends::kotlin::gen_bindings::{to_lower_camel, to_screaming_snake};
use crate::codegen::c_consumer;
use crate::codegen::naming::{pascal_to_snake, wire_variant_value};
use crate::core::ir::{EnumDef, FunctionDef, ParamDef, PrimitiveType, TypeRef};

/// The enum called `name`, when it crosses the C ABI as an `int32_t` discriminant.
fn unit_enum<'a>(name: &str, enums: &'a [EnumDef]) -> Option<&'a EnumDef> {
    enums.iter().find(|en| {
        en.name == name
            && en.variants.iter().all(|v| v.fields.is_empty() && !v.is_tuple)
            && crate::codegen::conversions::can_generate_enum_conversion(en)
    })
}

/// `ty` without its `Option` layers, and whether it had any.
pub(crate) fn peel(ty: &TypeRef) -> (&TypeRef, bool) {
    match ty {
        TypeRef::Optional(inner) => (peel(inner).0, true),
        other => (other, false),
    }
}

/// The C arguments for one parameter. Byte slices take a pointer and a length.
pub(super) fn c_args(p: &ParamDef, enums: &[EnumDef], records: &Records<'_>) -> Result<Vec<String>, String> {
    let name = to_lower_camel(&p.name);
    let (ty, wrapped) = peel(&p.ty);
    let optional = wrapped || p.optional;
    let arg = match ty {
        TypeRef::String | TypeRef::Path | TypeRef::Char | TypeRef::Json | TypeRef::Vec(_) | TypeRef::Map(_, _) => name,
        TypeRef::Bytes if optional => {
            return Ok(vec![
                format!("{name}?.asUByteArray()?.toCValues()"),
                format!("{name}?.size?.toULong() ?: 0uL"),
            ]);
        }
        TypeRef::Bytes => {
            return Ok(vec![
                format!("{name}.asUByteArray().toCValues()"),
                format!("{name}.size.toULong()"),
            ]);
        }
        TypeRef::Duration => unsigned_arg(&name, "ULong", optional),
        TypeRef::Primitive(prim) => primitive_arg(&name, prim, optional),
        TypeRef::Named(type_name) if unit_enum(type_name, enums).is_some() => {
            if optional {
                format!("{name}?.toC() ?: -1")
            } else {
                format!("{name}.toC()")
            }
        }
        TypeRef::Named(type_name) if records.get(type_name).is_some_and(|record| record.from_json) => {
            if p.is_mut {
                return Err(format!("parameter `{}` is mutated, which a copy would lose", p.name));
            }
            handle_local(p)
        }
        TypeRef::Named(type_name) if records.is_opaque(type_name) => {
            if optional {
                format!("{name}?.handle ?: 0uL")
            } else {
                format!("{name}.handle")
            }
        }
        _ => return Err(format!("parameter `{}` has a type with no C conversion", p.name)),
    };
    Ok(vec![arg])
}

fn handle_local(p: &ParamDef) -> String {
    format!("_{}", p.name)
}

/// The statement building the handle of a struct or data enum parameter, and the one freeing it.
pub(super) fn handle_setup(p: &ParamDef, enums: &[EnumDef], records: &Records<'_>) -> Option<(String, String)> {
    let (TypeRef::Named(type_name), wrapped) = peel(&p.ty) else {
        return None;
    };
    if unit_enum(type_name, enums).is_some() || records.get(type_name).is_none() {
        return None;
    }
    let local = handle_local(p);
    let access = if wrapped || p.optional { "?." } else { "." };
    let setup = format!(
        "val {local} = alefHandle({}{access}alefEncode(), {{ {}(it) }})",
        to_lower_camel(&p.name),
        records.symbol(type_name, "from_json"),
    );
    let free = format!("if ({local} != 0uL) {}({local})", records.symbol(type_name, "free"));
    Some((setup, free))
}

/// An unsigned argument. The C ABI takes an absent one as the type's maximum.
fn unsigned_arg(name: &str, c_type: &str, optional: bool) -> String {
    if optional {
        format!("{name}?.to{c_type}() ?: {c_type}.MAX_VALUE")
    } else {
        format!("{name}.to{c_type}()")
    }
}

fn primitive_arg(name: &str, prim: &PrimitiveType, optional: bool) -> String {
    let (unsigned, sentinel) = match prim {
        PrimitiveType::Bool if optional => return format!("{name}?.let {{ if (it) 1 else 0 }} ?: -1"),
        PrimitiveType::Bool => return format!("if ({name}) 1 else 0"),
        PrimitiveType::U8 => (Some("UByte"), ""),
        PrimitiveType::U16 => (Some("UShort"), ""),
        PrimitiveType::U32 => (Some("UInt"), ""),
        PrimitiveType::U64 | PrimitiveType::Usize => (Some("ULong"), ""),
        PrimitiveType::I8 => (None, "Byte.MAX_VALUE"),
        PrimitiveType::I16 => (None, "Short.MAX_VALUE"),
        PrimitiveType::I32 => (None, "Int.MAX_VALUE"),
        PrimitiveType::I64 | PrimitiveType::Isize => (None, "Long.MAX_VALUE"),
        PrimitiveType::F32 => (None, "Float.NaN"),
        PrimitiveType::F64 => (None, "Double.NaN"),
    };
    match unsigned {
        Some(c_type) => unsigned_arg(name, c_type, optional),
        None if optional => format!("{name} ?: {sentinel}"),
        None => name.to_owned(),
    }
}

/// How the C return value becomes the Kotlin one.
pub(crate) enum ReturnKind<'a> {
    Unit,
    /// A scalar, with the suffix that converts it from the C type.
    Scalar(&'static str),
    /// An owned C string.
    Text,
    /// A byte buffer returned through out-parameters.
    Bytes,
    /// A handle to a unit enum.
    Enum(&'a EnumDef),
    /// A handle to a struct or data enum, read through its JSON.
    Record(String),
    /// A handle Kotlin keeps, wrapped in the class of this name.
    Opaque(String),
}

pub(crate) struct Return<'a> {
    pub(crate) kind: ReturnKind<'a>,
    pub(crate) optional: bool,
    pub(crate) kotlin_type: String,
}

pub(crate) fn classify_return<'a>(
    return_type: &TypeRef,
    enums: &'a [EnumDef],
    records: &Records<'_>,
) -> Result<Return<'a>, String> {
    let (ty, optional) = peel(return_type);
    let nested = matches!(return_type, TypeRef::Optional(inner) if matches!(inner.as_ref(), TypeRef::Optional(_)));
    let (kind, kotlin_type) = match ty {
        TypeRef::Unit if !optional => (ReturnKind::Unit, "Unit".to_owned()),
        TypeRef::Primitive(prim) => (ReturnKind::Scalar(scalar_suffix(prim)), native_type_str(ty, false)),
        TypeRef::Duration if !nested => (ReturnKind::Scalar(".toLong()"), native_type_str(ty, false)),
        TypeRef::String | TypeRef::Path | TypeRef::Char | TypeRef::Json | TypeRef::Vec(_) | TypeRef::Map(_, _)
            if !nested =>
        {
            (ReturnKind::Text, "String".to_owned())
        }
        TypeRef::Bytes if !nested => (ReturnKind::Bytes, "ByteArray".to_owned()),
        TypeRef::Named(name) if !nested => match unit_enum(name, enums).filter(|en| en.has_serde) {
            Some(en) => (ReturnKind::Enum(en), en.name.clone()),
            None if records.get(name).is_some_and(|record| record.to_json) => {
                (ReturnKind::Record(name.clone()), name.clone())
            }
            None if records.is_opaque(name) => (ReturnKind::Opaque(name.clone()), name.clone()),
            None => return Err(format!("return type `{name}` has no C conversion")),
        },
        _ => return Err("the return type has no C conversion".to_owned()),
    };
    let kotlin_type = if optional {
        format!("{kotlin_type}?")
    } else {
        kotlin_type
    };
    Ok(Return {
        kind,
        optional,
        kotlin_type,
    })
}

fn scalar_suffix(prim: &PrimitiveType) -> &'static str {
    match prim {
        PrimitiveType::Bool => " != 0",
        PrimitiveType::U8 => ".toByte()",
        PrimitiveType::U16 => ".toShort()",
        PrimitiveType::U32 => ".toInt()",
        PrimitiveType::U64 | PrimitiveType::Usize => ".toLong()",
        PrimitiveType::I8
        | PrimitiveType::I16
        | PrimitiveType::I32
        | PrimitiveType::I64
        | PrimitiveType::Isize
        | PrimitiveType::F32
        | PrimitiveType::F64 => "",
    }
}

/// The expression yielding the Kotlin value from `_result` (or the byte out-parameters).
pub(super) fn return_expr(ret: &Return<'_>, prefix: &str, records: &Records<'_>) -> String {
    let free_string = c_consumer::free_string_symbol(prefix);
    let required = if ret.optional { "" } else { "!!" };
    match &ret.kind {
        ReturnKind::Unit => "Unit".to_owned(),
        ReturnKind::Scalar(suffix) => format!("_result{suffix}"),
        ReturnKind::Text if ret.optional => {
            format!("_result?.let {{ val _s = it.toKString(); {free_string}(it); _s }}")
        }
        ReturnKind::Text => format!("run {{ val _s = _result!!.toKString(); {free_string}(_result); _s }}"),
        ReturnKind::Bytes => format!(
            "_outPtr.value{required}{dot}let {{ val _b = it.reinterpret<ByteVar>().readBytes(_outLen.value.toInt()); \
             {prefix}_free_bytes(it, _outLen.value, _outCap.value); _b }}",
            dot = if ret.optional { "?." } else { "." },
        ),
        ReturnKind::Enum(en) => format!("{}(_result){required}", from_c_name(&en.name)),
        ReturnKind::Opaque(name) if ret.optional => {
            format!("_result.takeIf {{ it != 0uL }}?.let {{ {name}(it) }}")
        }
        ReturnKind::Opaque(name) => format!("{name}(_result.also {{ check(it != 0uL) }})"),
        ReturnKind::Record(name) => {
            let decoded = format!(
                "alefTake(_result, {{ {}(it) }}, {{ {}(it) }})?.let {{ alefDecode{name}(it) }}",
                records.symbol(name, "to_json"),
                records.symbol(name, "free"),
            );
            if ret.optional {
                decoded
            } else {
                format!("({decoded})!!")
            }
        }
    }
}

fn from_c_name(enum_name: &str) -> String {
    format!("{}FromC", to_lower_camel(enum_name))
}

fn kotlin_string(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$")
}

/// The private converters for every enum the wrappers of `functions` pass or return.
pub(super) fn enum_helpers<'a>(
    functions: impl IntoIterator<Item = &'a FunctionDef>,
    enums: &[EnumDef],
    prefix: &str,
) -> String {
    let mut taken = BTreeSet::new();
    let mut returned = BTreeSet::new();
    for f in functions {
        for p in &f.params {
            if let (TypeRef::Named(name), _) = peel(&p.ty) {
                taken.insert(name.as_str());
            }
        }
        if let Ok(Return {
            kind: ReturnKind::Enum(en),
            ..
        }) = classify_return(&f.return_type, enums, &Records::default())
        {
            returned.insert(en.name.as_str());
        }
    }

    let mut out = String::new();
    for en in taken.iter().filter_map(|name| unit_enum(name, enums)) {
        let snake = pascal_to_snake(&en.name);
        out.push_str(&format!(
            "private fun {}.toC(): Int = {prefix}_{snake}_from_str(\n    when (this) {{\n",
            en.name
        ));
        for (entry, wire) in enum_variants(en) {
            out.push_str(&format!("        {}.{entry} -> \"{wire}\"\n", en.name));
        }
        out.push_str("    },\n)\n\n");
    }
    for en in returned.iter().filter_map(|name| unit_enum(name, enums)) {
        let snake = pascal_to_snake(&en.name);
        let free_string = c_consumer::free_string_symbol(prefix);
        out.push_str(&format!(
            "private fun {name}(handle: ULong): {ty}? {{\n    if (handle == 0uL) return null\n    \
             val text = {prefix}_{snake}_to_string(handle)\n    {prefix}_{snake}_free(handle)\n    \
             val wire = text!!.toKString()\n    {free_string}(text)\n    return when (wire) {{\n",
            name = from_c_name(&en.name),
            ty = en.name,
        ));
        for (entry, wire) in enum_variants(en) {
            out.push_str(&format!("        \"{wire}\" -> {}.{entry}\n", en.name));
        }
        out.push_str(&format!(
            "        else -> throw IllegalStateException(\"unknown {} value: ${{wire}}\")\n    }}\n}}\n\n",
            kotlin_string(&en.name)
        ));
    }
    out
}

/// Each variant's Kotlin entry name and serde wire value.
pub(crate) fn enum_variants(en: &EnumDef) -> impl Iterator<Item = (String, String)> {
    en.variants.iter().map(|v| {
        let wire = wire_variant_value(&v.name, v.serde_rename.as_deref(), en.serde_rename_all.as_deref());
        (to_screaming_snake(&v.name), kotlin_string(&wire))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ir::EnumVariant;

    fn param(ty: TypeRef, optional: bool) -> ParamDef {
        ParamDef {
            name: "value".to_owned(),
            ty,
            optional,
            ..ParamDef::default()
        }
    }

    fn pace() -> EnumDef {
        EnumDef {
            name: "Pace".to_owned(),
            variants: vec![EnumVariant {
                name: "SlowLane".to_owned(),
                ..EnumVariant::default()
            }],
            serde_rename_all: Some("snake_case".to_owned()),
            has_serde: true,
            ..EnumDef::default()
        }
    }

    #[test]
    fn should_convert_unsigned_arguments_and_send_the_maximum_when_absent() {
        let u32_type = TypeRef::Primitive(PrimitiveType::U32);

        assert_eq!(
            c_args(&param(u32_type.clone(), false), &[], &Records::default()).unwrap(),
            ["value.toUInt()"]
        );
        assert_eq!(
            c_args(&param(u32_type, true), &[], &Records::default()).unwrap(),
            ["value?.toUInt() ?: UInt.MAX_VALUE"]
        );
    }

    #[test]
    fn should_pass_a_unit_enum_by_its_serde_wire_value() {
        let enums = [pace()];
        let function = FunctionDef {
            params: vec![param(TypeRef::Named("Pace".to_owned()), true)],
            return_type: TypeRef::Named("Pace".to_owned()),
            ..FunctionDef::default()
        };

        assert_eq!(
            c_args(&function.params[0], &enums, &Records::default()).unwrap(),
            ["value?.toC() ?: -1"]
        );
        let helpers = enum_helpers([&function], &enums, "sample");
        assert!(
            helpers.contains("private fun Pace.toC(): Int = sample_pace_from_str("),
            "{helpers}"
        );
        assert!(helpers.contains("Pace.SLOW_LANE -> \"slow_lane\""), "{helpers}");
        assert!(helpers.contains("\"slow_lane\" -> Pace.SLOW_LANE"), "{helpers}");
    }

    #[test]
    fn should_refuse_a_struct_parameter_and_return() {
        let settings = TypeRef::Named("Settings".to_owned());

        assert!(c_args(&param(settings.clone(), false), &[], &Records::default()).is_err());
        assert!(classify_return(&settings, &[], &Records::default()).is_err());
    }
}
