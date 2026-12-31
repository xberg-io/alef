//! Native (`zero-JSON`) decoding of `Named` results whose types carry large byte fields.
//!
//! The generated Java wrapper used to call `_to_json` on the whole result and
//! `MAPPER.readValue(String, Type.class)`, so a `Bytes` field arrived as a decimal array
//! (~3.6 text bytes per payload byte). For the types this module selects, the facade now builds
//! the record field by field through the FFI accessors: byte buffers are copied with
//! `reinterpret(len).toArray`, collections of `Named`/`Bytes` use the `_len`/`_get` companions,
//! and only fields with no cheaper native shape keep a per-field JSON fallback.

use std::collections::HashMap;

use ahash::AHashSet;
use heck::ToSnakeCase;

use crate::backends::java::type_map::{java_boxed_type, java_type};
use crate::core::ir::{ApiSurface, FieldDef, TypeDef, TypeRef};

/// The type names that get a generated `decode<Type>` method plus accessor method handles.
pub(super) struct Plan {
    pub(super) types: AHashSet<String>,
}

fn effective_ty(field: &FieldDef) -> TypeRef {
    if field.optional && !matches!(field.ty, TypeRef::Optional(_)) {
        TypeRef::Optional(Box::new(field.ty.clone()))
    } else {
        field.ty.clone()
    }
}

fn fields(typ: &TypeDef) -> impl Iterator<Item = &FieldDef> {
    typ.fields.iter().filter(|field| !field.binding_excluded)
}

fn has_direct_bytes(typ: &TypeDef) -> bool {
    fields(typ).any(|field| {
        // `Option<Vec<u8>>` crosses the FFI as the same two-parameter accessor a bare `Vec<u8>`
        // does, and serde renders it as an array of numbers, so a type carrying one is a
        // bytes-carrying type for the same reason a bare-`Bytes` type is.
        field.ty.returns_bytes_out_params()
            || matches!(&field.ty, TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Bytes))
    })
}

fn nested_named_types(typ: &TypeDef) -> Vec<&str> {
    fields(typ)
        .filter_map(|field| match &field.ty {
            TypeRef::Named(name) => Some(name.as_str()),
            TypeRef::Vec(inner) | TypeRef::Optional(inner) => match inner.as_ref() {
                TypeRef::Named(name) => Some(name.as_str()),
                TypeRef::Optional(inner) => match inner.as_ref() {
                    TypeRef::Named(name) => Some(name.as_str()),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        })
        .collect()
}

fn is_data_enum(name: &str, api: &ApiSurface) -> bool {
    api.enums
        .iter()
        .any(|e| e.name == name && e.variants.iter().any(|v| v.is_tuple || !v.fields.is_empty()))
}

fn is_tuple_field(field: &FieldDef) -> bool {
    (field.name.starts_with('_') && field.name[1..].chars().all(|c| c.is_ascii_digit()))
        || field.name.chars().next().is_none_or(|c| c.is_ascii_digit())
}

fn can_decode(typ: &TypeDef, api: &ApiSurface, large: &AHashSet<String>) -> bool {
    if typ.is_opaque || typ.is_trait || typ.has_lifetime_params || typ.has_private_fields {
        return false;
    }
    fields(typ).all(|field| {
        if is_tuple_field(field) || field.serde_flatten || field.newtype_wrapper.is_some() {
            return false;
        }
        let ty = effective_ty(field);
        field_ty_decodable(&ty, api, large)
    })
}

fn named_decodable(name: &str, api: &ApiSurface, large: &AHashSet<String>) -> bool {
    if is_data_enum(name, api) {
        return false;
    }
    large.contains(name)
        || api.types.iter().any(|t| t.name == name && !t.is_opaque && t.has_serde)
        || api.enums.iter().any(|e| e.name == name && e.has_serde)
}

fn field_ty_decodable(ty: &TypeRef, api: &ApiSurface, large: &AHashSet<String>) -> bool {
    match ty {
        TypeRef::Unit => false,
        TypeRef::Named(name) => named_decodable(name, api, large),
        TypeRef::Vec(inner) | TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::Named(name) => named_decodable(name, api, large),
            TypeRef::Optional(inner2) => !matches!(inner2.as_ref(), TypeRef::Named(_)),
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

    let mut memo = HashMap::new();
    let mut large = AHashSet::new();
    for typ in api.types.iter().filter(|typ| !typ.is_trait) {
        let mut visiting = AHashSet::new();
        if reaches_bytes(&typ.name, &types, &mut memo, &mut visiting) {
            large.insert(typ.name.clone());
        }
    }

    let selected = large
        .iter()
        .filter(|name| types.get(name.as_str()).is_some_and(|typ| can_decode(typ, api, &large)))
        .cloned()
        .collect();

    Plan { types: selected }
}

/// The Java component type the decoder assigns to a field.
pub(super) fn component_type(typ: &TypeDef, field: &FieldDef) -> String {
    let effective = effective_ty(field);
    let boxed = field.optional
        || field.default.is_some()
        || field.typed_default.is_some()
        || typ.serde_container_default
        || matches!(field.ty, TypeRef::Duration);
    if boxed {
        java_boxed_type(&effective).into_owned()
    } else {
        java_type(&effective).into_owned()
    }
}

pub(super) fn decoder_name(type_name: &str) -> String {
    format!("decode{type_name}")
}

fn accessor_handle(prefix: &str, type_name: &str, field_name: &str) -> String {
    format!(
        "{}_{}_{}",
        prefix.to_uppercase(),
        type_name.to_snake_case().to_uppercase(),
        field_name.to_snake_case().to_uppercase()
    )
}

fn accessor_symbol(prefix: &str, type_name: &str, field_name: &str) -> String {
    format!("{prefix}_{}_{}", type_name.to_snake_case(), field_name.to_snake_case())
}

fn free_symbol(prefix: &str, type_name: &str) -> String {
    format!(
        "{}_{}_FREE",
        prefix.to_uppercase(),
        type_name.to_snake_case().to_uppercase()
    )
}

fn to_json_symbol(prefix: &str, type_name: &str) -> String {
    format!(
        "{}_{}_TO_JSON",
        prefix.to_uppercase(),
        type_name.to_snake_case().to_uppercase()
    )
}

/// Emit the `MethodHandle` declarations the decoders invoke.
pub(super) fn gen_accessor_handles(api: &ApiSurface, plan: &Plan, prefix: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut declared: AHashSet<String> = AHashSet::new();
    let mut emit = |out: &mut Vec<(String, String)>, handle: String, ffi: String, layout: &str| {
        if declared.insert(handle.clone()) {
            let code = crate::backends::java::template_env::render(
                "method_handle_normal.jinja",
                crate::alef_context! {
                    handle_name => handle.clone(),
                    ffi_name => ffi,
                    layout => layout,
                },
            );
            out.push((handle, code));
        }
    };
    for typ in api.types.iter().filter(|typ| plan.types.contains(&typ.name)) {
        for field in fields(typ) {
            let handle = accessor_handle(prefix, &typ.name, &field.name);
            let ffi = accessor_symbol(prefix, &typ.name, &field.name);
            let ty = effective_ty(field);
            let layout = if ty.returns_bytes_out_params() {
                // Both `Vec<u8>` and `Option<Vec<u8>>` are `(handle, out_len) -> *mut u8`, so the
                // descriptor must carry the out_len parameter for either. Matching only the bare
                // `Bytes` arm left the optional form one `ADDRESS` short, and `invoke(handle, len)`
                // threw `WrongMethodTypeException` before the call left Java (#1090).
                "FunctionDescriptor.of(ValueLayout.ADDRESS, ValueLayout.ADDRESS, ValueLayout.ADDRESS)".to_string()
            } else {
                format!("FunctionDescriptor.of({}, ValueLayout.ADDRESS)", layout_for(&ty, api))
            };
            emit(&mut out, handle.clone(), ffi.clone(), &layout);
            if let Some(inner) = vec_inner(&ty).filter(|inner| vec_has_index_accessors(inner, api)) {
                emit(
                    &mut out,
                    format!("{handle}_LEN"),
                    format!("{ffi}_len"),
                    "FunctionDescriptor.of(ValueLayout.JAVA_LONG, ValueLayout.ADDRESS)",
                );
                let get_layout = if matches!(inner, TypeRef::Bytes) {
                    "FunctionDescriptor.of(ValueLayout.ADDRESS, ValueLayout.ADDRESS, ValueLayout.JAVA_LONG, ValueLayout.ADDRESS)"
                } else {
                    "FunctionDescriptor.of(ValueLayout.ADDRESS, ValueLayout.ADDRESS, ValueLayout.JAVA_LONG)"
                };
                emit(&mut out, format!("{handle}_GET"), format!("{ffi}_get"), get_layout);
            }
            if optional_needs_presence(&ty) {
                emit(
                    &mut out,
                    format!("{handle}_HAS"),
                    crate::codegen::c_consumer::field_presence_symbol(prefix, &typ.name, &field.name),
                    // The FFI presence companion returns `int32_t`; `invoke` widens it to the
                    // caller's `(long)` cast. ~keep
                    "FunctionDescriptor.of(ValueLayout.JAVA_INT, ValueLayout.ADDRESS)",
                );
            }
            if let Some(name) = direct_named(&ty).filter(|name| !plan.types.contains(*name)) {
                let snake = name.to_snake_case();
                emit(
                    &mut out,
                    format!("{}_{}_FREE", prefix.to_uppercase(), snake.to_uppercase()),
                    format!("{prefix}_{snake}_free"),
                    "FunctionDescriptor.ofVoid(ValueLayout.ADDRESS)",
                );
                emit(
                    &mut out,
                    format!("{}_{}_TO_JSON", prefix.to_uppercase(), snake.to_uppercase()),
                    format!("{prefix}_{snake}_to_json"),
                    "FunctionDescriptor.of(ValueLayout.ADDRESS, ValueLayout.ADDRESS)",
                );
            }
            if let Some(name) = vec_named_element(&ty) {
                let snake = name.to_snake_case();
                emit(
                    &mut out,
                    format!("{}_{}_FREE", prefix.to_uppercase(), snake.to_uppercase()),
                    format!("{prefix}_{snake}_free"),
                    "FunctionDescriptor.ofVoid(ValueLayout.ADDRESS)",
                );
            }
        }
    }
    if !plan.types.is_empty() {
        emit(
            &mut out,
            format!("{}_FREE_STRING", prefix.to_uppercase()),
            format!("{prefix}_free_string"),
            "FunctionDescriptor.ofVoid(ValueLayout.ADDRESS)",
        );
    }
    out
}

fn default_init(component: &str) -> &'static str {
    match component {
        "int" | "long" | "short" | "byte" => "0",
        "float" => "0.0f",
        "double" => "0.0d",
        "boolean" => "false",
        "char" => "'\\0'",
        _ => "null",
    }
}

fn vec_has_index_accessors(inner: &TypeRef, api: &ApiSurface) -> bool {
    match inner {
        TypeRef::Bytes => true,
        TypeRef::Named(name) => api.types.iter().any(|t| t.name == *name && t.is_clone),
        _ => false,
    }
}

fn vec_inner(ty: &TypeRef) -> Option<&TypeRef> {
    match ty {
        TypeRef::Vec(inner) => Some(inner.as_ref()),
        TypeRef::Optional(inner) => vec_inner(inner),
        _ => None,
    }
}

fn optional_needs_presence(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Optional(inner) => matches!(inner.as_ref(), TypeRef::Primitive(_) | TypeRef::Duration),
        _ => false,
    }
}

fn layout_for(ty: &TypeRef, api: &ApiSurface) -> String {
    match ty {
        TypeRef::Primitive(prim) => crate::backends::java::type_map::java_ffi_type(prim).to_string(),
        TypeRef::Duration => "ValueLayout.JAVA_LONG".to_string(),
        TypeRef::Optional(inner) => layout_for(inner, api),
        TypeRef::Named(name) if api.enums.iter().any(|e| &e.name == name) => "ValueLayout.JAVA_LONG".to_string(),
        _ => "ValueLayout.ADDRESS".to_string(),
    }
}

fn direct_named(ty: &TypeRef) -> Option<&str> {
    match ty {
        TypeRef::Named(name) => Some(name.as_str()),
        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::Named(name) => Some(name.as_str()),
            _ => None,
        },
        _ => None,
    }
}

fn vec_named_element(ty: &TypeRef) -> Option<&str> {
    match ty {
        TypeRef::Vec(inner) => match inner.as_ref() {
            TypeRef::Named(name) => Some(name.as_str()),
            _ => None,
        },
        TypeRef::Optional(inner) => vec_named_element(inner),
        _ => None,
    }
}

/// Emit one `decode<Type>` static method per selected type.
pub(super) fn gen_decoders(api: &ApiSurface, plan: &Plan, prefix: &str) -> String {
    let types: HashMap<&str, &TypeDef> = api
        .types
        .iter()
        .filter(|typ| !typ.is_trait)
        .map(|typ| (typ.name.as_str(), typ))
        .collect();
    let mut out = String::new();
    for typ in api.types.iter().filter(|typ| plan.types.contains(&typ.name)) {
        out.push_str(&gen_type_decoder(typ, api, plan, prefix, &types));
        out.push('\n');
    }
    out
}

fn gen_type_decoder(
    typ: &TypeDef,
    api: &ApiSurface,
    plan: &Plan,
    prefix: &str,
    types: &HashMap<&str, &TypeDef>,
) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "    private static {} {}(final MemorySegment handle, final Arena arena) throws Throwable {{\n",
        typ.name,
        decoder_name(&typ.name)
    ));
    let mut args = Vec::new();
    for (index, field) in fields(typ).enumerate() {
        let var = format!("field{index}");
        let comp = component_type(typ, field);
        out.push_str(&format!("\t\t{comp} {var} = {};\n", default_init(&comp)));
        emit_field_decode(&mut out, "\t\t", typ, field, &var, plan, prefix, api, types);
        args.push(var);
    }
    out.push_str(&format!("        return new {}({});\n", typ.name, args.join(", ")));
    out.push_str("    }\n");
    out
}

#[allow(clippy::too_many_arguments)]
fn emit_field_decode(
    out: &mut String,
    indent: &str,
    typ: &TypeDef,
    field: &FieldDef,
    var: &str,
    plan: &Plan,
    prefix: &str,
    api: &ApiSurface,
    types: &HashMap<&str, &TypeDef>,
) {
    let ty = effective_ty(field);
    let handle = accessor_handle(prefix, &typ.name, &field.name);
    let free_string = format!("{}_FREE_STRING", prefix.to_uppercase());
    match &ty {
        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool) => {
                out.push_str(&format!(
                    "{indent}if ((long) NativeLib.{handle}_HAS.invoke(handle) != 0) {{\n\
                     {indent}\t{var} = ((long) NativeLib.{handle}.invoke(handle)) != 0;\n\
                     {indent}}}\n"
                ));
            }
            TypeRef::Primitive(_) | TypeRef::Duration => {
                out.push_str(&format!(
                    "{indent}if ((long) NativeLib.{handle}_HAS.invoke(handle) != 0) {{\n\
                     {indent}\t{var} = {cast} NativeLib.{handle}.invoke(handle);\n\
                     {indent}}}\n",
                    cast = cast_for(inner.as_ref())
                ));
            }
            TypeRef::String | TypeRef::Char | TypeRef::Path => {
                out.push_str(&format!(
                    "{indent}{{\n\
                     {indent}\tMemorySegment ptr = (MemorySegment) NativeLib.{handle}.invoke(handle);\n\
                     {indent}\tif (!ptr.equals(MemorySegment.NULL)) {{\n\
                     {indent}\t\t{var} = ptr.reinterpret(Long.MAX_VALUE).getString(0);\n\
                     {indent}\t\tNativeLib.{free_string}.invoke(ptr);\n\
                     {indent}\t}}\n\
                     {indent}}}\n"
                ));
            }
            TypeRef::Bytes => {
                out.push_str(&format!(
                    "{indent}{{\n\
                     {indent}\tMemorySegment len = arena.allocate(ValueLayout.JAVA_LONG);\n\
                     {indent}\tMemorySegment ptr = (MemorySegment) NativeLib.{handle}.invoke(handle, len);\n\
                     {indent}\tif (!ptr.equals(MemorySegment.NULL)) {{\n\
                     {indent}\t\t{var} = ptr.reinterpret(len.get(ValueLayout.JAVA_LONG, 0)).toArray(ValueLayout.JAVA_BYTE);\n\
                     {indent}\t}}\n\
                     {indent}}}\n"
                ));
            }
            TypeRef::Json => {
                out.push_str(&format!(
                    "{indent}{{\n\
                     {indent}\tMemorySegment ptr = (MemorySegment) NativeLib.{handle}.invoke(handle);\n\
                     {indent}\tif (!ptr.equals(MemorySegment.NULL)) {{\n\
                     {indent}\t\t{var} = MAPPER.readValue(readCStringBytes(ptr), Object.class);\n\
                     {indent}\t\tNativeLib.{free_string}.invoke(ptr);\n\
                     {indent}\t}}\n\
                     {indent}}}\n"
                ));
            }
            TypeRef::Named(name) => emit_optional_named(
                out,
                indent,
                var,
                name,
                &handle,
                free_string.as_str(),
                plan,
                prefix,
                types,
            ),
            TypeRef::Vec(inner) => emit_optional_vec(
                out,
                indent,
                var,
                inner.as_ref(),
                &handle,
                plan,
                prefix,
                free_string.as_str(),
                api,
            ),
            TypeRef::Map(_, _) => {
                let map_ty = java_type(&ty);
                out.push_str(&format!(
                    "{indent}{{\n\
                     {indent}\tMemorySegment ptr = (MemorySegment) NativeLib.{handle}.invoke(handle);\n\
                     {indent}\tif (!ptr.equals(MemorySegment.NULL)) {{\n\
                     {indent}\t\t{var} = {read};\n\
                     {indent}\t\tNativeLib.{free_string}.invoke(ptr);\n\
                     {indent}\t}}\n\
                     {indent}}}\n",
                    read = read_bytes(
                        "ptr",
                        &type_reference(&map_ty),
                        &crate::codegen::secret_errors::named_in(&ty)
                    )
                ));
            }
            TypeRef::Unit | TypeRef::Optional(_) => {}
        },
        TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool) => {
            out.push_str(&format!(
                "{indent}{var} = ((long) NativeLib.{handle}.invoke(handle)) != 0;\n"
            ));
        }
        TypeRef::Primitive(_) | TypeRef::Duration => {
            out.push_str(&format!(
                "{indent}{var} = {cast} NativeLib.{handle}.invoke(handle);\n",
                cast = cast_for(&ty)
            ));
        }
        TypeRef::String | TypeRef::Char | TypeRef::Path => {
            out.push_str(&format!(
                "{indent}{{\n\
                 {indent}\tMemorySegment ptr = (MemorySegment) NativeLib.{handle}.invoke(handle);\n\
                 {indent}\tif (!ptr.equals(MemorySegment.NULL)) {{\n\
                 {indent}\t\t{var} = ptr.reinterpret(Long.MAX_VALUE).getString(0);\n\
                 {indent}\t\tNativeLib.{free_string}.invoke(ptr);\n\
                 {indent}\t}} else {{\n\
                 {indent}\t\t{var} = \"\";\n\
                 {indent}\t}}\n\
                 {indent}}}\n"
            ));
        }
        TypeRef::Bytes => {
            out.push_str(&format!(
                "{indent}{{\n\
                 {indent}\tMemorySegment len = arena.allocate(ValueLayout.JAVA_LONG);\n\
                 {indent}\tMemorySegment ptr = (MemorySegment) NativeLib.{handle}.invoke(handle, len);\n\
                 {indent}\tif (!ptr.equals(MemorySegment.NULL)) {{\n\
                 {indent}\t\t{var} = ptr.reinterpret(len.get(ValueLayout.JAVA_LONG, 0)).toArray(ValueLayout.JAVA_BYTE);\n\
                 {indent}\t}} else {{\n\
                 {indent}\t\t{var} = new byte[0];\n\
                 {indent}\t}}\n\
                 {indent}}}\n"
            ));
        }
        TypeRef::Json => {
            out.push_str(&format!(
                "{indent}{{\n\
                 {indent}\tMemorySegment ptr = (MemorySegment) NativeLib.{handle}.invoke(handle);\n\
                 {indent}\tif (!ptr.equals(MemorySegment.NULL)) {{\n\
                 {indent}\t\t{var} = MAPPER.readValue(readCStringBytes(ptr), Object.class);\n\
                 {indent}\t\tNativeLib.{free_string}.invoke(ptr);\n\
                 {indent}\t}}\n\
                 {indent}}}\n"
            ));
        }
        TypeRef::Named(name) => emit_named(
            out,
            indent,
            var,
            name,
            &handle,
            free_string.as_str(),
            plan,
            prefix,
            types,
        ),
        TypeRef::Vec(inner) => emit_vec(
            out,
            indent,
            var,
            inner.as_ref(),
            &handle,
            plan,
            prefix,
            free_string.as_str(),
            api,
        ),
        TypeRef::Map(_, _) => {
            let map_ty = java_type(&ty);
            out.push_str(&format!(
                "{indent}{{\n\
                 {indent}\tMemorySegment ptr = (MemorySegment) NativeLib.{handle}.invoke(handle);\n\
                 {indent}\tif (!ptr.equals(MemorySegment.NULL)) {{\n\
                 {indent}\t\t{var} = {read};\n\
                 {indent}\t\tNativeLib.{free_string}.invoke(ptr);\n\
                 {indent}\t}}\n\
                 {indent}}}\n",
                read = read_bytes(
                    "ptr",
                    &type_reference(&map_ty),
                    &crate::codegen::secret_errors::named_in(&ty)
                )
            ));
        }
        TypeRef::Unit => {}
    }
}

/// The decode of the C string at `ptr` into `token`, the Java spelling of `rust_type`.
fn read_bytes(ptr: &str, token: &str, rust_type: &str) -> String {
    super::helpers::read_json("MAPPER", &format!("readCStringBytes({ptr})"), token, rust_type)
}

fn type_reference(java_type: &str) -> String {
    format!("new com.fasterxml.jackson.core.type.TypeReference<{java_type}>() {{ }}")
}

fn cast_for(ty: &TypeRef) -> &'static str {
    crate::backends::java::gen_bindings::marshal::java_ffi_return_cast(ty)
}

#[allow(clippy::too_many_arguments)]
fn emit_named(
    out: &mut String,
    indent: &str,
    var: &str,
    name: &str,
    handle: &str,
    free_string: &str,
    plan: &Plan,
    prefix: &str,
    types: &HashMap<&str, &TypeDef>,
) {
    if plan.types.contains(name) {
        out.push_str(&format!(
            "{indent}{{\n\
             {indent}\tMemorySegment elem = (MemorySegment) NativeLib.{handle}.invoke(handle);\n\
             {indent}\tif (elem.equals(MemorySegment.NULL)) {{\n\
             {indent}\t\tthrow new IllegalStateException(\"missing {name}\");\n\
             {indent}\t}}\n\
             {indent}\ttry {{\n\
             {indent}\t\t{var} = {decoder}(elem, arena);\n\
             {indent}\t}} finally {{\n\
             {indent}\t\tNativeLib.{free}.invoke(elem);\n\
             {indent}\t}}\n\
             {indent}}}\n",
            decoder = decoder_name(name),
            free = free_symbol(prefix, name),
        ));
    } else if types.get(name).is_some_and(|t| t.has_serde) || !types.contains_key(name) {
        out.push_str(&format!(
            "{indent}{{\n\
             {indent}\tMemorySegment elem = (MemorySegment) NativeLib.{handle}.invoke(handle);\n\
             {indent}\tif (elem.equals(MemorySegment.NULL)) {{\n\
             {indent}\t\tthrow new IllegalStateException(\"missing {name}\");\n\
             {indent}\t}}\n\
             {indent}\ttry {{\n\
             {indent}\t\tMemorySegment jsonPtr = (MemorySegment) NativeLib.{to_json}.invoke(elem);\n\
             {indent}\t\tif (!jsonPtr.equals(MemorySegment.NULL)) {{\n\
             {indent}\t\t\t{var} = {read};\n\
             {indent}\t\t\tNativeLib.{free_string}.invoke(jsonPtr);\n\
             {indent}\t\t}}\n\
             {indent}\t}} finally {{\n\
             {indent}\t\tNativeLib.{free}.invoke(elem);\n\
             {indent}\t}}\n\
             {indent}}}\n",
            to_json = to_json_symbol(prefix, name),
            free = free_symbol(prefix, name),
            read = read_bytes("jsonPtr", &format!("{name}.class"), name)
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_optional_named(
    out: &mut String,
    indent: &str,
    var: &str,
    name: &str,
    handle: &str,
    free_string: &str,
    plan: &Plan,
    prefix: &str,
    types: &HashMap<&str, &TypeDef>,
) {
    if plan.types.contains(name) {
        out.push_str(&format!(
            "{indent}{{\n\
             {indent}\tMemorySegment elem = (MemorySegment) NativeLib.{handle}.invoke(handle);\n\
             {indent}\tif (!elem.equals(MemorySegment.NULL)) {{\n\
             {indent}\t\ttry {{\n\
             {indent}\t\t\t{var} = {decoder}(elem, arena);\n\
             {indent}\t\t}} finally {{\n\
             {indent}\t\t\tNativeLib.{free}.invoke(elem);\n\
             {indent}\t\t}}\n\
             {indent}\t}}\n\
             {indent}}}\n",
            decoder = decoder_name(name),
            free = free_symbol(prefix, name),
        ));
    } else if types.get(name).is_some_and(|t| t.has_serde) || !types.contains_key(name) {
        out.push_str(&format!(
            "{indent}{{\n\
             {indent}\tMemorySegment elem = (MemorySegment) NativeLib.{handle}.invoke(handle);\n\
             {indent}\tif (!elem.equals(MemorySegment.NULL)) {{\n\
             {indent}\t\ttry {{\n\
             {indent}\t\t\tMemorySegment jsonPtr = (MemorySegment) NativeLib.{to_json}.invoke(elem);\n\
             {indent}\t\t\tif (!jsonPtr.equals(MemorySegment.NULL)) {{\n\
             {indent}\t\t\t\t{var} = {read};\n\
             {indent}\t\t\t\tNativeLib.{free_string}.invoke(jsonPtr);\n\
             {indent}\t\t\t}}\n\
             {indent}\t\t}} finally {{\n\
             {indent}\t\t\tNativeLib.{free}.invoke(elem);\n\
             {indent}\t\t}}\n\
             {indent}\t}}\n\
             {indent}}}\n",
            to_json = to_json_symbol(prefix, name),
            free = free_symbol(prefix, name),
            read = read_bytes("jsonPtr", &format!("{name}.class"), name)
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_vec(
    out: &mut String,
    indent: &str,
    var: &str,
    inner: &TypeRef,
    handle: &str,
    plan: &Plan,
    prefix: &str,
    free_string: &str,
    api: &ApiSurface,
) {
    match inner {
        TypeRef::Named(name)
            if plan.types.contains(name) && api.types.iter().any(|t| t.name == *name && t.is_clone) =>
        {
            out.push_str(&format!(
                "{indent}{{\n\
                 {indent}\tlong count = (long) NativeLib.{handle}_LEN.invoke(handle);\n\
                 {indent}\t{var} = new java.util.ArrayList<{element}>((int) count);\n\
                 {indent}\tfor (long i = 0; i < count; i++) {{\n\
                 {indent}\t\tMemorySegment elem = (MemorySegment) NativeLib.{handle}_GET.invoke(handle, i);\n\
                 {indent}\t\tif (elem.equals(MemorySegment.NULL)) {{\n\
                 {indent}\t\t\tthrow new IllegalStateException(\"{name} element is null\");\n\
                 {indent}\t\t}}\n\
                 {indent}\t\ttry {{\n\
                 {indent}\t\t\t{var}.add({decoder}(elem, arena));\n\
                 {indent}\t\t}} finally {{\n\
                 {indent}\t\t\tNativeLib.{free}.invoke(elem);\n\
                 {indent}\t\t}}\n\
                 {indent}\t}}\n\
                 {indent}}}\n",
                element = java_type(&TypeRef::Named(name.clone())),
                decoder = decoder_name(name),
                free = free_symbol(prefix, name),
            ));
        }
        TypeRef::Bytes => {
            out.push_str(&format!(
                "{indent}{{\n\
                 {indent}\tlong count = (long) NativeLib.{handle}_LEN.invoke(handle);\n\
                 {indent}\t{var} = new java.util.ArrayList<>( (int) count);\n\
                 {indent}\tfor (long i = 0; i < count; i++) {{\n\
                 {indent}\t\tMemorySegment len = arena.allocate(ValueLayout.JAVA_LONG);\n\
                 {indent}\t\tMemorySegment ptr = (MemorySegment) NativeLib.{handle}_GET.invoke(handle, i, len);\n\
                 {indent}\t\tif (ptr.equals(MemorySegment.NULL)) {{\n\
                 {indent}\t\t\t{var}.add(new byte[0]);\n\
                 {indent}\t\t}} else {{\n\
                 {indent}\t\t\t{var}.add(ptr.reinterpret(len.get(ValueLayout.JAVA_LONG, 0)).toArray(ValueLayout.JAVA_BYTE));\n\
                 {indent}\t\t}}\n\
                 {indent}\t}}\n\
                 {indent}}}\n"
            ));
        }
        _ => {
            let list_ty = java_type(&TypeRef::Vec(Box::new(inner.clone())));
            out.push_str(&format!(
                "{indent}{{\n\
                 {indent}\tMemorySegment ptr = (MemorySegment) NativeLib.{handle}.invoke(handle);\n\
                 {indent}\tif (!ptr.equals(MemorySegment.NULL)) {{\n\
                 {indent}\t\t{var} = {read};\n\
                 {indent}\t\tNativeLib.{free_string}.invoke(ptr);\n\
                 {indent}\t}}\n\
                 {indent}}}\n",
                read = read_bytes(
                    "ptr",
                    &type_reference(&list_ty),
                    &crate::codegen::secret_errors::named_in(inner)
                )
            ));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_optional_vec(
    out: &mut String,
    indent: &str,
    var: &str,
    inner: &TypeRef,
    handle: &str,
    plan: &Plan,
    prefix: &str,
    free_string: &str,
    api: &ApiSurface,
) {
    match inner {
        TypeRef::Named(name)
            if plan.types.contains(name) && api.types.iter().any(|t| t.name == *name && t.is_clone) =>
        {
            out.push_str(&format!(
                "{indent}{{\n\
                 {indent}\tlong count = (long) NativeLib.{handle}_LEN.invoke(handle);\n\
                 {indent}\tif (count > 0) {{\n\
                 {indent}\t\t{var} = new java.util.ArrayList<{element}>((int) count);\n\
                 {indent}\t\tfor (long i = 0; i < count; i++) {{\n\
                 {indent}\t\t\tMemorySegment elem = (MemorySegment) NativeLib.{handle}_GET.invoke(handle, i);\n\
                 {indent}\t\t\tif (elem.equals(MemorySegment.NULL)) {{\n\
                 {indent}\t\t\t\tthrow new IllegalStateException(\"{name} element is null\");\n\
                 {indent}\t\t\t}}\n\
                 {indent}\t\t\ttry {{\n\
                 {indent}\t\t\t\t{var}.add({decoder}(elem, arena));\n\
                 {indent}\t\t\t}} finally {{\n\
                 {indent}\t\t\t\tNativeLib.{free}.invoke(elem);\n\
                 {indent}\t\t\t}}\n\
                 {indent}\t\t}}\n\
                 {indent}\t}}\n\
                 {indent}}}\n",
                element = java_type(&TypeRef::Named(name.clone())),
                decoder = decoder_name(name),
                free = free_symbol(prefix, name),
            ));
        }
        TypeRef::Bytes => {
            out.push_str(&format!(
                "{indent}{{\n\
                 {indent}\tlong count = (long) NativeLib.{handle}_LEN.invoke(handle);\n\
                 {indent}\tif (count > 0) {{\n\
                 {indent}\t\t{var} = new java.util.ArrayList<>((int) count);\n\
                 {indent}\t\tfor (long i = 0; i < count; i++) {{\n\
                 {indent}\t\t\tMemorySegment len = arena.allocate(ValueLayout.JAVA_LONG);\n\
                 {indent}\t\t\tMemorySegment ptr = (MemorySegment) NativeLib.{handle}_GET.invoke(handle, i, len);\n\
                 {indent}\t\t\tif (ptr.equals(MemorySegment.NULL)) {{\n\
                 {indent}\t\t\t\t{var}.add(new byte[0]);\n\
                 {indent}\t\t\t}} else {{\n\
                 {indent}\t\t\t\t{var}.add(ptr.reinterpret(len.get(ValueLayout.JAVA_LONG, 0)).toArray(ValueLayout.JAVA_BYTE));\n\
                 {indent}\t\t\t}}\n\
                 {indent}\t\t}}\n\
                 {indent}\t}}\n\
                 {indent}}}\n"
            ));
        }
        _ => {
            let list_ty = java_type(&TypeRef::Vec(Box::new(inner.clone())));
            out.push_str(&format!(
                "{indent}{{\n\
                 {indent}\tMemorySegment ptr = (MemorySegment) NativeLib.{handle}.invoke(handle);\n\
                 {indent}\tif (!ptr.equals(MemorySegment.NULL)) {{\n\
                 {indent}\t\t{var} = {read};\n\
                 {indent}\t\tNativeLib.{free_string}.invoke(ptr);\n\
                 {indent}\t}}\n\
                 {indent}}}\n",
                read = read_bytes(
                    "ptr",
                    &type_reference(&list_ty),
                    &crate::codegen::secret_errors::named_in(inner)
                )
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ir::PrimitiveType;

    /// #1045: fields with no cheaper native shape fall back to the per-field JSON accessor, and
    /// that fallback must hand Jackson the raw bytes instead of a UTF-16 `String`.
    #[test]
    fn per_field_json_fallbacks_read_bytes_not_a_string() {
        let api = ApiSurface {
            types: vec![TypeDef {
                name: "SamplePayload".to_string(),
                rust_path: "demo::SamplePayload".to_string(),
                fields: vec![
                    FieldDef {
                        name: "data".to_string(),
                        ty: TypeRef::Bytes,
                        ..FieldDef::default()
                    },
                    FieldDef {
                        name: "attributes".to_string(),
                        ty: TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
                        ..FieldDef::default()
                    },
                ],
                ..TypeDef::default()
            }],
            ..ApiSurface::default()
        };
        let plan = plan(&api);
        assert!(plan.types.contains("SamplePayload"), "the type must be field-decoded");

        let decoders = gen_decoders(&api, &plan, "smp");

        assert!(
            decoders.contains("MAPPER.readValue(readCStringBytes(ptr),"),
            "fallback must parse from bytes:\n{decoders}"
        );
        assert!(
            !decoders.contains("getString(0)"),
            "still decodes a String:\n{decoders}"
        );
        assert!(
            !decoders.contains("String json ="),
            "still builds a String before Jackson:\n{decoders}"
        );
    }

    /// #1045: the issue's shape — `ExtractionResult { results: Vec<ExtractedDocument> }` where the
    /// document carries a `Bytes` field — must be field-decoded, not round-tripped through the
    /// whole-result JSON: the document's byte payload comes from its own accessor, and the
    /// result's element list walks the `_len`/`_get` companions.
    #[test]
    fn extraction_result_shaped_type_decodes_bytes_through_accessors() {
        let document = TypeDef {
            name: "ExtractedDocument".to_string(),
            rust_path: "demo::ExtractedDocument".to_string(),
            is_clone: true,
            has_serde: true,
            fields: vec![
                FieldDef {
                    name: "data".to_string(),
                    ty: TypeRef::Bytes,
                    ..FieldDef::default()
                },
                FieldDef {
                    name: "name".to_string(),
                    ty: TypeRef::String,
                    ..FieldDef::default()
                },
            ],
            ..TypeDef::default()
        };
        let summary = TypeDef {
            name: "ExtractionSummary".to_string(),
            rust_path: "demo::ExtractionSummary".to_string(),
            has_serde: true,
            fields: vec![FieldDef {
                name: "inputs".to_string(),
                ty: TypeRef::Primitive(PrimitiveType::Usize),
                ..FieldDef::default()
            }],
            ..TypeDef::default()
        };
        let result = TypeDef {
            name: "ExtractionResult".to_string(),
            rust_path: "demo::ExtractionResult".to_string(),
            has_serde: true,
            fields: vec![
                FieldDef {
                    name: "results".to_string(),
                    ty: TypeRef::Vec(Box::new(TypeRef::Named("ExtractedDocument".to_string()))),
                    ..FieldDef::default()
                },
                FieldDef {
                    name: "summary".to_string(),
                    ty: TypeRef::Named("ExtractionSummary".to_string()),
                    ..FieldDef::default()
                },
                FieldDef {
                    name: "crawl_final_urls".to_string(),
                    ty: TypeRef::Vec(Box::new(TypeRef::String)),
                    ..FieldDef::default()
                },
            ],
            ..TypeDef::default()
        };
        let api = ApiSurface {
            types: vec![document, summary, result],
            ..ApiSurface::default()
        };

        let plan = plan(&api);
        assert!(
            plan.types.contains("ExtractionResult"),
            "the result must be field-decoded"
        );
        assert!(
            plan.types.contains("ExtractedDocument"),
            "the document must be field-decoded so its Bytes field never crosses as a decimal array"
        );

        let decoders = gen_decoders(&api, &plan, "smp");

        assert!(
            decoders.contains("NativeLib.SMP_EXTRACTED_DOCUMENT_DATA.invoke(handle, len)"),
            "the document's Bytes field must come from its `(handle, out_len)` accessor:\n{decoders}"
        );
        assert!(
            decoders.contains("SMP_EXTRACTION_RESULT_RESULTS_LEN"),
            "the result's element list must walk the `_len` companion:\n{decoders}"
        );
        assert!(
            decoders.contains("SMP_EXTRACTION_RESULT_RESULTS_GET"),
            "the result's element list must walk the `_get` companion:\n{decoders}"
        );
        assert!(
            !decoders.contains("SMP_EXTRACTION_RESULT_TO_JSON"),
            "the result must not fall back to whole-result JSON:\n{decoders}"
        );
    }

    /// #1067: the presence handle must bind the symbol the FFI backend exports
    /// (`{prefix}_{type}_has_{field}`) with its `int32_t` return layout.
    #[test]
    fn presence_handle_binds_the_ffi_field_presence_companion() {
        let api = ApiSurface {
            types: vec![TypeDef {
                name: "SampleSource".to_string(),
                rust_path: "demo::SampleSource".to_string(),
                fields: vec![
                    FieldDef {
                        name: "data".to_string(),
                        ty: TypeRef::Bytes,
                        ..FieldDef::default()
                    },
                    FieldDef {
                        name: "final_newline".to_string(),
                        ty: TypeRef::Primitive(PrimitiveType::Bool),
                        optional: true,
                        ..FieldDef::default()
                    },
                ],
                ..TypeDef::default()
            }],
            ..ApiSurface::default()
        };
        let plan = plan(&api);
        assert!(plan.types.contains("SampleSource"), "the type must be field-decoded");
        let handles = gen_accessor_handles(&api, &plan, "smp");
        let (_, code) = handles
            .iter()
            .find(|(name, _)| name == "SMP_SAMPLE_SOURCE_FINAL_NEWLINE_HAS")
            .expect("presence handle");
        assert!(code.contains("\"smp_sample_source_has_final_newline\""), "{code}");
        assert!(!code.contains("final_newline_has"), "{code}");
        assert!(
            code.contains("FunctionDescriptor.of(ValueLayout.JAVA_INT, ValueLayout.ADDRESS)"),
            "{code}"
        );
    }
}
