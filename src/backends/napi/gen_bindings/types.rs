//! NAPI-RS struct, opaque type, and static method code generation.

use crate::backends::napi::type_map::{NapiMapper, boundary_type};
use crate::codegen::builder::{ImplBuilder, StructBuilder};
use crate::codegen::generators::binding_helpers::apply_return_newtype_unwrap;
use crate::codegen::generators::{
    self, RustBindingConfig, gen_delegating_deserialize_impl, struct_wants_deserialize_delegation,
};
use crate::codegen::naming::to_node_name;
use crate::codegen::shared::{binding_fields, function_params, partition_methods};
use crate::codegen::type_mapper::TypeMapper;
use crate::core::ir::{EnumDef, FieldDef, MethodDef, TypeDef, TypeRef};
use ahash::AHashSet;
use heck::{ToPascalCase, ToSnakeCase};

use super::enums::string_enum_js_values;
use super::functions::{
    async_unit_returns_result, napi_apply_primitive_casts_to_call_args, napi_gen_call_args, napi_method_param_bindings,
    napi_wrap_return, promoted_required, wrap_promoted_required_body,
};

mod opaque_methods;
#[cfg(test)]
pub(super) use opaque_methods::gen_opaque_instance_method;
pub(super) use opaque_methods::{
    gen_opaque_struct_methods, opaque_instance_method_is_dropped, opaque_static_method_is_dropped,
};

/// Whether the generated NAPI binding declares `field` of `owner` as `Option<T>`, i.e. whether
/// the emitted `.d.ts` spells it `name?: T` and a JS caller may read `undefined` from it.
///
/// ~keep Recorded constructor fields without a default of their own retain their requiredness
/// when `Default` is added for extension fields; a recorded field that carries a default stays
/// optional. Explicit container defaults and types without constructor history still permit
/// sparse input fields.
/// e2e field resolution shares this predicate so its property accesses agree with the binding.
pub(crate) fn napi_field_is_optional(field: &FieldDef, owner: &TypeDef, enums: &[EnumDef]) -> bool {
    let policy = crate::codegen::conversions::ConversionConfig {
        optionalize_defaults: true,
        optionalize_serde_defaults: true,
        serde_default_enums: enums,
        ..Default::default()
    };
    matches!(field.ty, TypeRef::Optional(_)) || field.optional || policy.field_is_optionalized(owner, field)
}

/// Map a struct-field `TypeRef` containing `TypeRef::Bytes` (Rust `Vec<u8>`) to the TS
/// type the generated `JsBytes` wrapper accepts at runtime.
fn ts_type_for_bytes_field(ty: &TypeRef) -> Option<String> {
    fn inner(ty: &TypeRef) -> Option<String> {
        match ty {
            TypeRef::Bytes => Some("Uint8Array | Buffer | Array<number>".to_string()),
            TypeRef::Optional(i) => inner(i).map(|s| format!("{s} | null | undefined")),
            TypeRef::Vec(i) => inner(i).map(|s| format!("Array<{s}>")),
            TypeRef::Map(_k, v) => inner(v).map(|s| format!("Record<string, {s}>")),
            _ => None,
        }
    }
    inner(ty)
}

/// Map a struct-field `TypeRef` naming a `#[napi(string_enum)]` to a TS string-literal union.
///
/// napi-rs emits a string enum as a nominal TS `enum`, so a caller writing the plain literal the
/// enum accepts at runtime — `{ kind: "uri" }` — is rejected with *"Type '\"uri\"' is not
/// assignable to type 'ExtractInputKind'"*, even though the value is exactly what the binding
/// expects. Declaring the field as the union of the enum's own runtime values keeps the nominal
/// type usable while also accepting the literals, which is how the enum is documented and how
/// every JS caller naturally writes it.
///
/// The union comes from [`string_enum_js_values`], which mirrors the enum emitter, so the two
/// cannot drift. Enums that are not emitted as string enums yield `None` and keep the nominal type.
///
/// ~keep That mirroring covers WHICH variants exist, not just how each one spells its value:
/// `string_enum_js_values` filters through `codegen::conversions::enum_variant_declaration`, so a
/// foreign cfg-gated variant `gen_enum` proves unreachable and omits from the emitted Rust enum
/// never reaches this attribute either. Emitting it here made `ts_type` advertise a literal the
/// Rust side cannot represent.
fn ts_type_for_string_enum_field(
    ty: &TypeRef,
    enums: &[EnumDef],
    core_import: &str,
    configured_features: Option<&std::collections::HashSet<&str>>,
    types: &[TypeDef],
) -> Option<String> {
    fn inner(
        ty: &TypeRef,
        enums: &[EnumDef],
        core_import: &str,
        configured_features: Option<&std::collections::HashSet<&str>>,
        types: &[TypeDef],
    ) -> Option<String> {
        match ty {
            TypeRef::Named(name) => {
                let enum_def = enums.iter().find(|e| e.name == *name)?;
                let is_host_enum = crate::codegen::cfg::is_host_owned_rust_path(core_import, &enum_def.rust_path);
                let values = string_enum_js_values(enum_def, is_host_enum, configured_features, types)?;
                Some(format!(
                    "{} | {}",
                    name,
                    values
                        .iter()
                        .map(|value| format!("'{value}'"))
                        .collect::<Vec<_>>()
                        .join(" | ")
                ))
            }
            TypeRef::Optional(i) => {
                inner(i, enums, core_import, configured_features, types).map(|s| format!("{s} | null | undefined"))
            }
            TypeRef::Vec(i) => inner(i, enums, core_import, configured_features, types).map(|s| format!("Array<{s}>")),
            TypeRef::Map(_k, v) => {
                inner(v, enums, core_import, configured_features, types).map(|s| format!("Record<string, {s}>"))
            }
            _ => None,
        }
    }
    inner(ty, enums, core_import, configured_features, types)
}

/// The `Vec<f32>`/`Vec<Vec<f32>>` binding shape of a struct field, if it crosses as a
/// `Float32Array`. Used for the manual `Clone`/`Default` impls and serde adapters, because
/// `napi::bindgen_prelude::Float32Array` implements neither `Clone` nor `Default`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Float32Field {
    Direct,
    Optional,
    Vec,
    OptionalVec,
}

fn float32_field_shape(field: &FieldDef, owner: &TypeDef, enums: &[EnumDef]) -> Option<Float32Field> {
    let inner = match &field.ty {
        TypeRef::Optional(inner) => inner.as_ref(),
        other => other,
    };
    let optional = napi_field_is_optional(field, owner, enums);
    if let TypeRef::Vec(vi) = inner
        && crate::backends::napi::type_map::is_f32_vec(vi)
    {
        return Some(if optional {
            Float32Field::OptionalVec
        } else {
            Float32Field::Vec
        });
    }
    if crate::backends::napi::type_map::is_f32_vec(inner) {
        return Some(if optional {
            Float32Field::Optional
        } else {
            Float32Field::Direct
        });
    }
    None
}

fn float32_clone_expr(name: &str, shape: Float32Field) -> String {
    const NEW: &str = "napi::bindgen_prelude::Float32Array::new";
    match shape {
        Float32Field::Direct => format!("{NEW}(self.{name}.to_vec())"),
        Float32Field::Optional => format!("self.{name}.as_ref().map(|v| {NEW}(v.to_vec()))"),
        Float32Field::Vec => format!("self.{name}.iter().map(|v| {NEW}(v.to_vec())).collect()"),
        Float32Field::OptionalVec => {
            format!("self.{name}.as_ref().map(|items| items.iter().map(|v| {NEW}(v.to_vec())).collect())")
        }
    }
}

fn float32_default_expr(shape: Float32Field) -> String {
    match shape {
        Float32Field::Direct => "napi::bindgen_prelude::Float32Array::new(Vec::new())".to_string(),
        _ => "Default::default()".to_string(),
    }
}

fn float32_serde_module(shape: Float32Field) -> &'static str {
    match shape {
        Float32Field::Direct => "crate::alef_float32_array_serde",
        Float32Field::Optional => "crate::alef_optional_float32_array_serde",
        Float32Field::Vec => "crate::alef_vec_float32_array_serde",
        Float32Field::OptionalVec => "crate::alef_optional_vec_float32_array_serde",
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn gen_struct(
    typ: &TypeDef,
    mapper: &NapiMapper,
    prefix: &str,
    has_serde: bool,
    opaque_types: &ahash::AHashSet<String>,
    never_skip_cfg_field_names: &[String],
    enums: &[EnumDef],
    core_import: &str,
    core_to_binding_convertible: &ahash::AHashSet<String>,
    configured_features: Option<&std::collections::HashSet<&str>>,
    types: &[TypeDef],
) -> String {
    let has_serde_with_field = has_serde
        && binding_fields(&typ.fields).any(|f| match &f.ty {
            TypeRef::Map(_k, v) => {
                matches!(v.as_ref(), TypeRef::Bytes)
                    || matches!(v.as_ref(), TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Bytes))
            }
            TypeRef::Optional(inner) => matches!(inner.as_ref(), TypeRef::Map(_k, v)
                if matches!(v.as_ref(), TypeRef::Bytes)
                    || matches!(v.as_ref(), TypeRef::Vec(vi) if matches!(vi.as_ref(), TypeRef::Bytes))),
            _ => false,
        });

    let has_float32_field = binding_fields(&typ.fields).any(|f| float32_field_shape(f, typ, enums).is_some());
    let carried_fields: Vec<&FieldDef> = crate::codegen::skipped_fields::carried_skipped_fields(typ).collect();
    let manual_object = !carried_fields.is_empty();

    let mut struct_builder = StructBuilder::new(&format!("{prefix}{}", typ.name));
    if !manual_object {
        struct_builder.add_attr(&format!("napi(object, js_name = \"{}\")", typ.name));
    }
    if has_serde && has_serde_with_field {
        struct_builder.add_attr("serde_with::serde_as");
    }
    // `napi::bindgen_prelude::Float32Array` is neither `Clone` nor `Default`, so a struct with a
    // `Vec<f32>` field gets hand-written impls below instead of the derives. ~keep
    if !has_float32_field {
        struct_builder.add_derive("Clone");
        struct_builder.add_derive("Default");
    }
    // napi has no per-language "serializable opaque" carve-out (unlike pyo3's
    // `serializable_opaque_type_names`), so an opaque field always disqualifies delegation here.
    let opaque_type_names: Vec<String> = opaque_types.iter().cloned().collect();
    let delegate_deserialize = has_serde
        && core_to_binding_convertible.contains(&typ.name)
        && struct_wants_deserialize_delegation(typ, &opaque_type_names, &[]);
    if has_serde {
        struct_builder.add_derive("serde::Serialize");
        if !delegate_deserialize {
            struct_builder.add_derive("serde::Deserialize");
        }
    }
    let dto_name = format!("__Alef{prefix}{}NapiObject", typ.name);
    let mut dto_builder = if manual_object {
        let mut builder = StructBuilder::new(&dto_name);
        builder.add_attr(&format!("napi(object, js_name = \"{}\")", typ.name));
        Some(builder)
    } else {
        None
    };

    let map_bytes_field_type = |ty: &TypeRef| -> String {
        fn replace_bytes(ty: &TypeRef, mapper: &NapiMapper) -> String {
            match ty {
                TypeRef::Bytes => "JsBytes".to_string(),
                TypeRef::Optional(inner) => format!("Option<{}>", replace_bytes(inner, mapper)),
                // A map's float vectors stay `Array<number>`: `Float32Array` is neither `Clone`
                // nor serde, and only the sequence shapes have adapters for it. ~keep
                TypeRef::Map(_, v) if v.contains_f32() => mapper.map_type(ty),
                TypeRef::Map(k, v) => {
                    format!("HashMap<{}, {}>", replace_bytes(k, mapper), replace_bytes(v, mapper))
                }
                TypeRef::Vec(inner) => {
                    if crate::backends::napi::type_map::is_f32_vec(ty) {
                        crate::backends::napi::type_map::FLOAT32_ARRAY.to_string()
                    } else {
                        format!("Vec<{}>", replace_bytes(inner, mapper))
                    }
                }
                other => mapper.map_type(other),
            }
        }
        replace_bytes(ty, mapper)
    };

    let _ = never_skip_cfg_field_names;
    for field in binding_fields(&typ.fields) {
        // Opaque NAPI classes (e.g. JsVisitorHandle) cannot be embedded in `#[napi(object)]`
        let (base_type, already_optional): (String, bool) = match &field.ty {
            TypeRef::Named(name) if opaque_types.contains(name) => {
                ("napi::bindgen_prelude::Object<'static>".to_string(), false)
            }
            TypeRef::Optional(inner) => {
                if let TypeRef::Named(name) = inner.as_ref() {
                    if opaque_types.contains(name) {
                        ("Option<napi::bindgen_prelude::Object<'static>>".to_string(), true)
                    } else {
                        (map_bytes_field_type(&field.ty), true)
                    }
                } else {
                    (map_bytes_field_type(&field.ty), true)
                }
            }
            _ => (map_bytes_field_type(&field.ty), false),
        };
        let field_type = if napi_field_is_optional(field, typ, enums) && !already_optional {
            format!("Option<{base_type}>")
        } else {
            base_type
        };
        // The napi `js_name` is the public JS identifier and must come from casing policy
        // (`to_node_name`) alone, never from `field.serde_rename` -- that field is the JSON
        // wire name (set by `#[serde(rename = "...")]` on the core struct for reasons that
        // can be entirely unrelated to this napi binding, e.g. an external HTTP API's field
        // name) and is a separate name surface. Reading `alef::codegen::naming`'s
        // "serde_rename/serde_rename_all define wire names only; they must not be used as
        // host-language public identifier casing rules" -- bleeding the wire rename into
        // `js_name` here previously made the compiled `.node` artifact expose e.g. `max_chars`
        // while `gen_dts` (this backend's `.d.ts` generator, a few files over) independently
        // computed `maxCharacters` for the very same field from the very same IR, since it
        // never consulted `serde_rename` in the first place. The two generators disagreed
        // about one field on one struct; this makes the wire name irrelevant to `js_name` so
        // they can't diverge again. ~keep
        let js_name = to_node_name(&field.name);
        let wire_name = crate::codegen::naming::wire_field_name(
            &field.name,
            field.serde_rename.as_deref(),
            typ.serde_rename_all.as_deref(),
        );
        let ts_type_override = ts_type_for_bytes_field(&field.ty)
            .or_else(|| ts_type_for_string_enum_field(&field.ty, enums, core_import, configured_features, types));
        let napi_attr_inner: Vec<String> = {
            let mut v = vec![];
            if js_name != field.name {
                v.push(format!("js_name = \"{}\"", js_name));
            }
            if let Some(ts) = &ts_type_override {
                v.push(format!("ts_type = \"{}\"", ts));
            }
            v
        };
        let float32_shape = float32_field_shape(field, typ, enums);
        let mut attrs = if !napi_attr_inner.is_empty() {
            vec![format!("napi({})", napi_attr_inner.join(", "))]
        } else {
            vec![]
        };

        if has_serde && let Some(shape) = float32_shape {
            attrs.push(format!("serde(with = \"{}\")", float32_serde_module(shape)));
        }

        // Wire (JSON) renaming is independent of the JS-visible `js_name` above -- a field can
        // be `maxCharacters` in JS while still serializing as `max_chars` over JSON (or vice
        // versa). Emit `#[serde(rename = ...)]` from the field's own wire name only.
        if has_serde && wire_name != field.name {
            attrs.push(format!("serde(rename = \"{}\")", wire_name));
        }

        fn contains_vec_u8(ty: &TypeRef) -> bool {
            match ty {
                TypeRef::Bytes => true,
                TypeRef::Vec(inner) => matches!(inner.as_ref(), TypeRef::Bytes),
                TypeRef::Optional(inner) => contains_vec_u8(inner),
                TypeRef::Map(_k, v) => contains_vec_u8(v),
                _ => false,
            }
        }
        let has_vec_u8 = contains_vec_u8(&field.ty);
        if has_serde && has_vec_u8 {
            match &field.ty {
                TypeRef::Map(_k, v)
                    if matches!(v.as_ref(), TypeRef::Bytes)
                        || matches!(v.as_ref(), TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Bytes)) =>
                {
                    attrs.push("serde_as(as = \"HashMap<_, serde_with::Bytes>\")".to_string());
                }
                _ => {}
            }
        }

        let is_opaque_field = match &field.ty {
            TypeRef::Named(name) if opaque_types.contains(name) => true,
            TypeRef::Optional(inner) => {
                matches!(inner.as_ref(), TypeRef::Named(name) if opaque_types.contains(name))
            }
            _ => false,
        };
        // Emit `#[serde(skip)]` for opaque fields and cfg-gated trait-bridge fields (their
        let skip_cfg_bridge_field = field.cfg.is_some() && !never_skip_cfg_field_names.contains(&field.name);
        if has_serde && (is_opaque_field || skip_cfg_bridge_field) {
            attrs.push("serde(skip)".to_string());
        } else if has_serde && crate::codegen::serde_default::rust_default(typ, field, prefix, enums).is_some() {
            // A struct that reaches the core as JSON must leave the key out, not send `null`.
            attrs.push("serde(skip_serializing_if = \"Option::is_none\")".to_string());
        }
        let sanitized_field_doc = if field.doc.is_empty() {
            String::new()
        } else {
            crate::codegen::doc_emission::sanitize_rust_idioms(
                &field.doc,
                crate::codegen::doc_emission::DocTarget::TsDoc,
            )
        };
        if let Some(dto_builder) = dto_builder.as_mut() {
            let dto_attrs: Vec<String> = attrs.iter().filter(|attr| attr.starts_with("napi(")).cloned().collect();
            let main_attrs: Vec<String> = attrs
                .iter()
                .filter(|attr| !attr.starts_with("napi("))
                .cloned()
                .collect();
            struct_builder.add_field_with_doc(&field.name, &field_type, main_attrs, &sanitized_field_doc);
            dto_builder.add_field_with_doc(&field.name, &field_type, dto_attrs, &sanitized_field_doc);
        } else {
            struct_builder.add_field_with_doc(&field.name, &field_type, attrs, &sanitized_field_doc);
        }
    }

    let carried_type_paths: std::collections::HashMap<String, String> = types
        .iter()
        .filter(|type_def| !type_def.rust_path.is_empty())
        .map(|type_def| (type_def.name.clone(), type_def.rust_path.replace('-', "_")))
        .chain(
            enums
                .iter()
                .filter(|enum_def| !enum_def.rust_path.is_empty())
                .map(|enum_def| (enum_def.name.clone(), enum_def.rust_path.replace('-', "_"))),
        )
        .collect();
    let mut carried_specs: Vec<(String, String)> = Vec::with_capacity(carried_fields.len());
    for field in &carried_fields {
        let core_type =
            crate::codegen::skipped_fields::carried_core_type(field, core_import, Some(&carried_type_paths), &[]);
        let mut attrs = vec!["allow(dead_code)".to_string()];
        if has_serde {
            attrs.push("serde(skip)".to_string());
        }
        let carry_name = crate::codegen::skipped_fields::carried_field_name(&field.name);
        let storage_type = format!("Option<{core_type}>");
        struct_builder.add_private_field_with_doc(&carry_name, &storage_type, attrs, "");
        carried_specs.push((carry_name, storage_type));
    }

    let body = struct_builder.build();
    let mut out = String::new();
    let sanitized_doc =
        crate::codegen::doc_emission::sanitize_rust_idioms(&typ.doc, crate::codegen::doc_emission::DocTarget::TsDoc);
    crate::codegen::doc_emission::emit_rustdoc(&mut out, &sanitized_doc, "");
    out.push_str(&body);
    if let Some(dto_builder) = dto_builder {
        let visible_fields: Vec<&FieldDef> = binding_fields(&typ.fields).collect();
        out.push_str(&format!("\n{}\n", dto_builder.build()));
        out.push_str(&gen_napi_manual_object_impls(
            typ,
            prefix,
            &dto_name,
            &visible_fields,
            &carried_specs,
        ));
    }
    if has_float32_field {
        let binding_name = format!("{prefix}{}", typ.name);
        let fields: Vec<_> = binding_fields(&typ.fields).collect();
        let mut clone_fields: Vec<String> = fields
            .iter()
            .map(|field| {
                let expr = float32_field_shape(field, typ, enums).map_or_else(
                    || format!("self.{}.clone()", field.name),
                    |shape| float32_clone_expr(&field.name, shape),
                );
                format!("            {}: {expr},", field.name)
            })
            .collect();
        let mut default_fields: Vec<String> = fields
            .iter()
            .map(|field| {
                let expr = float32_field_shape(field, typ, enums)
                    .map_or_else(|| "Default::default()".to_string(), float32_default_expr);
                format!("            {}: {expr},", field.name)
            })
            .collect();
        for field in &carried_fields {
            let carry_name = crate::codegen::skipped_fields::carried_field_name(&field.name);
            clone_fields.push(format!("            {carry_name}: self.{carry_name}.clone(),"));
            default_fields.push(format!("            {carry_name}: None,"));
        }
        out.push_str(&format!(
            "\nimpl Clone for {binding_name} {{\n    fn clone(&self) -> Self {{\n        Self {{\n{}\n        }}\n    }}\n}}\n",
            clone_fields.join("\n")
        ));
        out.push_str(&format!(
            "\nimpl Default for {binding_name} {{\n    fn default() -> Self {{\n        Self {{\n{}\n        }}\n    }}\n}}\n",
            default_fields.join("\n")
        ));
    }
    if delegate_deserialize {
        out.push_str(&gen_delegating_deserialize_impl(typ, core_import, prefix, &[]));
    }
    out
}

/// Manual NAPI object bridge for a binding type that carries private skipped-field storage.
///
/// `#[napi(object)]` only accounts for public fields and reconstructs the struct exhaustively, so
/// the carried fields live on a private-visibility mirror binding instead. A helper DTO with the
/// visible fields provides the JS object conversion; the binding's public JS surface stays the DTO's.
fn gen_napi_manual_object_impls(
    typ: &TypeDef,
    prefix: &str,
    dto_name: &str,
    visible_fields: &[&FieldDef],
    carried_specs: &[(String, String)],
) -> String {
    let binding_name = format!("{prefix}{}", typ.name);
    let carry_struct = format!("__AlefCarried{binding_name}");
    let hidden_property = format!("__alef_carried_state_{binding_name}");
    let mut destruct_names: Vec<String> = visible_fields
        .iter()
        .map(|field| crate::codegen::naming::internal_rust_identifier(&field.name))
        .collect();
    destruct_names.extend(carried_specs.iter().map(|(name, _)| name.clone()));
    let destruct_pattern = format!("{}, ..", destruct_names.join(", "));
    let dto_inits: Vec<String> = visible_fields
        .iter()
        .map(|field| crate::codegen::naming::internal_rust_identifier(&field.name))
        .collect();
    let carry_inits: Vec<String> = carried_specs.iter().map(|(name, _)| format!("{name}: None")).collect();
    let carry_struct_body: String = carried_specs
        .iter()
        .map(|(name, ty)| format!("    {name}: {ty},\n"))
        .collect();
    let carry_shorthand: Vec<String> = carried_specs.iter().map(|(name, _)| name.clone()).collect();
    let mut from_inits: Vec<String> = visible_fields
        .iter()
        .map(|field| {
            let ident = crate::codegen::naming::internal_rust_identifier(&field.name);
            format!("{ident}: dto.{ident}")
        })
        .collect();
    from_inits.extend(
        carried_specs
            .iter()
            .map(|(name, _)| format!("{name}: __alef_carried.{name}")),
    );
    format!(
        "\n#[derive(Clone)]\nstruct {carry_struct} {{\n{carry_struct_body}}}\n\
         impl napi::bindgen_prelude::ToNapiValue for {binding_name} {{\n    \
         unsafe fn to_napi_value(env: napi::bindgen_prelude::sys::napi_env, val: {binding_name}) \
         -> napi::bindgen_prelude::Result<napi::bindgen_prelude::sys::napi_value> {{\n        \
         let {binding_name} {{ {destruct_pattern} }} = val;\n        \
         let dto = {dto_name} {{ {dto_inits} }};\n        \
         let __alef_js_obj = unsafe {{ <{dto_name} as napi::bindgen_prelude::ToNapiValue>::to_napi_value(env, dto)? }};\n        \
         let __alef_carry = {carry_struct} {{ {carry_shorthand} }};\n        \
         let __alef_external = unsafe {{\n            \
         <napi::bindgen_prelude::External<{carry_struct}> as napi::bindgen_prelude::ToNapiValue>::to_napi_value(\n                \
         env,\n                napi::bindgen_prelude::External::new(__alef_carry),\n            )?\n        }};\n        \
         let __alef_descriptor = napi::sys::napi_property_descriptor {{\n            \
         utf8name: c\"{hidden_property}\".as_ptr(),\n            \
         name: std::ptr::null_mut(),\n            method: None,\n            getter: None,\n            setter: None,\n            \
         value: __alef_external,\n            attributes: napi::sys::PropertyAttributes::default,\n            \
         data: std::ptr::null_mut(),\n        }};\n        \
         let __alef_status = unsafe {{ napi::sys::napi_define_properties(env, __alef_js_obj, 1, &__alef_descriptor) }};\n        \
         if __alef_status != napi::sys::Status::napi_ok {{\n            \
         return Err(napi::Error::new(\n                napi::Status::GenericFailure,\n                \
         format!(\"napi_define_properties failed for carried state: {{__alef_status}}\"),\n            ));\n        \
         }}\n        \
         Ok(__alef_js_obj)\n    \
         }}\n}}\n\
         impl napi::bindgen_prelude::FromNapiValue for {binding_name} {{\n    \
         unsafe fn from_napi_value(env: napi::bindgen_prelude::sys::napi_env, napi_val: \
         napi::bindgen_prelude::sys::napi_value) -> napi::bindgen_prelude::Result<Self> {{\n        \
         let dto = unsafe {{ <{dto_name} as napi::bindgen_prelude::FromNapiValue>::from_napi_value(env, napi_val)? }};\n        \
         let __alef_hidden_name = c\"{hidden_property}\".as_ptr();\n        \
         let mut __alef_has_carried = false;\n        \
         let __alef_has_status = unsafe {{ napi::sys::napi_has_named_property(env, napi_val, __alef_hidden_name, &mut __alef_has_carried) }};\n        \
         let __alef_carried = if __alef_has_status == napi::sys::Status::napi_ok && __alef_has_carried {{\n            \
         let mut __alef_hidden = std::ptr::null_mut();\n            \
         let __alef_get_status = unsafe {{ napi::sys::napi_get_named_property(env, napi_val, __alef_hidden_name, &mut __alef_hidden) }};\n            \
         if __alef_get_status == napi::sys::Status::napi_ok {{\n                \
         let __alef_external = unsafe {{ <napi::bindgen_prelude::ExternalRef<{carry_struct}> as napi::bindgen_prelude::FromNapiValue>::from_napi_value(env, __alef_hidden)? }};\n                \
         (*__alef_external).clone()\n            \
         }} else {{\n                \
         {carry_struct} {{ {carry_inits} }}\n            \
         }}\n        \
         }} else {{\n            \
         {carry_struct} {{ {carry_inits} }}\n        \
         }};\n        \
         Ok(Self {{ {from_inits} }})\n    \
         }}\n}}\n\
         impl napi::bindgen_prelude::ValidateNapiValue for {binding_name} {{}}\n\
         impl napi::bindgen_prelude::TypeName for {binding_name} {{\n    \
         fn type_name() -> &'static str {{ \"{binding_name}\" }}\n    \
         fn value_type() -> napi::ValueType {{ napi::ValueType::Object }}\n}}\n",
        destruct_pattern = destruct_pattern,
        dto_inits = dto_inits.join(", "),
        carry_shorthand = carry_shorthand.join(", "),
        carry_inits = carry_inits.join(", "),
        from_inits = from_inits.join(", "),
    )
}

/// Generate a static method binding.
pub(super) fn gen_static_method(
    method: &MethodDef,
    mapper: &NapiMapper,
    typ: &TypeDef,
    binding: (&RustBindingConfig, Option<&super::containers::ContainerContext>),
    opaque_types: &AHashSet<String>,
    prefix: &str,
    (mutex_types, async_held): (&AHashSet<String>, &AHashSet<String>),
) -> String {
    let (cfg, inputs) = binding;
    let fallible_inputs = super::inputs::has_inputs(inputs, &method.params);
    let has_promoted_required = !promoted_required(&method.params).is_empty();
    let params = function_params(&method.params, &|ty| {
        let mapped = boundary_type(mapper, &super::inputs::binding_type(inputs, ty));
        // NAPI hands out a class instance by reference only.
        match ty {
            TypeRef::Named(name) if opaque_types.contains(name.as_str()) => format!("&{mapped}"),
            _ => mapped,
        }
    });
    let return_type = boundary_type(mapper, &method.return_type);
    let async_unit_result = async_unit_returns_result(method.is_async, &return_type, cfg);
    let return_annotation = mapper.wrap_return(
        &return_type,
        method.error_type.is_some() || has_promoted_required || fallible_inputs || async_unit_result,
    );

    let js_name = to_node_name(&method.name);
    let js_name_attr = if js_name != method.name {
        format!("(js_name = \"{}\")", js_name)
    } else {
        String::new()
    };

    let type_name = &typ.name;
    let core_type_path = typ.rust_path.replace('-', "_");
    let call_args = super::inputs::call_args(napi_gen_call_args(&method.params, opaque_types), inputs, &method.params);
    let can_delegate_static = crate::codegen::str_slices::can_delegate_lending(method, opaque_types);

    let async_kw = if method.is_async { "async " } else { "" };
    let mut refuses_arguments = false;

    let body = if !can_delegate_static {
        generators::gen_unimplemented_body(
            &method.return_type,
            &format!("{type_name}::{}", method.name),
            method.error_type.is_some(),
            cfg,
            &method.params,
            opaque_types,
        )
    } else if method.is_async {
        let mut param_bindings = napi_method_param_bindings(&method.params, true);
        let call = format!("{core_type_path}::{}({call_args})", method.name);
        let core_call = crate::backends::napi::gen_bindings::functions::locked_in_future(
            &call,
            &method.params,
            opaque_types,
            mutex_types,
            None,
            &mut param_bindings,
        )
        .unwrap_or(call);
        let result = apply_return_newtype_unwrap("result", &method.return_newtype_wrapper);
        let return_wrap = napi_wrap_return(
            &result,
            &method.return_type,
            type_name,
            opaque_types,
            typ.is_opaque,
            method.returns_ref,
            prefix,
            mutex_types,
        );
        generators::gen_async_body(
            &core_call,
            cfg,
            method.error_type.is_some(),
            &return_wrap,
            false,
            &param_bindings,
            matches!(method.return_type, TypeRef::Unit),
            Some(&return_type),
        )
    } else {
        let core_call = crate::codegen::handle_locks::locked_call_refusing(
            format!("{core_type_path}::{}({call_args})", method.name),
            &method.params,
            mutex_types,
            None,
            Some((crate::codegen::handle_locks::Busy::Node, async_held)),
        );
        refuses_arguments = core_call.contains("alef_lock_each_with");
        if method.error_type.is_some() {
            let err_conv = ".map_err(alef_napi_err)";
            let value = apply_return_newtype_unwrap("val", &method.return_newtype_wrapper);
            let wrapped = napi_wrap_return(
                &value,
                &method.return_type,
                type_name,
                opaque_types,
                typ.is_opaque,
                method.returns_ref,
                prefix,
                mutex_types,
            );
            if wrapped == "val" {
                format!("{core_call}{err_conv}")
            } else {
                format!(
                    "{core_call}.map({}){err_conv}",
                    crate::backends::napi::wide_ints::map_argument(&wrapped)
                )
            }
        } else {
            let result = apply_return_newtype_unwrap(&core_call, &method.return_newtype_wrapper);
            napi_wrap_return(
                &result,
                &method.return_type,
                type_name,
                opaque_types,
                typ.is_opaque,
                method.returns_ref,
                prefix,
                mutex_types,
            )
        }
    };

    // Refusing a busy argument is a `?`, so the method returns a `Result`.
    let (body, return_annotation) = if refuses_arguments && method.error_type.is_none() && !has_promoted_required {
        (
            format!("Ok({{\n    {body}\n    }})"),
            mapper.wrap_return(&return_type, true),
        )
    } else {
        (body, return_annotation)
    };

    let body = if can_delegate_static && !method.is_async {
        format!("{}{body}", napi_method_param_bindings(&method.params, false))
    } else {
        body
    };

    let body = super::inputs::prepare_bindings(body, inputs, &method.params, &method.params, true);
    let body = super::inputs::wrap_body(
        body,
        fallible_inputs,
        method.error_type.is_some() || has_promoted_required || async_unit_result,
    );
    let body = wrap_promoted_required_body(
        body,
        &method.params,
        method.error_type.is_some(),
        method.is_async,
        matches!(method.return_type, TypeRef::Unit),
    );

    let mut attrs = String::new();
    let sanitized_method_doc =
        crate::codegen::doc_emission::sanitize_rust_idioms(&method.doc, crate::codegen::doc_emission::DocTarget::TsDoc);
    crate::codegen::doc_emission::emit_rustdoc(&mut attrs, &sanitized_method_doc, "");
    if method.params.len() > 7 {
        attrs.push_str("#[allow(clippy::too_many_arguments)]\n");
    }
    if method.error_type.is_some() || has_promoted_required {
        attrs.push_str("#[allow(clippy::missing_errors_doc)]\n");
    }
    if generators::is_trait_method_name(&method.name) {
        attrs.push_str("#[allow(clippy::should_implement_trait)]\n");
    }
    // See `gen_opaque_instance_method` for why the gate is re-emitted rather than filtered. ~keep
    attrs.push_str(&method.rust_cfg_attribute());
    format!(
        "{attrs}#[napi{js_name_attr}]\npub {async_kw}fn {}({params}) -> {return_annotation} {{\n    \
         {body}\n}}",
        method.name
    )
}

/// Whether `gen_dto_method_fns` surfaces `method` on `typ` as a standalone `#[napi]` free
/// function: a DTO method returning its own type, i.e. a static constructor or instance wither.
pub(super) fn dto_method_is_free_fn(typ: &TypeDef, method: &MethodDef) -> bool {
    !method.binding_excluded
        && !method.sanitized
        && matches!(&method.return_type, TypeRef::Named(name) if name == &typ.name)
}

/// JS name of the standalone `#[napi]` free function `gen_dto_method_fns` emits for a DTO
/// method. The camelCased method name has its first letter uppercased and is appended to the
/// camelCased type name: `Table::default` becomes `tableDefault`.
pub(super) fn dto_method_js_name(typ: &TypeDef, method: &MethodDef) -> String {
    let mut method_js = to_node_name(&method.name);
    if let Some(first) = method_js.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    format!("{}{method_js}", to_node_name(&typ.name))
}

/// Generate standalone `#[napi]` free functions for DTO (non-opaque) impl methods.
///
/// `#[napi(object)]` structs cannot have `#[napi]` impl blocks — NAPI-RS enforces this.
/// The idiomatic workaround is to surface the methods as module-level free functions
/// whose `js_name` encodes the type name as a namespace prefix. `errors.rs` declares each
/// one as a top-level export in `index.d.ts`; callers group them via a TypeScript
/// value-namespace declaration (`export const ProcessConfig = { all, minimal, default:
/// defaultConfig, … }`).
///
/// Naming convention:
/// - static (no receiver): `{type_name}_{method_name}` → camelCase JS `{typeName}{MethodName}`
/// - instance wither (&self, → Self): `{type_name}_{method_name}` same scheme but receives
///   the instance as an extra first param (JS: `processConfigWithChunking(cfg, n)`)
pub(super) fn gen_dto_method_fns(
    typ: &TypeDef,
    mapper: &NapiMapper,
    cfg: &crate::codegen::generators::RustBindingConfig<'_>,
    opaque_types: &ahash::AHashSet<String>,
    prefix: &str,
    mutex_types: &ahash::AHashSet<String>,
    api: &crate::core::ir::ApiSurface,
) -> String {
    let methods: Vec<&MethodDef> = typ
        .methods
        .iter()
        .filter(|method| dto_method_is_free_fn(typ, method))
        .collect();
    if methods.is_empty() {
        return String::new();
    }

    let core_type_path = typ.rust_path.replace('-', "_");
    let input_context = super::containers::ContainerContext::new(api, cfg.core_import);
    let inputs = Some(&input_context);
    let mut out = String::new();

    for method in methods {
        let is_static = method.receiver.is_none();
        let fallible_inputs = super::inputs::has_inputs(inputs, &method.params);
        let full_js_name = dto_method_js_name(typ, method);
        let full_rust_name = format!("{}_{}", typ.name.to_snake_case(), method.name.to_snake_case());

        let binding_type = format!("{prefix}{}", typ.name);
        let return_annotation = boundary_type(mapper, &method.return_type);
        let has_promoted_required = !promoted_required(&method.params).is_empty();

        let mut param_parts: Vec<String> = vec![];
        if !is_static {
            param_parts.push(format!("cfg: {binding_type}"));
        }
        let method_params = function_params(&method.params, &|ty| {
            boundary_type(mapper, &super::inputs::binding_type(inputs, ty))
        });
        if !method_params.is_empty() {
            param_parts.push(method_params);
        }
        let params_str = param_parts.join(", ");

        let use_let_bindings = generators::has_named_params(&method.params, opaque_types);
        let (call_args_str, mut dto_let_bindings) = if use_let_bindings {
            (
                napi_apply_primitive_casts_to_call_args(
                    &if has_promoted_required {
                        generators::gen_call_args_with_let_bindings_mutex_no_promote(
                            &method.params,
                            opaque_types,
                            mutex_types,
                        )
                    } else {
                        generators::gen_call_args_with_let_bindings_mutex(&method.params, opaque_types, mutex_types)
                    },
                    &method.params,
                ),
                if has_promoted_required {
                    generators::gen_named_let_bindings_no_promote(
                        &method.params,
                        opaque_types,
                        &ahash::AHashSet::new(),
                        cfg.core_import,
                        cfg.type_paths,
                    )
                } else {
                    generators::gen_named_let_bindings_pub_with_paths(
                        &method.params,
                        opaque_types,
                        &ahash::AHashSet::new(),
                        cfg.core_import,
                        cfg.type_paths,
                    )
                },
            )
        } else {
            (napi_gen_call_args(&method.params, opaque_types), String::new())
        };
        let call_args_str = super::inputs::call_args(call_args_str, inputs, &method.params);
        dto_let_bindings.push_str(&napi_method_param_bindings(&method.params, method.is_async));

        let await_kw = if method.is_async { ".await" } else { "" };
        let body = if is_static {
            let core_call = if method.name == "from" && method.params.len() == 1 {
                let param = &method.params[0];
                let param_expr = super::inputs::call_args(
                    napi_gen_call_args(std::slice::from_ref(param), opaque_types),
                    inputs,
                    std::slice::from_ref(param),
                );

                let core_param_type = match &param.ty {
                    crate::core::ir::TypeRef::Named(param_type_name) => api
                        .types
                        .iter()
                        .find(|t| t.name == *param_type_name)
                        .map(|t| t.rust_path.replace('-', "_"))
                        .unwrap_or_else(|| param_type_name.clone()),
                    other_ty => mapper.map_type(other_ty).to_string(),
                };

                format!("let _arg: {core_param_type} = {param_expr};\n    {core_type_path}::from(_arg)",)
            } else {
                format!("{core_type_path}::{}({call_args_str}){await_kw}", method.name)
            };
            if method.error_type.is_some() {
                let err_conv = ".map_err(alef_napi_err)";
                let value = apply_return_newtype_unwrap("val", &method.return_newtype_wrapper);
                let wrapped = napi_wrap_return(
                    &value,
                    &method.return_type,
                    &typ.name,
                    opaque_types,
                    false,
                    method.returns_ref,
                    prefix,
                    mutex_types,
                );
                if wrapped == "val" {
                    format!("{core_call}{err_conv}")
                } else {
                    format!(
                        "{core_call}.map({}){err_conv}",
                        crate::backends::napi::wide_ints::map_argument(&wrapped)
                    )
                }
            } else {
                let result = apply_return_newtype_unwrap(&core_call, &method.return_newtype_wrapper);
                napi_wrap_return(
                    &result,
                    &method.return_type,
                    &typ.name,
                    opaque_types,
                    false,
                    method.returns_ref,
                    prefix,
                    mutex_types,
                )
            }
        } else {
            let err_conv = ".map_err(alef_napi_err)";
            if cfg.has_serde {
                crate::backends::napi::template_env::render(
                    "struct_wither_serde_body.jinja",
                    crate::alef_context! {
                        err_conv => err_conv,
                        core_type_path => core_type_path,
                        method_name => method.name,
                        call_args => call_args_str,
                        await_kw => await_kw,
                    },
                )
            } else {
                format!(
                    "    Err(napi::Error::new(napi::Status::GenericFailure, \
                     \"wither {} requires serde to round-trip through JSON\"))",
                    method.name
                )
            }
        };

        let body = if !dto_let_bindings.is_empty() {
            format!("{dto_let_bindings}{body}")
        } else {
            body
        };
        let body = super::inputs::prepare_bindings(body, inputs, &method.params, &method.params, true);
        let body = super::inputs::wrap_body(
            body,
            fallible_inputs,
            method.error_type.is_some() || !is_static || has_promoted_required,
        );
        let body = wrap_promoted_required_body(
            body,
            &method.params,
            method.error_type.is_some() || !is_static,
            method.is_async,
            matches!(method.return_type, TypeRef::Unit),
        );

        let mut attrs = String::new();
        let sanitized_method_doc = crate::codegen::doc_emission::sanitize_rust_idioms(
            &method.doc,
            crate::codegen::doc_emission::DocTarget::TsDoc,
        );
        crate::codegen::doc_emission::emit_rustdoc(&mut attrs, &sanitized_method_doc, "");
        if method.error_type.is_some() || !is_static || has_promoted_required {
            attrs.push_str("#[allow(clippy::missing_errors_doc)]\n");
        }
        // DTO methods become standalone `#[napi]` free functions, so the gate lands on the same
        // kind of item `support::prepend_cfg` already gates for top-level functions. ~keep
        attrs.push_str(&method.rust_cfg_attribute());
        let returns_result = method.error_type.is_some() || !is_static || has_promoted_required || fallible_inputs;
        let final_return_ann = if returns_result && !return_annotation.starts_with("napi::Result") {
            format!("napi::Result<{return_annotation}>")
        } else {
            return_annotation.clone()
        };

        out.push_str(&crate::backends::napi::template_env::render(
            "struct_static_method_wrapper.jinja",
            crate::alef_context! {
                async_kw => if method.is_async { "async " } else { "" },
                attrs => attrs,
                js_name => full_js_name,
                rust_name => full_rust_name,
                params => params_str,
                return_annotation => final_return_ann,
                body => body,
            },
        ));
    }

    out
}

/// Generate a NAPI enum definition using string_enum with Js prefix.
/// Generate a NAPI enum definition.
/// For simple enums (no variant fields): generates `#[napi(string_enum)]`.
/// For tagged enums with data fields: generates a flattened `#[napi(object)]` struct
/// with a discriminant field and all variant fields as optional.
#[cfg(test)]
mod tests;
