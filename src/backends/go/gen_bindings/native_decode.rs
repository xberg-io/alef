//! Native (`zero-JSON`) decoding of `Named` results whose types carry large byte fields.
//!
//! A `Bytes` field crosses the FFI result JSON as a decimal array — roughly 3.6 text bytes per
//! payload byte — and the generated Go wrapper used to call `_to_json` on the whole result and
//! `json.Unmarshal` it. The FFI layer already exposes per-field accessors (and, for collections
//! of `Bytes`/`Named` elements, `_len`/`_get` companions), so for the types the issue names we
//! build the Go value field by field through those accessors instead. Fields with no cheaper
//! native shape keep the per-field JSON accessor as a fallback; the whole-result JSON path is
//! not used for a type this module decodes.

use std::collections::HashMap;

use ahash::AHashSet;

use crate::backends::go::c_symbols;
use crate::backends::go::type_map::{alef_handle_c_type, go_field_type, go_optional_field_type, go_type};
use crate::codegen::naming::{go_type_name, to_go_name};
use crate::codegen::shared::binding_fields;
use crate::core::ir::{ApiSurface, FieldDef, TypeDef, TypeRef};

use super::types::needs_omitempty_pointer;

fn is_tuple_field(field: &FieldDef) -> bool {
    (field.name.starts_with('_') && field.name[1..].chars().all(|c| c.is_ascii_digit()))
        || field.name.chars().next().is_none_or(|c| c.is_ascii_digit())
}

/// The type names that get a generated `<type>FromHandle` decoder.
pub(super) struct NativeDecodePlan {
    pub(super) types: std::collections::HashSet<String>,
}

/// The inputs every decoder emitter shares.
#[derive(Clone, Copy)]
struct DecodeCtx<'a> {
    plan: &'a NativeDecodePlan,
    ffi_prefix: &'a str,
    types: &'a HashMap<&'a str, &'a TypeDef>,
}

/// A field's effective type, folding `field.optional` into `Optional(..)` exactly the way the
/// FFI accessor generator does.
fn effective_ty(field: &FieldDef) -> TypeRef {
    if field.optional && !matches!(field.ty, TypeRef::Optional(_)) {
        TypeRef::Optional(Box::new(field.ty.clone()))
    } else {
        field.ty.clone()
    }
}

fn binding_type_fields(typ: &TypeDef) -> impl Iterator<Item = &FieldDef> {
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

/// Whether every field of `typ` can be produced by the decoder.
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
        if field.newtype_wrapper.is_some() || field.core_wrapper != crate::core::ir::CoreWrapper::None {
            return false;
        }
        field_ty_decodable(&effective_ty(field), types, large, serde_types, enum_serde)
    })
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
            if enum_serde.contains(name) || large.contains(name) {
                return true;
            }
            serde_types.contains(name) && types.get(name.as_str()).is_some_and(|t| !t.is_opaque)
        }
        TypeRef::Vec(inner) => match inner.as_ref() {
            TypeRef::Named(name) => large.contains(name) || serde_types.contains(name),
            _ => true,
        },
        TypeRef::Map(_, _) => true,
        TypeRef::Optional(inner) => field_ty_decodable(inner, types, large, serde_types, enum_serde),
    }
}

/// Collect the non-opaque types that transitively carry a `Bytes` or `Vec<Bytes>` field and can
/// be decoded field by field.
///
/// An excluded type has no Go struct and no C accessors, so it gets no decoder, and neither does a
/// type with a field that names one: that result stays on the JSON path.
pub(super) fn plan(api: &ApiSurface, exclude_types: &std::collections::HashSet<String>) -> NativeDecodePlan {
    let included = |name: &str| !exclude_types.contains(name);
    let types: HashMap<&str, &TypeDef> = api
        .types
        .iter()
        .filter(|typ| !typ.is_trait && included(&typ.name))
        .map(|typ| (typ.name.as_str(), typ))
        .collect();
    let serde_types: AHashSet<String> = api
        .types
        .iter()
        .filter(|typ| !typ.is_opaque && typ.has_serde && included(&typ.name))
        .map(|typ| typ.name.clone())
        .collect();
    let enum_serde: AHashSet<String> = api
        .enums
        .iter()
        .filter(|e| e.has_serde && included(&e.name))
        .map(|e| e.name.clone())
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
    for typ in api.types.iter().filter(|typ| !typ.is_trait && included(&typ.name)) {
        let mut visiting = AHashSet::new();
        if reaches_bytes(&typ.name, &types, &mut memo, &mut visiting) {
            large.insert(typ.name.clone());
        }
    }

    let decodable: AHashSet<String> = large
        .iter()
        .filter(|name| {
            types.get(name.as_str()).is_some_and(|typ| {
                can_decode(typ, &types, &large, &serde_types, &enum_serde)
                    && !binding_type_fields(typ)
                        .any(|field| exclude_types.iter().any(|excluded| field.ty.references_named(excluded)))
            })
        })
        .cloned()
        .collect();

    // A decoder that names a nested large type which itself failed `can_decode` cannot be used;
    // fall back to whole-result JSON for it rather than calling a decoder that is never emitted.
    let selected: std::collections::HashSet<String> = decodable
        .iter()
        .filter(|name| {
            types.get(name.as_str()).is_some_and(|typ| {
                binding_type_fields(typ)
                    .all(|field| decoder_reference_available(field, &decodable, &serde_types, &enum_serde))
            })
        })
        .cloned()
        .collect();

    NativeDecodePlan { types: selected }
}

fn decoder_reference_available(
    field: &FieldDef,
    decodable: &AHashSet<String>,
    serde_types: &AHashSet<String>,
    enum_serde: &AHashSet<String>,
) -> bool {
    match &field.ty {
        TypeRef::Named(name) => decodable.contains(name) || serde_types.contains(name) || enum_serde.contains(name),
        TypeRef::Vec(inner) => match inner.as_ref() {
            TypeRef::Named(name) => decodable.contains(name) || serde_types.contains(name) || enum_serde.contains(name),
            _ => true,
        },
        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::Named(name) => decodable.contains(name) || serde_types.contains(name) || enum_serde.contains(name),
            TypeRef::Vec(inner) => match inner.as_ref() {
                TypeRef::Named(name) => {
                    decodable.contains(name) || serde_types.contains(name) || enum_serde.contains(name)
                }
                _ => true,
            },
            _ => true,
        },
        _ => true,
    }
}

/// Emit the `<type>FromHandle` decoder for every type the plan selected.
pub(super) fn gen_decoders(
    api: &ApiSurface,
    plan: &NativeDecodePlan,
    ffi_prefix: &str,
    struct_names: &std::collections::HashSet<&str>,
) -> String {
    let types: HashMap<&str, &TypeDef> = api
        .types
        .iter()
        .filter(|typ| !typ.is_trait)
        .map(|typ| (typ.name.as_str(), typ))
        .collect();
    let mut out = String::new();
    for typ in api.types.iter().filter(|typ| plan.types.contains(&typ.name)) {
        out.push_str(&gen_type_decoder(typ, plan, ffi_prefix, struct_names, &types));
        out.push_str("\n\n");
    }
    out
}

fn gen_type_decoder(
    typ: &TypeDef,
    plan: &NativeDecodePlan,
    ffi_prefix: &str,
    struct_names: &std::collections::HashSet<&str>,
    types: &HashMap<&str, &TypeDef>,
) -> String {
    let go_name = go_type_name(&typ.name);
    let type_snake = c_symbols::type_component(&typ.name);
    let handle_ty = alef_handle_c_type(ffi_prefix);
    let mut out = String::with_capacity(2048);
    out.push_str(&format!(
        "// {go_name}FromHandle builds a {go_name} through the FFI field accessors, so byte\n\
         // fields are copied as raw bytes instead of decoded from decimal JSON arrays.\n\
         func {type_snake}FromHandle(handle C.{handle_ty}) (*{go_name}, error) {{\n\
         \tif handle == 0 {{\n\
         \t\treturn nil, fmt.Errorf(\"null handle for {go_name}\")\n\
         \t}}\n\
         \tvar result {go_name}\n"
    ));

    for (index, field) in binding_type_fields(typ).enumerate() {
        let pointer_wrap = !field.optional && needs_omitempty_pointer(typ, field, struct_names);
        let ctx = DecodeCtx {
            plan,
            ffi_prefix,
            types,
        };
        emit_field_decode(&mut out, typ, field, index, pointer_wrap, ctx);
    }
    out.push_str("\treturn &result, nil\n}\n");
    out
}

fn accessor(ffi_prefix: &str, type_snake: &str, field_name: &str) -> String {
    format!("{ffi_prefix}_{type_snake}_{field_name}")
}

fn emit_field_decode(
    out: &mut String,
    typ: &TypeDef,
    field: &FieldDef,
    index: usize,
    pointer_wrap: bool,
    ctx: DecodeCtx<'_>,
) {
    let target = format!("result.{}", to_go_name(&field.name));
    let ty = effective_ty(field);
    match ty {
        TypeRef::Optional(inner) => emit_optional_decode(out, typ, field, index, &target, &inner, ctx),
        other => {
            let decl_ty = go_field_type(field);
            let var = format!("v{index}");
            out.push_str(&format!("\tvar {var} {decl_ty}\n"));
            emit_required_decode(out, typ, field, index, &var, &other, ctx);
            if pointer_wrap {
                out.push_str(&format!("\t{target} = &{var}\n"));
            } else {
                out.push_str(&format!("\t{target} = {var}\n"));
            }
        }
    }
}

fn emit_required_decode(
    out: &mut String,
    typ: &TypeDef,
    field: &FieldDef,
    index: usize,
    var: &str,
    ty: &TypeRef,
    ctx: DecodeCtx<'_>,
) {
    let DecodeCtx { ffi_prefix, .. } = ctx;
    let type_snake = c_symbols::type_component(&typ.name);
    let sym = accessor(ffi_prefix, &type_snake, &field.name);
    match ty {
        TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool) => {
            out.push_str(&format!("\t{var} = C.{sym}(handle) != 0\n"));
        }
        TypeRef::Primitive(_) | TypeRef::Duration => {
            let go_ty = go_type(ty);
            out.push_str(&format!("\t{var} = {go_ty}(C.{sym}(handle))\n"));
        }
        TypeRef::String | TypeRef::Char | TypeRef::Path => {
            out.push_str(&format!(
                "\tif ptr := C.{sym}(handle); ptr != nil {{\n\
                 \t\tdefer C.{ffi_prefix}_free_string(ptr)\n\
                 \t\t{var} = C.GoString(ptr)\n\
                 \t}}\n"
            ));
        }
        TypeRef::Bytes => {
            out.push_str(&format!(
                "\tvar len{index} C.uintptr_t\n\
                 \tif ptr := C.{sym}(handle, &len{index}); ptr != nil {{\n\
                 \t\t{var} = C.GoBytes(unsafe.Pointer(ptr), C.int(len{index}))\n\
                 \t}}\n"
            ));
        }
        TypeRef::Json => {
            out.push_str(&format!(
                "\tif ptr := C.{sym}(handle); ptr != nil {{\n\
                 \t\tdefer C.{ffi_prefix}_free_string(ptr)\n\
                 \t\tif err := json.Unmarshal(cStringBytes(ptr), &{var}); err != nil {{\n\
                 \t\t\treturn nil, fmt.Errorf(\"failed to decode {field_name}: %w\", err)\n\
                 \t\t}}\n\
                 \t}}\n",
                field_name = field.name,
            ));
        }
        TypeRef::Named(name) => {
            emit_named_decode(out, typ, field, var, name, ctx);
        }
        TypeRef::Vec(inner) => emit_vec_decode(out, typ, field, index, var, inner, ctx),
        TypeRef::Map(_, _) => {
            let go_ty = go_type(ty);
            out.push_str(&format!(
                "\tif ptr := C.{sym}(handle); ptr != nil {{\n\
                 \t\tdefer C.{ffi_prefix}_free_string(ptr)\n\
                 \t\tvar decoded {go_ty}\n\
                 \t\tif err := json.Unmarshal(cStringBytes(ptr), &decoded); err != nil {{\n\
                 \t\t\treturn nil, fmt.Errorf(\"failed to decode {field_name}: %w\", err)\n\
                 \t\t}}\n\
                 \t\t{var} = decoded\n\
                 \t}}\n",
                field_name = field.name,
            ));
        }
        TypeRef::Unit | TypeRef::Optional(_) => {}
    }
}

fn emit_named_decode(out: &mut String, typ: &TypeDef, field: &FieldDef, var: &str, name: &str, ctx: DecodeCtx<'_>) {
    let DecodeCtx {
        plan,
        ffi_prefix,
        types,
    } = ctx;
    let type_snake = c_symbols::type_component(&typ.name);
    let sym = accessor(ffi_prefix, &type_snake, &field.name);
    let name_snake = c_symbols::type_component(name);
    if plan.types.contains(name) {
        out.push_str(&format!(
            "\tif elemHandle := C.{sym}(handle); elemHandle != 0 {{\n\
             \t\tdecoded, err := {name_snake}FromHandle(elemHandle)\n\
             \t\tC.{ffi_prefix}_{name_snake}_free(elemHandle)\n\
             \t\tif err != nil {{\n\
             \t\t\treturn nil, err\n\
             \t\t}}\n\
             \t\t{var} = *decoded\n\
             \t}} else {{\n\
             \t\treturn nil, fmt.Errorf(\"missing {field_name}\")\n\
             \t}}\n",
            field_name = field.name,
        ));
    } else if types.get(name).is_some_and(|t| t.has_serde) || !types.contains_key(name) {
        out.push_str(&format!(
            "\tif elemHandle := C.{sym}(handle); elemHandle != 0 {{\n\
             \t\tdefer C.{ffi_prefix}_{name_snake}_free(elemHandle)\n\
             \t\tif jsonPtr := C.{ffi_prefix}_{name_snake}_to_json(elemHandle); jsonPtr != nil {{\n\
             \t\t\tdefer C.{ffi_prefix}_free_string(jsonPtr)\n\
             \t\t\tif err := json.Unmarshal(cStringBytes(jsonPtr), &{var}); err != nil {{\n\
             \t\t\t\treturn nil, fmt.Errorf(\"failed to decode {field_name}: %w\", err)\n\
             \t\t\t}}\n\
             \t\t}}\n\
             \t}} else {{\n\
             \t\treturn nil, fmt.Errorf(\"missing {field_name}\")\n\
             \t}}\n",
            field_name = field.name,
        ));
    }
}

fn emit_optional_decode(
    out: &mut String,
    typ: &TypeDef,
    field: &FieldDef,
    index: usize,
    target: &str,
    inner: &TypeRef,
    ctx: DecodeCtx<'_>,
) {
    let DecodeCtx { ffi_prefix, .. } = ctx;
    let type_snake = c_symbols::type_component(&typ.name);
    let sym = accessor(ffi_prefix, &type_snake, &field.name);
    let has_sym = c_symbols::field_presence_symbol(ffi_prefix, &typ.name, &field.name);
    let var = format!("v{index}");
    let decl_ty = go_optional_field_type(field);
    out.push_str(&format!("\tvar {var} {decl_ty}\n"));
    match inner {
        TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool) => {
            out.push_str(&format!(
                "\tif C.{has_sym}(handle) != 0 {{\n\
                 \t\tv := C.{sym}(handle) != 0\n\
                 \t\t{var} = &v\n\
                 \t}}\n"
            ));
        }
        TypeRef::Primitive(_) | TypeRef::Duration => {
            let base = decl_ty.trim_start_matches('*').to_string();
            out.push_str(&format!(
                "\tif C.{has_sym}(handle) != 0 {{\n\
                 \t\tv := {base}(C.{sym}(handle))\n\
                 \t\t{var} = &v\n\
                 \t}}\n"
            ));
        }
        TypeRef::String | TypeRef::Char | TypeRef::Path => {
            out.push_str(&format!(
                "\tif ptr := C.{sym}(handle); ptr != nil {{\n\
                 \t\tdefer C.{ffi_prefix}_free_string(ptr)\n\
                 \t\tv := C.GoString(ptr)\n\
                 \t\t{var} = &v\n\
                 \t}}\n"
            ));
        }
        TypeRef::Bytes => {
            out.push_str(&format!(
                "\tvar len{index} C.uintptr_t\n\
                 \tif ptr := C.{sym}(handle, &len{index}); ptr != nil {{\n\
                 \t\t{var} = C.GoBytes(unsafe.Pointer(ptr), C.int(len{index}))\n\
                 \t}}\n"
            ));
        }
        TypeRef::Json => {
            out.push_str(&format!(
                "\tif ptr := C.{sym}(handle); ptr != nil {{\n\
                 \t\tdefer C.{ffi_prefix}_free_string(ptr)\n\
                 \t\tvar decoded json.RawMessage\n\
                 \t\tif err := json.Unmarshal(cStringBytes(ptr), &decoded); err != nil {{\n\
                 \t\t\treturn nil, fmt.Errorf(\"failed to decode {field_name}: %w\", err)\n\
                 \t\t}}\n\
                 \t\t{var} = &decoded\n\
                 \t}}\n",
                field_name = field.name,
            ));
        }
        TypeRef::Named(name) => emit_optional_named(out, field, &var, name, &sym, ctx),
        TypeRef::Vec(inner) => emit_optional_vec(out, field, index, &var, inner, &sym, ctx),
        TypeRef::Map(_, _) => {
            // A map is a reference type: `Option<map<..>>` is `map<..>` when `field.optional`
            // carries the option, but `*map<..>` when the type itself is `Optional<Map<..>>`.
            // The local mirrors the emitted struct field, so only take its address in the
            // pointer form. ~keep
            let base = decl_ty.trim_start_matches('*').to_string();
            let assign = if decl_ty.starts_with('*') {
                "&decoded"
            } else {
                "decoded"
            };
            out.push_str(&format!(
                "\tif ptr := C.{sym}(handle); ptr != nil {{\n\
                 \t\tdefer C.{ffi_prefix}_free_string(ptr)\n\
                 \t\tvar decoded {base}\n\
                 \t\tif err := json.Unmarshal(cStringBytes(ptr), &decoded); err != nil {{\n\
                 \t\t\treturn nil, fmt.Errorf(\"failed to decode {field_name}: %w\", err)\n\
                 \t\t}}\n\
                 \t\t{var} = {assign}\n\
                 \t}}\n",
                field_name = field.name,
            ));
        }
        TypeRef::Unit | TypeRef::Optional(_) => {}
    }
    out.push_str(&format!("\t{target} = {var}\n"));
}

fn emit_optional_named(out: &mut String, field: &FieldDef, var: &str, name: &str, sym: &str, ctx: DecodeCtx<'_>) {
    let DecodeCtx {
        plan,
        ffi_prefix,
        types,
    } = ctx;
    let name_snake = c_symbols::type_component(name);
    if plan.types.contains(name) {
        out.push_str(&format!(
            "\tif elemHandle := C.{sym}(handle); elemHandle != 0 {{\n\
             \t\tdecoded, err := {name_snake}FromHandle(elemHandle)\n\
             \t\tC.{ffi_prefix}_{name_snake}_free(elemHandle)\n\
             \t\tif err != nil {{\n\
             \t\t\treturn nil, err\n\
             \t\t}}\n\
             \t\t{var} = decoded\n\
             \t}}\n"
        ));
    } else if types.get(name).is_some_and(|t| t.has_serde) || !types.contains_key(name) {
        out.push_str(&format!(
            "\tif elemHandle := C.{sym}(handle); elemHandle != 0 {{\n\
             \t\tdefer C.{ffi_prefix}_{name_snake}_free(elemHandle)\n\
             \t\tif jsonPtr := C.{ffi_prefix}_{name_snake}_to_json(elemHandle); jsonPtr != nil {{\n\
             \t\t\tdefer C.{ffi_prefix}_free_string(jsonPtr)\n\
             \t\t\tvar decoded {go_name}\n\
             \t\t\tif err := json.Unmarshal(cStringBytes(jsonPtr), &decoded); err != nil {{\n\
             \t\t\t\treturn nil, fmt.Errorf(\"failed to decode {field_name}: %w\", err)\n\
             \t\t\t}}\n\
             \t\t\t{var} = &decoded\n\
             \t\t}}\n\
             \t}}\n",
            go_name = go_type_name(name),
            field_name = field.name,
        ));
    }
}

fn emit_vec_decode(
    out: &mut String,
    typ: &TypeDef,
    field: &FieldDef,
    index: usize,
    var: &str,
    inner: &TypeRef,
    ctx: DecodeCtx<'_>,
) {
    let DecodeCtx {
        plan,
        ffi_prefix,
        types,
    } = ctx;
    let type_snake = c_symbols::type_component(&typ.name);
    let sym = accessor(ffi_prefix, &type_snake, &field.name);
    match inner {
        TypeRef::Named(name) if plan.types.contains(name) && types.get(name.as_str()).is_some_and(|t| t.is_clone) => {
            let element_ty = go_type(&TypeRef::Named(name.clone()));
            let name_snake = c_symbols::type_component(name);
            out.push_str(&format!(
                "\tcount{index} := C.{sym}_len(handle)\n\
                 \t{var} = make([]{element_ty}, 0, int(count{index}))\n\
                 \tfor i{index} := C.uintptr_t(0); i{index} < count{index}; i{index}++ {{\n\
                 \t\telemHandle := C.{sym}_get(handle, i{index})\n\
                 \t\tif elemHandle == 0 {{\n\
                 \t\t\tif err := lastError(); err != nil {{\n\
                 \t\t\t\treturn nil, err\n\
                 \t\t\t}}\n\
                 \t\t\treturn nil, fmt.Errorf(\"{field_name} element %d has a null handle\", i{index})\n\
                 \t\t}}\n\
                 \t\tdecoded, err := {name_snake}FromHandle(elemHandle)\n\
                 \t\tC.{ffi_prefix}_{name_snake}_free(elemHandle)\n\
                 \t\tif err != nil {{\n\
                 \t\t\treturn nil, err\n\
                 \t\t}}\n\
                 \t\t{var} = append({var}, *decoded)\n\
                 \t}}\n",
                field_name = field.name,
            ));
        }
        TypeRef::Bytes => {
            out.push_str(&format!(
                "\tcount{index} := C.{sym}_len(handle)\n\
                 \t{var} = make([][]byte, 0, int(count{index}))\n\
                 \tfor i{index} := C.uintptr_t(0); i{index} < count{index}; i{index}++ {{\n\
                 \t\tvar len{index} C.uintptr_t\n\
                 \t\tif ptr := C.{sym}_get(handle, i{index}, &len{index}); ptr != nil {{\n\
                 \t\t\t{var} = append({var}, C.GoBytes(unsafe.Pointer(ptr), C.int(len{index})))\n\
                 \t\t}} else {{\n\
                 \t\t\t{var} = append({var}, nil)\n\
                 \t\t}}\n\
                 \t}}\n"
            ));
        }
        _ => {
            let go_ty = go_type(&TypeRef::Vec(Box::new(inner.clone())));
            out.push_str(&format!(
                "\tif ptr := C.{sym}(handle); ptr != nil {{\n\
                 \t\tdefer C.{ffi_prefix}_free_string(ptr)\n\
                 \t\tvar decoded {go_ty}\n\
                 \t\tif err := json.Unmarshal(cStringBytes(ptr), &decoded); err != nil {{\n\
                 \t\t\treturn nil, fmt.Errorf(\"failed to decode {field_name}: %w\", err)\n\
                 \t\t}}\n\
                 \t\t{var} = decoded\n\
                 \t}}\n",
                field_name = field.name,
            ));
        }
    }
}

fn emit_optional_vec(
    out: &mut String,
    field: &FieldDef,
    index: usize,
    var: &str,
    inner: &TypeRef,
    sym: &str,
    ctx: DecodeCtx<'_>,
) {
    let DecodeCtx {
        plan,
        ffi_prefix,
        types,
    } = ctx;
    match inner {
        TypeRef::Named(name) if plan.types.contains(name) && types.get(name.as_str()).is_some_and(|t| t.is_clone) => {
            let element_ty = go_type(&TypeRef::Named(name.clone()));
            let name_snake = c_symbols::type_component(name);
            out.push_str(&format!(
                "\tcount{index} := C.{sym}_len(handle)\n\
                 \tif count{index} > 0 {{\n\
                 \t\tdecoded := make([]{element_ty}, 0, int(count{index}))\n\
                 \t\tfor i{index} := C.uintptr_t(0); i{index} < count{index}; i{index}++ {{\n\
                 \t\t\telemHandle := C.{sym}_get(handle, i{index})\n\
                 \t\t\tif elemHandle == 0 {{\n\
                 \t\t\t\tif err := lastError(); err != nil {{\n\
                 \t\t\t\t\treturn nil, err\n\
                 \t\t\t\t}}\n\
                 \t\t\t\treturn nil, fmt.Errorf(\"{field_name} element %d has a null handle\", i{index})\n\
                 \t\t\t}}\n\
                 \t\t\telem, err := {name_snake}FromHandle(elemHandle)\n\
                 \t\t\tC.{ffi_prefix}_{name_snake}_free(elemHandle)\n\
                 \t\t\tif err != nil {{\n\
                 \t\t\t\treturn nil, err\n\
                 \t\t\t}}\n\
                 \t\t\tdecoded = append(decoded, *elem)\n\
                 \t\t}}\n\
                 \t\t{var} = decoded\n\
                 \t}}\n",
                field_name = field.name,
            ));
        }
        TypeRef::Bytes => {
            out.push_str(&format!(
                "\tcount{index} := C.{sym}_len(handle)\n\
                 \tif count{index} > 0 {{\n\
                 \t\tdecoded := make([][]byte, 0, int(count{index}))\n\
                 \t\tfor i{index} := C.uintptr_t(0); i{index} < count{index}; i{index}++ {{\n\
                 \t\t\tvar len{index} C.uintptr_t\n\
                 \t\t\tif ptr := C.{sym}_get(handle, i{index}, &len{index}); ptr != nil {{\n\
                 \t\t\t\tdecoded = append(decoded, C.GoBytes(unsafe.Pointer(ptr), C.int(len{index})))\n\
                 \t\t\t}} else {{\n\
                 \t\t\t\tdecoded = append(decoded, nil)\n\
                 \t\t\t}}\n\
                 \t\t}}\n\
                 \t\t{var} = decoded\n\
                 \t}}\n"
            ));
        }
        _ => {
            let go_ty = go_type(&TypeRef::Vec(Box::new(inner.clone())));
            out.push_str(&format!(
                "\tif ptr := C.{sym}(handle); ptr != nil {{\n\
                 \t\tdefer C.{ffi_prefix}_free_string(ptr)\n\
                 \t\tvar decoded {go_ty}\n\
                 \t\tif err := json.Unmarshal(cStringBytes(ptr), &decoded); err != nil {{\n\
                 \t\t\treturn nil, fmt.Errorf(\"failed to decode {field_name}: %w\", err)\n\
                 \t\t}}\n\
                 \t\t{var} = decoded\n\
                 \t}}\n",
                field_name = field.name,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ir::PrimitiveType;

    fn extraction_result_api() -> ApiSurface {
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
        ApiSurface {
            types: vec![document, summary, result],
            ..ApiSurface::default()
        }
    }

    /// #1045: the issue's shape — `ExtractionResult { results: Vec<ExtractedDocument> }` where the
    /// document carries a `Bytes` field — must be field-decoded: the byte payload comes from the
    /// document's own `(handle, out_len)` accessor and the list walks `_len`/`_get`.
    #[test]
    fn extraction_result_shaped_type_decodes_bytes_through_accessors() {
        let api = extraction_result_api();
        let plan = plan(&api, &Default::default());
        assert!(
            plan.types.contains("ExtractionResult"),
            "the result must be field-decoded"
        );
        assert!(
            plan.types.contains("ExtractedDocument"),
            "the document must be field-decoded so its Bytes field never crosses as a decimal array"
        );

        let struct_names = std::collections::HashSet::new();
        let decoders = gen_decoders(&api, &plan, "smp", &struct_names);

        assert!(
            decoders.contains("C.smp_extracted_document_data(handle, &len0)"),
            "the document's Bytes field must come from its `(handle, out_len)` accessor:\n{decoders}"
        );
        assert!(
            decoders.contains("C.smp_extraction_result_results_len(handle)"),
            "the result's element list must use the `_len` companion:\n{decoders}"
        );
        assert!(
            decoders.contains("C.smp_extraction_result_results_get(handle, i"),
            "the result's element list must use the `_get` companion:\n{decoders}"
        );
        assert!(
            !decoders.contains("smp_extraction_result_to_json"),
            "the result must not fall back to whole-result JSON:\n{decoders}"
        );
    }

    /// #1045: fields with no cheaper native shape keep the per-field JSON accessor, but that
    /// fallback must read the C buffer as bytes, never through a Go string.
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
        let plan = plan(&api, &Default::default());
        assert!(plan.types.contains("SamplePayload"), "the type must be field-decoded");

        let struct_names = std::collections::HashSet::new();
        let decoders = gen_decoders(&api, &plan, "smp", &struct_names);

        assert!(
            decoders.contains("json.Unmarshal(cStringBytes(ptr), &decoded)"),
            "the JSON fallback must read the buffer as bytes:\n{decoders}"
        );
        assert!(
            !decoders.contains("C.GoString("),
            "the JSON fallback must not build a Go string:\n{decoders}"
        );
    }

    #[test]
    fn an_excluded_type_and_the_types_naming_it_get_no_decoder() {
        let api = extraction_result_api();
        let all = plan(&api, &Default::default()).types;
        assert!(all.contains("ExtractedDocument"), "{all:?}");

        let excluded = std::collections::HashSet::from(["ExtractedDocument".to_string()]);
        let remaining = plan(&api, &excluded).types;

        assert!(
            remaining
                .iter()
                .all(|name| name != "ExtractedDocument" && name != "ExtractionResult"),
            "{remaining:?}"
        );
    }
}
