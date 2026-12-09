//! P/Invoke declarations for the accessors a C# native decoder calls.

use std::collections::HashSet;

use super::native_decode::{DecodeCtx, direct_named, effective_ty, is_enum, named_has_serde, vec_inner};
use crate::backends::csharp::gen_bindings::marshalling::HANDLE_PINVOKE_TYPE;
use crate::codegen::c_consumer::method_symbol;
use crate::codegen::naming::{csharp_type_name, to_csharp_name};
use crate::core::ir::{FieldDef, PrimitiveType, TypeDef, TypeRef};

pub(super) fn accessor_cs_name(typ: &TypeDef, field: &FieldDef) -> String {
    format!("{}Field{}", csharp_type_name(&typ.name), to_csharp_name(&field.name))
}

pub(super) fn free_cs_name(type_name: &str) -> String {
    format!("{}Free", csharp_type_name(type_name))
}

pub(super) fn to_json_cs_name(type_name: &str) -> String {
    format!("{}ToJson", csharp_type_name(type_name))
}

fn accessor_entry(prefix: &str, typ: &TypeDef, field: &FieldDef) -> String {
    method_symbol(prefix, &typ.name, &field.name)
}

fn free_entry(prefix: &str, type_name: &str) -> String {
    method_symbol(prefix, type_name, "free")
}

fn to_json_entry(prefix: &str, type_name: &str) -> String {
    method_symbol(prefix, type_name, "to_json")
}

pub(super) fn needs_len_out(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Bytes => true,
        TypeRef::Optional(inner) => matches!(inner.as_ref(), TypeRef::Bytes),
        _ => false,
    }
}

pub(super) fn optional_inner(ty: &TypeRef) -> Option<&TypeRef> {
    match ty {
        TypeRef::Optional(inner) => Some(inner.as_ref()),
        _ => None,
    }
}

fn optional_scalar_presence(ty: &TypeRef) -> bool {
    optional_inner(ty).is_some_and(|inner| matches!(inner, TypeRef::Primitive(_) | TypeRef::Duration))
}

fn pinvoke_scalar_type(prim: &PrimitiveType) -> &'static str {
    match prim {
        PrimitiveType::Bool => "int",
        PrimitiveType::U8 => "byte",
        PrimitiveType::U16 => "ushort",
        PrimitiveType::U32 => "uint",
        PrimitiveType::U64 => "ulong",
        PrimitiveType::I8 => "sbyte",
        PrimitiveType::I16 => "short",
        PrimitiveType::I32 => "int",
        PrimitiveType::I64 => "long",
        PrimitiveType::F32 => "float",
        PrimitiveType::F64 => "double",
        PrimitiveType::Usize => "UIntPtr",
        PrimitiveType::Isize => "IntPtr",
    }
}

/// The C# `[DllImport]` return type of one field accessor (before any out-parameter).
fn pinvoke_field_return_type(ty: &TypeRef) -> &'static str {
    match ty {
        TypeRef::Primitive(prim) => pinvoke_scalar_type(prim),
        TypeRef::Duration => "ulong",
        TypeRef::Named(_) => HANDLE_PINVOKE_TYPE,
        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::Named(_) => HANDLE_PINVOKE_TYPE,
            _ => pinvoke_field_return_type(inner),
        },
        _ => "IntPtr",
    }
}

pub(super) fn vec_has_index_accessors(ctx: DecodeCtx<'_>, field: &FieldDef) -> bool {
    if field.sanitized || field.is_set {
        return false;
    }
    let effective = effective_ty(field);
    let Some(inner) = vec_inner(&effective) else {
        return false;
    };
    match inner {
        TypeRef::Bytes => true,
        TypeRef::Named(name) => {
            !is_enum(ctx.api, name)
                && ctx.plan.types.contains(name)
                && ctx
                    .types
                    .get(name.as_str())
                    .is_some_and(|typ| typ.is_clone && !typ.is_copy)
        }
        _ => false,
    }
}

fn emit_import(out: &mut String, entry: &str) {
    out.push_str(&crate::backends::csharp::template_env::render(
        "dll_import_attr.jinja",
        crate::alef_context! { entry_point => entry },
    ));
}

fn emit_decl(
    out: &mut String,
    emitted: &mut HashSet<String>,
    entry: &str,
    cs_name: &str,
    return_type: &str,
    params: &str,
) {
    if emitted.insert(entry.to_string()) {
        emit_import(out, entry);
        out.push_str(&format!(
            "    internal static extern {return_type} {cs_name}({params});\n\n"
        ));
    }
}

pub(super) fn emit_free_decl(out: &mut String, emitted: &mut HashSet<String>, prefix: &str, type_name: &str) {
    emit_decl(
        out,
        emitted,
        &free_entry(prefix, type_name),
        &free_cs_name(type_name),
        "void",
        &format!("{HANDLE_PINVOKE_TYPE} ptr"),
    );
}

pub(super) fn emit_to_json_decl(out: &mut String, emitted: &mut HashSet<String>, prefix: &str, type_name: &str) {
    emit_decl(
        out,
        emitted,
        &to_json_entry(prefix, type_name),
        &to_json_cs_name(type_name),
        "IntPtr",
        &format!("{HANDLE_PINVOKE_TYPE} ptr"),
    );
}

pub(super) fn emit_field_accessor_decl(
    out: &mut String,
    emitted: &mut HashSet<String>,
    prefix: &str,
    typ: &TypeDef,
    field: &FieldDef,
) {
    let ty = effective_ty(field);
    let entry = accessor_entry(prefix, typ, field);
    let cs_name = accessor_cs_name(typ, field);
    let params = if needs_len_out(&ty) {
        format!("{HANDLE_PINVOKE_TYPE} handle, out UIntPtr len")
    } else {
        format!("{HANDLE_PINVOKE_TYPE} handle")
    };
    emit_decl(out, emitted, &entry, &cs_name, pinvoke_field_return_type(&ty), &params);
}

pub(super) fn emit_vec_accessor_decls(
    out: &mut String,
    emitted: &mut HashSet<String>,
    ctx: DecodeCtx<'_>,
    typ: &TypeDef,
    field: &FieldDef,
) {
    if !vec_has_index_accessors(ctx, field) {
        return;
    }
    let entry = accessor_entry(ctx.prefix, typ, field);
    let cs_name = accessor_cs_name(typ, field);
    emit_decl(
        out,
        emitted,
        &format!("{entry}_len"),
        &format!("{cs_name}Len"),
        "UIntPtr",
        &format!("{HANDLE_PINVOKE_TYPE} handle"),
    );
    let effective = effective_ty(field);
    let inner = vec_inner(&effective).expect("vec_has_index_accessors checked the inner type");
    let (return_type, params) = if matches!(inner, TypeRef::Bytes) {
        (
            "IntPtr",
            format!("{HANDLE_PINVOKE_TYPE} handle, UIntPtr index, out UIntPtr len"),
        )
    } else {
        (
            HANDLE_PINVOKE_TYPE,
            format!("{HANDLE_PINVOKE_TYPE} handle, UIntPtr index"),
        )
    };
    emit_decl(
        out,
        emitted,
        &format!("{entry}_get"),
        &format!("{cs_name}Get"),
        return_type,
        &params,
    );
}

pub(super) fn emit_presence_decl(
    out: &mut String,
    emitted: &mut HashSet<String>,
    prefix: &str,
    typ: &TypeDef,
    field: &FieldDef,
) {
    let ty = effective_ty(field);
    if !optional_scalar_presence(&ty) {
        return;
    }
    emit_decl(
        out,
        emitted,
        &crate::codegen::c_consumer::field_presence_symbol(prefix, &typ.name, &field.name),
        &format!("{}Has", accessor_cs_name(typ, field)),
        "int",
        &format!("{HANDLE_PINVOKE_TYPE} handle"),
    );
}

pub(super) fn emit_named_companion_decls(
    out: &mut String,
    emitted: &mut HashSet<String>,
    ctx: DecodeCtx<'_>,
    field: &FieldDef,
) {
    let ty = effective_ty(field);
    let Some(name) = direct_named(&ty) else {
        return;
    };
    if ctx.plan.types.contains(name) {
        emit_free_decl(out, emitted, ctx.prefix, name);
    } else if named_has_serde(ctx.api, name) {
        emit_free_decl(out, emitted, ctx.prefix, name);
        emit_to_json_decl(out, emitted, ctx.prefix, name);
    }
}
