//! Native (`zero-JSON`) decoding of `Named` results whose types carry large byte fields.
//!
//! A `Bytes` field crosses the FFI result JSON as a decimal array — roughly 3.6 text bytes per
//! payload byte — and the generated C# wrapper used to call `_to_json` on the whole result and
//! deserialize it. The FFI layer already exposes per-field accessors (and, for collections of
//! `Bytes`/`Named` elements, `_len`/`_get` companions), so for the types this module selects the
//! return path builds the C# record field by field through those accessors instead. Fields with
//! no cheaper native shape keep a per-field JSON accessor as a fallback; the whole-result JSON
//! path is not used for a type this module decodes.

use std::collections::{HashMap, HashSet};

use ahash::AHashSet;

use crate::backends::csharp::gen_bindings::marshalling::HANDLE_PINVOKE_TYPE;
use crate::backends::csharp::type_map::csharp_type_for_dto_field;
use crate::codegen::naming::{csharp_type_name, to_csharp_name};
use crate::codegen::shared::binding_fields;
use crate::core::ir::{ApiSurface, CoreWrapper, FieldDef, PrimitiveType, TypeDef, TypeRef};

use super::native_decode_decls::{
    accessor_cs_name, emit_field_accessor_decl, emit_free_decl, emit_named_companion_decls, emit_presence_decl,
    emit_vec_accessor_decls, free_cs_name, needs_len_out, optional_inner, to_json_cs_name, vec_has_index_accessors,
};

/// The type names that get a generated `<Type>FromHandle` decoder plus accessor declarations.
#[derive(Debug, Default, Clone)]
pub(super) struct Plan {
    pub(super) types: HashSet<String>,
}

/// The inputs every decoder emitter shares.
#[derive(Clone, Copy)]
pub(super) struct DecodeCtx<'a> {
    pub(super) plan: &'a Plan,
    pub(super) prefix: &'a str,
    pub(super) api: &'a ApiSurface,
    pub(super) types: &'a HashMap<&'a str, &'a TypeDef>,
}

fn is_tuple_field(field: &FieldDef) -> bool {
    (field.name.starts_with('_') && field.name[1..].chars().all(|c| c.is_ascii_digit()))
        || field.name.chars().next().is_none_or(|c| c.is_ascii_digit())
}

/// A field's effective type, folding `field.optional` into `Optional(..)` exactly the way the
/// FFI accessor generator does.
pub(super) fn effective_ty(field: &FieldDef) -> TypeRef {
    if field.optional && !matches!(field.ty, TypeRef::Optional(_)) {
        TypeRef::Optional(Box::new(field.ty.clone()))
    } else {
        field.ty.clone()
    }
}

pub(super) fn binding_type_fields(typ: &TypeDef) -> impl Iterator<Item = &FieldDef> {
    binding_fields(&typ.fields).filter(|field| !is_tuple_field(field))
}

fn has_direct_bytes(typ: &TypeDef) -> bool {
    binding_type_fields(typ).any(|field| match &field.ty {
        TypeRef::Bytes => true,
        TypeRef::Vec(inner) => matches!(inner.as_ref(), TypeRef::Bytes),
        _ => false,
    })
}

/// Type names directly referenced by a field in the shapes that can carry `Bytes` transitively.
fn nested_named_types(typ: &TypeDef) -> Vec<&str> {
    binding_type_fields(typ)
        .filter_map(|field| direct_named(&field.ty).or_else(|| vec_named_element(&field.ty)))
        .collect()
}

pub(super) fn direct_named(ty: &TypeRef) -> Option<&str> {
    match ty {
        TypeRef::Named(name) => Some(name.as_str()),
        TypeRef::Optional(inner) => direct_named(inner),
        _ => None,
    }
}

fn vec_named_element(ty: &TypeRef) -> Option<&str> {
    match ty {
        TypeRef::Vec(inner) => direct_named(inner),
        TypeRef::Optional(inner) => vec_named_element(inner),
        _ => None,
    }
}

pub(super) fn vec_inner(ty: &TypeRef) -> Option<&TypeRef> {
    match ty {
        TypeRef::Vec(inner) => Some(inner.as_ref()),
        TypeRef::Optional(inner) => vec_inner(inner),
        _ => None,
    }
}

pub(super) fn is_enum(api: &ApiSurface, name: &str) -> bool {
    api.enums.iter().any(|enum_def| enum_def.name == name)
}

pub(super) fn named_has_serde(api: &ApiSurface, name: &str) -> bool {
    let struct_with_to_json = api.types.iter().any(|typ| {
        typ.name == name
            && !typ.is_opaque
            && typ.has_serde
            && !typ.name.ends_with("Update")
            && !typ.methods.iter().any(|method| method.name == "to_json")
    });
    struct_with_to_json
        || api
            .enums
            .iter()
            .any(|enum_def| enum_def.name == name && enum_def.has_serde)
}

fn named_is_lifetime_bound(types: &HashMap<&str, &TypeDef>, name: &str) -> bool {
    types.get(name).is_some_and(|typ| typ.has_lifetime_params)
}

fn field_ty_decodable(
    ty: &TypeRef,
    types: &HashMap<&str, &TypeDef>,
    large: &AHashSet<String>,
    serde_types: &AHashSet<String>,
    enum_serde: &AHashSet<String>,
) -> bool {
    match ty {
        TypeRef::Unit => false,
        TypeRef::Primitive(_)
        | TypeRef::Duration
        | TypeRef::Bytes
        | TypeRef::String
        | TypeRef::Char
        | TypeRef::Path
        | TypeRef::Json => true,
        TypeRef::Named(name) => {
            if named_is_lifetime_bound(types, name) || enum_serde.contains(name) {
                return false;
            }
            large.contains(name)
                || (serde_types.contains(name) && types.get(name.as_str()).is_some_and(|t| !t.is_opaque))
        }
        TypeRef::Vec(inner) => match inner.as_ref() {
            TypeRef::Named(name) => {
                !named_is_lifetime_bound(types, name)
                    && !enum_serde.contains(name)
                    && (large.contains(name) || serde_types.contains(name))
            }
            _ => true,
        },
        TypeRef::Map(_, _) => true,
        TypeRef::Optional(inner) => field_ty_decodable(inner, types, large, serde_types, enum_serde),
    }
}

/// Whether every field of `typ` can be produced by the decoder *and* has an FFI getter.
fn can_decode(
    typ: &TypeDef,
    types: &HashMap<&str, &TypeDef>,
    large: &AHashSet<String>,
    serde_types: &AHashSet<String>,
    enum_serde: &AHashSet<String>,
) -> bool {
    if typ.is_opaque || typ.is_trait || typ.has_lifetime_params || typ.has_private_fields {
        return false;
    }
    binding_type_fields(typ).all(|field| {
        if field.newtype_wrapper.is_some()
            || field.core_wrapper != CoreWrapper::None
            || field.vec_inner_core_wrapper != CoreWrapper::None
            || field.serde_flatten
            || field.serde_skip
            || field.sanitized
        {
            return false;
        }
        field_ty_decodable(&effective_ty(field), types, large, serde_types, enum_serde)
    })
}

fn reaches_bytes(
    name: &str,
    types: &HashMap<&str, &TypeDef>,
    memo: &mut HashMap<String, bool>,
    visiting: &mut AHashSet<String>,
) -> bool {
    if let Some(value) = memo.get(name) {
        return *value;
    }
    if !visiting.insert(name.to_string()) {
        return false;
    }
    let Some(typ) = types.get(name) else {
        visiting.remove(name);
        return false;
    };
    let mut large = has_direct_bytes(typ);
    if !large {
        for nested in nested_named_types(typ) {
            if reaches_bytes(nested, types, memo, visiting) {
                large = true;
                break;
            }
        }
    }
    visiting.remove(name);
    memo.insert(name.to_string(), large);
    large
}

fn decoder_reference_available(
    ty: &TypeRef,
    decodable: &AHashSet<String>,
    serde_types: &AHashSet<String>,
    enum_serde: &AHashSet<String>,
) -> bool {
    let available = |name: &str| decodable.contains(name) || serde_types.contains(name) || enum_serde.contains(name);
    match ty {
        TypeRef::Named(name) => available(name),
        TypeRef::Vec(inner) => match inner.as_ref() {
            TypeRef::Named(name) => available(name),
            _ => true,
        },
        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::Named(name) => available(name),
            TypeRef::Vec(inner) => match inner.as_ref() {
                TypeRef::Named(name) => available(name),
                _ => true,
            },
            _ => true,
        },
        _ => true,
    }
}

/// Collect the non-opaque types that transitively carry a `Bytes` or `Vec<Bytes>` field and can
/// be decoded field by field.
pub(super) fn plan(api: &ApiSurface) -> Plan {
    let types: HashMap<&str, &TypeDef> = api
        .types
        .iter()
        .filter(|typ| !typ.is_trait)
        .map(|typ| (typ.name.as_str(), typ))
        .collect();
    let serde_types: AHashSet<String> = api
        .types
        .iter()
        .filter(|typ| !typ.is_opaque && typ.has_serde)
        .map(|typ| typ.name.clone())
        .collect();
    let enum_serde: AHashSet<String> = api
        .enums
        .iter()
        .filter(|enum_def| enum_def.has_serde)
        .map(|enum_def| enum_def.name.clone())
        .collect();

    let mut memo = HashMap::new();
    let mut large = AHashSet::new();
    for typ in api.types.iter().filter(|typ| !typ.is_trait) {
        let mut visiting = AHashSet::new();
        if reaches_bytes(&typ.name, &types, &mut memo, &mut visiting) {
            large.insert(typ.name.clone());
        }
    }

    let decodable: AHashSet<String> = large
        .iter()
        .filter(|name| {
            types
                .get(name.as_str())
                .is_some_and(|typ| can_decode(typ, &types, &large, &serde_types, &enum_serde))
        })
        .cloned()
        .collect();

    // A decoder that names a nested large type which itself failed `can_decode` cannot be used.
    // Fall back to whole-result JSON for it rather than calling a decoder that is never emitted.
    let selected: HashSet<String> = decodable
        .iter()
        .filter(|name| {
            types.get(name.as_str()).is_some_and(|typ| {
                binding_type_fields(typ).all(|field| {
                    decoder_reference_available(&effective_ty(field), &decodable, &serde_types, &enum_serde)
                })
            })
        })
        .cloned()
        .collect();

    Plan { types: selected }
}

/// Append the field-accessor P/Invoke declarations a planned decoder calls. Declarations are
/// deduplicated against `emitted`, which is shared with the rest of `NativeMethods.cs`.
pub(super) fn append_native_methods(
    out: &mut String,
    emitted: &mut HashSet<String>,
    api: &ApiSurface,
    plan: &Plan,
    prefix: &str,
) {
    let types: HashMap<&str, &TypeDef> = api
        .types
        .iter()
        .filter(|typ| !typ.is_trait)
        .map(|typ| (typ.name.as_str(), typ))
        .collect();
    for typ in api.types.iter().filter(|typ| plan.types.contains(&typ.name)) {
        let ctx = DecodeCtx {
            plan,
            prefix,
            api,
            types: &types,
        };
        emit_free_decl(out, emitted, prefix, &typ.name);
        for field in binding_type_fields(typ) {
            emit_field_accessor_decl(out, emitted, prefix, typ, field);
            emit_vec_accessor_decls(out, emitted, ctx, typ, field);
            emit_presence_decl(out, emitted, prefix, typ, field);
            emit_named_companion_decls(out, emitted, ctx, field);
        }
    }
}

fn required_initializer(ty: &TypeRef, local_ty: &str) -> Option<String> {
    match ty {
        TypeRef::Primitive(PrimitiveType::Bool) => Some("false".to_string()),
        TypeRef::Primitive(PrimitiveType::F32) => Some("0.0f".to_string()),
        TypeRef::Primitive(PrimitiveType::F64) => Some("0.0".to_string()),
        TypeRef::Primitive(_) => Some("0".to_string()),
        TypeRef::Duration => Some("0UL".to_string()),
        TypeRef::String | TypeRef::Char | TypeRef::Path => Some("string.Empty".to_string()),
        TypeRef::Bytes => Some("global::System.Array.Empty<byte>()".to_string()),
        TypeRef::Vec(_) | TypeRef::Map(_, _) => Some(format!("new {local_ty}()")),
        TypeRef::Json => Some("default".to_string()),
        _ => None,
    }
}

fn emit_local_declaration(out: &mut String, name: &str, ty: &TypeRef) {
    let local_ty = csharp_type_for_dto_field(ty);
    if optional_inner(ty).is_some() {
        out.push_str(&format!("        {local_ty} {name} = null;\n"));
    } else if let Some(initializer) = required_initializer(ty, &local_ty) {
        out.push_str(&format!("        {local_ty} {name} = {initializer};\n"));
    } else {
        out.push_str(&format!("        {local_ty} {name};\n"));
    }
}

fn accessor_call(typ: &TypeDef, field: &FieldDef) -> String {
    format!("NativeMethods.{}(handle)", accessor_cs_name(typ, field))
}

fn emit_optional_guard_open(out: &mut String, indent: &str, condition: &str) {
    out.push_str(&format!("{indent}if ({condition})\n{indent}{{\n"));
}

fn emit_optional_guard_close(out: &mut String, indent: &str) {
    out.push_str(&format!("{indent}}}\n"));
}

fn emit_string_decode(out: &mut String, indent: &str, target: &str, call: &str, optional: bool, idx: usize) {
    let ptr = format!("ptr{idx}");
    out.push_str(&format!("{indent}IntPtr {ptr} = {call};\n"));
    emit_optional_guard_open(out, indent, &format!("{ptr} != IntPtr.Zero"));
    let inner = format!("{indent}    ");
    let suffix = if optional { "" } else { " ?? string.Empty" };
    out.push_str(&format!(
        "{inner}{target} = global::System.Runtime.InteropServices.Marshal.PtrToStringUTF8({ptr}){suffix};\n"
    ));
    out.push_str(&format!("{inner}NativeMethods.FreeString({ptr});\n"));
    emit_optional_guard_close(out, indent);
}

fn emit_json_decode(out: &mut String, indent: &str, target: &str, call: &str, dto_type: &str, idx: usize) {
    let ptr = format!("ptr{idx}");
    let json = format!("json{idx}");
    out.push_str(&format!("{indent}IntPtr {ptr} = {call};\n"));
    emit_optional_guard_open(out, indent, &format!("{ptr} != IntPtr.Zero"));
    let inner = format!("{indent}    ");
    out.push_str(&format!(
        "{inner}string {json} = global::System.Runtime.InteropServices.Marshal.PtrToStringUTF8({ptr}) ?? \"null\";\n"
    ));
    if dto_type.trim_end_matches('?') == "JsonElement" {
        out.push_str(&format!(
            "{inner}{target} = JsonSerializer.Deserialize<JsonElement>({json}, JsonOptions);\n"
        ));
    } else {
        out.push_str(&format!(
            "{inner}{target} = JsonSerializer.Deserialize<{dto_type}>({json}, JsonOptions) ?? throw new \
InvalidOperationException(\"failed to decode JSON field\");\n"
        ));
    }
    out.push_str(&format!("{inner}NativeMethods.FreeString({ptr});\n"));
    emit_optional_guard_close(out, indent);
}

fn scalar_expression(call: &str, ty: &TypeRef) -> String {
    match ty {
        TypeRef::Primitive(PrimitiveType::Bool) => format!("{call} != 0"),
        TypeRef::Primitive(PrimitiveType::Usize) => format!("(ulong){call}"),
        TypeRef::Primitive(PrimitiveType::Isize) => format!("(long){call}"),
        _ => call.to_string(),
    }
}

fn emit_scalar_decode(out: &mut String, indent: &str, target: &str, call: &str, ty: &TypeRef, presence: Option<&str>) {
    let expression = scalar_expression(call, ty);
    if let Some(presence_call) = presence {
        out.push_str(&format!("{indent}if ({presence_call} > 0)\n{indent}{{\n"));
        out.push_str(&format!("{indent}    {target} = {expression};\n"));
        out.push_str(&format!("{indent}}}\n"));
    } else {
        out.push_str(&format!("{indent}{target} = {expression};\n"));
    }
}

#[allow(clippy::too_many_arguments)]
/// One field's output slice: the method body builder plus the local variable names the decoder
/// emits for it. Grouping these keeps every emitter below within the parameter limit.
struct Emitter<'a> {
    out: &'a mut String,
    indent: &'a str,
    target: &'a str,
    idx: usize,
}

fn emit_handle_decode(emit: &mut Emitter<'_>, call: &str, name: &str, optional: bool) {
    let handle = format!("elemHandle{}", emit.idx);
    let indent = emit.indent;
    let target = emit.target;
    let inner = format!("{indent}    ");
    emit.out.push_str(&format!("{indent}ulong {handle} = {call};\n"));
    if optional {
        emit.out.push_str(&format!("{indent}if ({handle} != 0)\n{indent}{{\n"));
    } else {
        emit.out.push_str(&format!("{indent}if ({handle} == 0)\n{indent}{{\n"));
        emit.out.push_str(&format!(
            "{inner}throw new InvalidOperationException(\"missing nested value `{name}`\");\n"
        ));
        emit.out.push_str(&format!("{indent}}}\n"));
    }
    let base = if optional { inner.as_str() } else { indent };
    let body = format!("{base}    ");
    emit.out.push_str(&format!("{base}try\n{base}{{\n"));
    emit.out
        .push_str(&format!("{body}{target} = {}({handle});\n", decoder_name(name)));
    emit.out.push_str(&format!("{base}}}\n{base}finally\n{base}{{\n"));
    emit.out
        .push_str(&format!("{body}NativeMethods.{}({handle});\n", free_cs_name(name)));
    emit.out.push_str(&format!("{base}}}\n"));
    if optional {
        emit.out.push_str(&format!("{indent}}}\n"));
    }
}

fn emit_handle_json_fallback(emit: &mut Emitter<'_>, call: &str, name: &str, optional: bool) {
    let handle = format!("elemHandle{}", emit.idx);
    let json_ptr = format!("jsonPtr{}", emit.idx);
    let json = format!("json{}", emit.idx);
    let indent = emit.indent;
    let target = emit.target;
    let inner = format!("{indent}    ");
    let inner2 = format!("{inner}    ");
    let dto = csharp_type_name(name);
    emit.out.push_str(&format!("{indent}ulong {handle} = {call};\n"));
    let close = if optional {
        format!("{indent}}}\n")
    } else {
        String::new()
    };
    if optional {
        emit.out.push_str(&format!("{indent}if ({handle} != 0)\n{indent}{{\n"));
    } else {
        emit.out.push_str(&format!("{indent}if ({handle} == 0)\n{indent}{{\n"));
        emit.out.push_str(&format!(
            "{inner}throw new InvalidOperationException(\"missing nested value `{name}`\");\n"
        ));
        emit.out.push_str(&format!("{indent}}}\n"));
    }
    emit.out.push_str(&format!("{indent}try\n{indent}{{\n"));
    emit.out.push_str(&format!(
        "{inner}IntPtr {json_ptr} = NativeMethods.{}({handle});\n",
        to_json_cs_name(name)
    ));
    emit.out
        .push_str(&format!("{inner}if ({json_ptr} == IntPtr.Zero)\n{inner}{{\n"));
    emit.out.push_str(&format!(
        "{inner2}throw new InvalidOperationException(\"failed to serialize nested value `{name}`\");\n"
    ));
    emit.out.push_str(&format!("{inner}}}\n"));
    emit.out.push_str(&format!(
        "{inner}string {json} = global::System.Runtime.InteropServices.Marshal.PtrToStringUTF8({json_ptr}) ?? \"null\";\n"
    ));
    emit.out.push_str(&format!(
        "{inner}{target} = JsonSerializer.Deserialize<{dto}>({json}, JsonOptions) ?? throw new \
InvalidOperationException(\"failed to decode nested value `{name}`\");\n"
    ));
    emit.out
        .push_str(&format!("{inner}NativeMethods.FreeString({json_ptr});\n"));
    emit.out.push_str(&format!("{indent}}}\n{indent}finally\n{indent}{{\n"));
    emit.out
        .push_str(&format!("{inner}NativeMethods.{}({handle});\n", free_cs_name(name)));
    emit.out.push_str(&format!("{indent}}}\n"));
    emit.out.push_str(&close);
}

fn emit_vec_bytes_decode(emit: &mut Emitter<'_>, len_call: &str, get_call: &str, optional: bool) {
    let count = format!("count{}", emit.idx);
    let decoded = format!("decoded{}", emit.idx);
    let index = format!("i{}", emit.idx);
    let ptr = format!("ptr{}", emit.idx);
    let len = format!("len{}", emit.idx);
    let indent = emit.indent;
    let target = emit.target;
    let inner = format!("{indent}    ");
    emit.out
        .push_str(&format!("{indent}ulong {count} = (ulong){len_call};\n"));
    if optional {
        emit.out.push_str(&format!("{indent}if ({count} > 0)\n{indent}{{\n"));
    }
    let base = if optional { inner.as_str() } else { indent };
    emit.out
        .push_str(&format!("{base}var {decoded} = new List<byte[]>((int){count});\n"));
    emit.out.push_str(&format!(
        "{base}for (ulong {index} = 0; {index} < {count}; {index}++)\n{base}{{\n"
    ));
    let body = format!("{base}    ");
    emit.out.push_str(&format!(
        "{body}IntPtr {ptr} = NativeMethods.{get_call}(handle, (UIntPtr){index}, out UIntPtr {len});\n"
    ));
    emit.out
        .push_str(&format!("{body}{decoded}.Add(CopyBytes({ptr}, {len}));\n"));
    emit.out.push_str(&format!("{base}}}\n"));
    emit.out.push_str(&format!("{base}{target} = {decoded};\n"));
    if optional {
        emit.out.push_str(&format!("{indent}}}\n"));
    }
}

fn emit_vec_named_decode(emit: &mut Emitter<'_>, len_call: &str, get_call: &str, name: &str, optional: bool) {
    let element = csharp_type_name(name);
    let count = format!("count{}", emit.idx);
    let decoded = format!("decoded{}", emit.idx);
    let index = format!("i{}", emit.idx);
    let handle = format!("elemHandle{}", emit.idx);
    let indent = emit.indent;
    let target = emit.target;
    let inner = format!("{indent}    ");
    emit.out
        .push_str(&format!("{indent}ulong {count} = (ulong){len_call};\n"));
    if optional {
        emit.out.push_str(&format!("{indent}if ({count} > 0)\n{indent}{{\n"));
    }
    let base = if optional { inner.as_str() } else { indent };
    emit.out
        .push_str(&format!("{base}var {decoded} = new List<{element}>((int){count});\n"));
    emit.out.push_str(&format!(
        "{base}for (ulong {index} = 0; {index} < {count}; {index}++)\n{base}{{\n"
    ));
    let body = format!("{base}    ");
    emit.out.push_str(&format!(
        "{body}ulong {handle} = NativeMethods.{get_call}(handle, (UIntPtr){index});\n"
    ));
    emit.out.push_str(&format!("{body}if ({handle} == 0)\n{body}{{\n"));
    emit.out.push_str(&format!(
        "{body}    throw new InvalidOperationException(\"element of `{name}` is null\");\n"
    ));
    emit.out.push_str(&format!("{body}}}\n"));
    emit.out.push_str(&format!("{body}try\n{body}{{\n"));
    emit.out
        .push_str(&format!("{body}    {decoded}.Add({}({handle}));\n", decoder_name(name)));
    emit.out.push_str(&format!("{body}}}\n{body}finally\n{body}{{\n"));
    emit.out
        .push_str(&format!("{body}    NativeMethods.{}({handle});\n", free_cs_name(name)));
    emit.out.push_str(&format!("{body}}}\n"));
    emit.out.push_str(&format!("{base}}}\n"));
    emit.out.push_str(&format!("{base}{target} = {decoded};\n"));
    if optional {
        emit.out.push_str(&format!("{indent}}}\n"));
    }
}

fn emit_vec_json_decode(out: &mut String, indent: &str, target: &str, call: &str, inner: &TypeRef, idx: usize) {
    let list_ty = csharp_type_for_dto_field(&TypeRef::Vec(Box::new(inner.clone())));
    emit_json_decode(out, indent, target, call, &list_ty, idx);
}

#[allow(clippy::too_many_arguments)]
fn emit_field_decode(out: &mut String, ctx: DecodeCtx<'_>, typ: &TypeDef, field: &FieldDef, target: &str, idx: usize) {
    let ty = effective_ty(field);
    let call = accessor_call(typ, field);
    if needs_len_out(&ty) {
        emit_bytes_decode(out, typ, field, target, &ty, idx);
        return;
    }
    let mut emit = Emitter {
        out,
        indent: "        ",
        target,
        idx,
    };
    match &ty {
        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::Primitive(_) | TypeRef::Duration => {
                let presence = format!("NativeMethods.{}Has(handle)", accessor_cs_name(typ, field));
                emit_scalar_decode(emit.out, emit.indent, target, &call, inner, Some(&presence));
            }
            TypeRef::String | TypeRef::Char | TypeRef::Path => {
                emit_string_decode(emit.out, emit.indent, target, &call, true, idx)
            }
            TypeRef::Json => {
                let dto = csharp_type_for_dto_field(&ty);
                emit_json_decode(emit.out, emit.indent, target, &call, &dto, idx);
            }
            TypeRef::Named(name) => emit_named_decode(&mut emit, ctx, typ, field, name, true),
            TypeRef::Vec(inner) => emit_vec_decode(&mut emit, ctx, typ, field, inner, true),
            TypeRef::Map(_, _) => {
                let dto = csharp_type_for_dto_field(&ty);
                emit_json_decode(emit.out, emit.indent, target, &call, &dto, idx);
            }
            TypeRef::Unit | TypeRef::Optional(_) | TypeRef::Bytes => {}
        },
        TypeRef::Primitive(_) | TypeRef::Duration => {
            emit_scalar_decode(emit.out, emit.indent, target, &call, &ty, None)
        }
        TypeRef::String | TypeRef::Char | TypeRef::Path => {
            emit_string_decode(emit.out, emit.indent, target, &call, false, idx)
        }
        TypeRef::Json => {
            let dto = csharp_type_for_dto_field(&ty);
            emit_json_decode(emit.out, emit.indent, target, &call, &dto, idx);
        }
        TypeRef::Named(name) => emit_named_decode(&mut emit, ctx, typ, field, name, false),
        TypeRef::Vec(inner) => emit_vec_decode(&mut emit, ctx, typ, field, inner, false),
        TypeRef::Map(_, _) => {
            let dto = csharp_type_for_dto_field(&ty);
            emit_json_decode(emit.out, emit.indent, target, &call, &dto, idx);
        }
        TypeRef::Bytes | TypeRef::Unit => {}
    }
}

fn emit_bytes_decode(out: &mut String, typ: &TypeDef, field: &FieldDef, target: &str, ty: &TypeRef, idx: usize) {
    let optional = optional_inner(ty).is_some();
    let ptr = format!("ptr{idx}");
    let len = format!("len{idx}");
    let cs_name = accessor_cs_name(typ, field);
    out.push_str(&format!(
        "        IntPtr {ptr} = NativeMethods.{cs_name}(handle, out UIntPtr {len});\n"
    ));
    if optional {
        emit_optional_guard_open(out, "        ", &format!("{ptr} != IntPtr.Zero"));
        out.push_str(&format!("            {target} = CopyBytes({ptr}, {len});\n"));
        emit_optional_guard_close(out, "        ");
    } else {
        out.push_str(&format!("        {target} = CopyBytes({ptr}, {len});\n"));
    }
}

fn emit_vec_decode(
    emit: &mut Emitter<'_>,
    ctx: DecodeCtx<'_>,
    typ: &TypeDef,
    field: &FieldDef,
    inner: &TypeRef,
    optional: bool,
) {
    let call = accessor_call(typ, field);
    if vec_has_index_accessors(ctx, field) {
        let cs_name = accessor_cs_name(typ, field);
        let len_call = format!("NativeMethods.{cs_name}Len(handle)");
        let get_call = format!("{cs_name}Get");
        match inner {
            TypeRef::Bytes => emit_vec_bytes_decode(emit, &len_call, &get_call, optional),
            TypeRef::Named(name) => emit_vec_named_decode(emit, &len_call, &get_call, name, optional),
            _ => {}
        }
    } else {
        emit_vec_json_decode(emit.out, emit.indent, emit.target, &call, inner, emit.idx);
    }
}

fn emit_named_decode(
    emit: &mut Emitter<'_>,
    ctx: DecodeCtx<'_>,
    typ: &TypeDef,
    field: &FieldDef,
    name: &str,
    optional: bool,
) {
    let call = accessor_call(typ, field);
    if ctx.plan.types.contains(name) {
        emit_handle_decode(emit, &call, name, optional);
    } else {
        emit_handle_json_fallback(emit, &call, name, optional);
    }
}

/// Emit one `<Type>FromHandle` static method per selected type.
pub(super) fn gen_decoder_file(api: &ApiSurface, plan: &Plan, prefix: &str, namespace: &str) -> String {
    let types: HashMap<&str, &TypeDef> = api
        .types
        .iter()
        .filter(|typ| !typ.is_trait)
        .map(|typ| (typ.name.as_str(), typ))
        .collect();
    let mut out = super::files::csharp_file_header();
    out.push_str("using System;\n");
    out.push_str("using System.Collections.Generic;\n");
    out.push_str("using System.Text.Json;\n");
    out.push_str("using System.Text.Json.Serialization;\n\n");
    out.push_str(&crate::backends::csharp::template_env::render(
        "namespace_decl.jinja",
        crate::alef_context! { namespace },
    ));
    out.push('\n');
    out.push_str("internal static class NativeDecoders\n{\n");
    let types_by_name = &types;
    let needs_json = api
        .types
        .iter()
        .filter(|typ| plan.types.contains(&typ.name))
        .flat_map(binding_type_fields)
        .any(|field| {
            let ctx = DecodeCtx {
                plan,
                prefix,
                api,
                types: types_by_name,
            };
            field_needs_json(ctx, field)
        });
    out.push_str(&decoder_json_options(needs_json));
    for typ in api.types.iter().filter(|typ| plan.types.contains(&typ.name)) {
        let ctx = DecodeCtx {
            plan,
            prefix,
            api,
            types: &types,
        };
        out.push_str(&gen_type_decoder(typ, ctx));
    }
    out.push_str("}\n");
    out
}

fn decoder_json_options(needs_json: bool) -> String {
    let mut out = String::new();
    if needs_json {
        out.push_str(
            r#"    private static readonly JsonSerializerOptions JsonOptions = new()
    {
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingDefault,
        Converters = { new JsonStringEnumConverter(JsonNamingPolicy.SnakeCaseLower), new ByteArrayJsonConverter() },
        NumberHandling = JsonNumberHandling.AllowReadingFromString,
    };

"#,
        );
    }
    out.push_str(
        r#"    private static byte[] CopyBytes(IntPtr ptr, UIntPtr len)
    {
        if (ptr == IntPtr.Zero)
        {
            return global::System.Array.Empty<byte>();
        }
        var buffer = new byte[(int)len];
        global::System.Runtime.InteropServices.Marshal.Copy(ptr, buffer, 0, (int)len);
        return buffer;
    }

"#,
    );
    out
}

/// Whether decoding this field needs `JsonOptions` (per-field JSON accessor or a JSON-shaped
/// field), so a bytes-only decoder file emits no unused private field.
fn field_needs_json(ctx: DecodeCtx<'_>, field: &FieldDef) -> bool {
    let ty = effective_ty(field);
    match &ty {
        TypeRef::Json | TypeRef::Map(_, _) => true,
        TypeRef::Named(name) => !ctx.plan.types.contains(name),
        TypeRef::Vec(inner) => !vec_has_index_accessors(ctx, field) && !matches!(inner.as_ref(), TypeRef::Bytes),
        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::Json | TypeRef::Map(_, _) => true,
            TypeRef::Named(name) => !ctx.plan.types.contains(name),
            TypeRef::Vec(inner) => !vec_has_index_accessors(ctx, field) && !matches!(inner.as_ref(), TypeRef::Bytes),
            _ => false,
        },
        _ => false,
    }
}

fn gen_type_decoder(typ: &TypeDef, ctx: DecodeCtx<'_>) -> String {
    let class_name = csharp_type_name(&typ.name);
    let mut out = String::with_capacity(2048);
    out.push_str(&format!(
        "    internal static {class_name} {}({HANDLE_PINVOKE_TYPE} handle)\n    {{\n",
        decoder_name(&typ.name)
    ));
    out.push_str(&format!(
        "        if (handle == 0)\n        {{\n            throw new ArgumentException(\"null handle for {class_name}\");\n        }}\n"
    ));
    let fields: Vec<&FieldDef> = binding_type_fields(typ).collect();
    for (index, field) in fields.iter().enumerate() {
        let target = format!("field{index}");
        emit_local_declaration(&mut out, &target, &effective_ty(field));
        emit_field_decode(&mut out, ctx, typ, field, &target, index);
        out.push('\n');
    }
    out.push_str(&format!("        return new {class_name}\n        {{\n"));
    for (index, field) in fields.iter().enumerate() {
        out.push_str(&format!(
            "            {} = field{index},\n",
            to_csharp_name(&field.name)
        ));
    }
    out.push_str("        };\n    }\n\n");
    out
}

/// The C# name of the generated builder for `type_name`.
pub(super) fn decoder_name(type_name: &str) -> String {
    format!("{}FromHandle", csharp_type_name(type_name))
}
