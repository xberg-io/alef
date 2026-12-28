use std::borrow::Cow;

use crate::backends::go::type_map::{go_field_type, go_optional_field_type};
use crate::codegen::c_consumer;
use crate::codegen::naming::{field_uses_base64_wire, go_type_name, to_go_name, wire_field_name, wire_variant_value};
use crate::codegen::shared::binding_fields;
use crate::core::config::{BridgeBinding, TraitBridgeConfig};
use crate::core::ir::{EnumDef, FieldDef, TypeDef, TypeRef};

use super::enums::{GoEnumRepresentation, go_enum_representation};
use super::helpers::{emit_type_doc, is_tuple_field, needs_omitempty_pointer};

pub(in crate::backends::go::gen_bindings) fn gen_opaque_type(typ: &TypeDef, ffi_prefix: &str) -> String {
    let type_snake = crate::backends::go::c_symbols::type_component(&typ.name);
    let go_name = go_type_name(&typ.name);
    let c_type = format!("{}{}", c_consumer::export_type_prefix(ffi_prefix), typ.name);

    crate::backends::go::template_env::render(
        "opaque_type.jinja",
        crate::alef_context! {
            go_name => go_name,
            ffi_prefix => ffi_prefix,
            type_snake => type_snake,
            c_type => c_type,
        },
    )
}

/// Generate only the `Free()` method for an opaque handle type whose struct definition
/// was already emitted by `gen_go_error_types`.
///
/// Error types share their name with their corresponding opaque handle (the C layer allocates
/// a `SampleLlmError*` handle that the Go binding holds as an opaque pointer). However the Go
/// error struct uses `Code`/`Message` string fields rather than a raw `ptr unsafe.Pointer`, so
/// we cannot generate the normal `Free()` using `h.ptr`. Instead we emit an unexported stub
/// that references the C symbols to keep them from being pruned, but does nothing at runtime —
/// Go error values are not heap-allocated C objects from the binding's perspective.
pub(in crate::backends::go::gen_bindings) fn gen_opaque_type_free_only(typ: &TypeDef, _ffi_prefix: &str) -> String {
    let _ = typ;
    String::new()
}

/// Exported Go field names that [`gen_struct_type`] emits for `typ`.
///
/// Go rejects a struct that has both a field and a method named `X`, so the method-wrapper
/// pass consults this set and drops instance methods that would shadow a field. The filtering
/// here must stay in step with the field loop in [`gen_struct_type`]. ~keep
pub(in crate::backends::go::gen_bindings) fn go_struct_field_names(typ: &TypeDef) -> std::collections::HashSet<String> {
    binding_fields(&typ.fields)
        .filter(|field| !is_tuple_field(field))
        .map(|field| to_go_name(&field.name))
        .collect()
}

pub(crate) fn go_struct_field_type(
    typ: &TypeDef,
    field: &FieldDef,
    enum_names: &std::collections::HashSet<&str>,
    passthrough_enum_names: &std::collections::HashSet<&str>,
    data_enum_names: &std::collections::HashSet<&str>,
    struct_names: &std::collections::HashSet<&str>,
) -> Cow<'static, str> {
    let use_default_pointer = !field.optional && needs_omitempty_pointer(typ, field, struct_names);
    let named_type = direct_named_field_type(&field.ty);
    let is_sealed_interface = named_type.is_some_and(|name| data_enum_names.contains(name));
    let is_unresolved_named = named_type.is_some_and(|name| {
        !enum_names.contains(name)
            && !passthrough_enum_names.contains(name)
            && !data_enum_names.contains(name)
            && !struct_names.contains(name)
    });

    if is_unresolved_named {
        Cow::Borrowed("*json.RawMessage")
    } else if let Some(name) = named_type.filter(|_| is_sealed_interface) {
        Cow::Owned(go_type_name(name))
    } else if field.optional || use_default_pointer {
        go_optional_field_type(field)
    } else {
        go_field_type(field)
    }
}

fn direct_named_field_type(field_type: &TypeRef) -> Option<&str> {
    match field_type {
        TypeRef::Named(name) => Some(name),
        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::Named(name) => Some(name),
            _ => None,
        },
        _ => None,
    }
}

/// A `#[serde(flatten)]` field: its members live beside the parent's own keys on the wire,
/// so the parent (un)marshals it separately and the struct tag hides it from encoding/json.
fn is_flattened_field(field: &FieldDef) -> bool {
    field.serde_flatten && !is_tuple_field(field)
}

/// One `#[serde(flatten)]` field. A flattened map collects only the keys no other field owns,
/// so it is decoded last and never overrides a key another field writes.
#[derive(serde::Serialize)]
struct FlattenedGoField {
    go_field: String,
    is_map: bool,
    optional: bool,
    unmarshal_fn: Option<String>,
    wire_names: Vec<String>,
    required_wire_names: Vec<String>,
    external_variant_names: Vec<String>,
}

fn flattened_go_fields(
    typ: &TypeDef,
    sets: &GoStructTypeSets<'_>,
    all_types: &[TypeDef],
    all_enums: &[EnumDef],
) -> Vec<FlattenedGoField> {
    let mut fields = binding_fields(&typ.fields)
        .filter(|field| is_flattened_field(field))
        .map(|field| {
            let named = direct_named_field_type(&field.ty);
            let wire_names = named.map_or_else(Vec::new, |name| {
                flattened_struct_wire_names(name, all_types, &mut std::collections::HashSet::new())
            });
            FlattenedGoField {
                go_field: to_go_name(&field.name),
                is_map: matches!(&field.ty, TypeRef::Map(_, _)),
                optional: field.optional || matches!(&field.ty, TypeRef::Optional(_)),
                unmarshal_fn: named
                    .filter(|name| sets.data_enums.contains(name))
                    .map(|name| format!("Unmarshal{}", go_type_name(name))),
                wire_names: wire_names.iter().map(|name| quoted_wire_name(name)).collect(),
                external_variant_names: external_variant_names(named, all_enums),
                required_wire_names: named.map_or_else(Vec::new, |name| {
                    required_struct_wire_names(name, all_types, &mut std::collections::HashSet::new())
                        .iter()
                        .map(|name| quoted_wire_name(name))
                        .collect()
                }),
            }
        })
        .collect::<Vec<_>>();
    fields.sort_by_key(|field| field.is_map);
    fields
}

fn external_variant_names(name: Option<&str>, all_enums: &[EnumDef]) -> Vec<String> {
    let Some(enumeration) = all_enums
        .iter()
        .find(|enumeration| Some(enumeration.name.as_str()) == name)
    else {
        return Vec::new();
    };
    if enumeration.serde_tag.is_some()
        || enumeration.serde_content.is_some()
        || enumeration.serde_untagged
        || go_enum_representation(enumeration) != GoEnumRepresentation::DataInterface
    {
        return Vec::new();
    }
    enumeration
        .variants
        .iter()
        .map(|variant| {
            quoted_wire_name(&wire_variant_value(
                &variant.name,
                variant.serde_rename.as_deref(),
                enumeration.serde_rename_all.as_deref(),
            ))
        })
        .collect()
}

fn flattened_struct_wire_names(
    name: &str,
    all_types: &[TypeDef],
    visited: &mut std::collections::HashSet<String>,
) -> Vec<String> {
    if !visited.insert(name.to_string()) {
        return Vec::new();
    }
    let Some(typ) = all_types.iter().find(|typ| typ.name == name) else {
        return Vec::new();
    };
    let mut names = owned_wire_names(typ);
    for field in binding_fields(&typ.fields).filter(|field| is_flattened_field(field)) {
        if let Some(child) = direct_named_field_type(&field.ty) {
            names.extend(flattened_struct_wire_names(child, all_types, visited));
        }
    }
    names.sort();
    names.dedup();
    names
}

fn required_struct_wire_names(
    name: &str,
    all_types: &[TypeDef],
    visited: &mut std::collections::HashSet<String>,
) -> Vec<String> {
    if !visited.insert(name.to_string()) {
        return Vec::new();
    }
    let Some(typ) = all_types.iter().find(|typ| typ.name == name) else {
        return Vec::new();
    };
    if typ.serde_container_default {
        return Vec::new();
    }
    let mut names = Vec::new();
    for field in binding_fields(&typ.fields)
        .filter(|field| !field.optional && !matches!(&field.ty, TypeRef::Optional(_)) && field.default.is_none())
    {
        if is_flattened_field(field) {
            if let Some(child) = direct_named_field_type(&field.ty) {
                names.extend(required_struct_wire_names(child, all_types, visited));
            }
        } else if !is_tuple_field(field) {
            names.push(wire_field_name(
                &field.name,
                field.serde_rename.as_deref(),
                typ.serde_rename_all.as_deref(),
            ));
        }
    }
    names.sort();
    names.dedup();
    names
}

fn quoted_wire_name(name: &str) -> String {
    serde_json::to_string(name).expect("a wire name must serialize as a string literal")
}

/// Wire names of the fields the parent object owns directly (not flattened).
fn owned_wire_names(typ: &TypeDef) -> Vec<String> {
    binding_fields(&typ.fields)
        .filter(|field| !is_tuple_field(field) && !field.serde_flatten)
        .map(|field| {
            wire_field_name(
                &field.name,
                field.serde_rename.as_deref(),
                typ.serde_rename_all.as_deref(),
            )
        })
        .collect()
}

/// A collection whose empty value must be serialized, without an explicit Serde omission rule.
fn is_required_collection(typ: &TypeDef, field: &FieldDef) -> bool {
    matches!(&field.ty, TypeRef::Vec(_) | TypeRef::Map(_, _))
        && !field.optional
        && !field.serde_skip_serializing_if
        && field.default.is_none()
        && !typ.serde_container_default
}

fn go_struct_field_json_tag(
    typ: &TypeDef,
    field: &FieldDef,
    sets: &GoStructTypeSets<'_>,
    bytes_shadow: bool,
) -> String {
    if is_flattened_field(field) {
        return "json:\"-\"".to_string();
    }
    let use_default_pointer = !field.optional && needs_omitempty_pointer(typ, field, sets.structs);
    let named_enum_default = !field.optional
        && !use_default_pointer
        && (field.default.is_some() || typ.serde_container_default)
        && matches!(&field.ty, TypeRef::Named(name) if sets.enums.contains(name.as_str()));
    let unresolved_named = direct_named_field_type(&field.ty).is_some_and(|name| {
        !sets.enums.contains(name)
            && !sets.passthrough_enums.contains(name)
            && !sets.data_enums.contains(name)
            && !sets.structs.contains(name)
    });
    // A required collection (non-optional, no serde default) must reach the wire as `[]`/`{}`
    // even when empty, unless Serde explicitly skips it. Defaulted collections may also be omitted.
    let collection = matches!(&field.ty, TypeRef::Vec(_) | TypeRef::Map(_, _)) && !is_required_collection(typ, field);
    let omit = !(bytes_shadow && matches!(&field.ty, TypeRef::Bytes))
        && (field.optional || collection || use_default_pointer || named_enum_default || unresolved_named);
    let json_name = wire_field_name(
        &field.name,
        field.serde_rename.as_deref(),
        typ.serde_rename_all.as_deref(),
    );
    // Optional slices/maps and defaulted collections with a non-empty serde default use
    // `omitzero`: nil omits the key so the Rust default applies, while an explicit non-nil
    // empty slice serializes as `[]`/`{}`. Function-call defaults may be non-empty at runtime.
    // A bare `#[serde(default)]`/`Default::default()`
    // collection keeps `omitempty`, matching serde's skip of the empty value.
    use crate::core::ir::DefaultValue;
    let non_empty_default = match &field.typed_default {
        Some(DefaultValue::ListLiteral(items)) => !items.is_empty(),
        Some(DefaultValue::FunctionCall(_) | DefaultValue::PublicFunctionCall(_)) => true,
        _ => false,
    };
    let mut collection_ty = &field.ty;
    while let TypeRef::Optional(inner) = collection_ty {
        collection_ty = inner;
    }
    let is_collection = matches!(collection_ty, TypeRef::Vec(_) | TypeRef::Map(_, _));
    let omit_option = if is_collection && (field.optional || non_empty_default) {
        ",omitzero"
    } else {
        ",omitempty"
    };
    format!("json:\"{json_name}{}\"", if omit { omit_option } else { "" })
}

struct GoStructTypeSets<'a> {
    enums: &'a std::collections::HashSet<&'a str>,
    passthrough_enums: &'a std::collections::HashSet<&'a str>,
    data_enums: &'a std::collections::HashSet<&'a str>,
    structs: &'a std::collections::HashSet<&'a str>,
}

fn render_struct_field(typ: &TypeDef, field: &FieldDef, sets: &GoStructTypeSets<'_>) -> String {
    let field_type = go_struct_field_type(
        typ,
        field,
        sets.enums,
        sets.passthrough_enums,
        sets.data_enums,
        sets.structs,
    );
    let json_tag = go_struct_field_json_tag(typ, field, sets, false);
    let doc_lines: Vec<&str> = field.doc.lines().map(str::trim).collect();
    crate::backends::go::template_env::render(
        "struct_field.jinja",
        crate::alef_context! {
            doc_lines => doc_lines,
            field_name => to_go_name(&field.name),
            field_type => &field_type,
            json_tag => &json_tag,
        },
    )
}

fn render_struct_fields(typ: &TypeDef, sets: &GoStructTypeSets<'_>, trait_bridges: &[TraitBridgeConfig]) -> String {
    let mut out = String::new();
    for field in binding_fields(&typ.fields).filter(|field| !is_tuple_field(field)) {
        if is_options_field_bridge_field(typ, field, trait_bridges) {
            let doc_lines: Vec<&str> = field.doc.lines().map(str::trim).collect();
            if !doc_lines.is_empty() {
                out.push_str(&crate::backends::go::template_env::render(
                    "visitor_field_doc.jinja",
                    crate::alef_context! { doc_lines => &doc_lines },
                ));
            }
            out.push_str(&crate::backends::go::template_env::render(
                "visitor_field.jinja",
                crate::alef_context! { field_name => to_go_name(&field.name) },
            ));
            out.push('\n');
        } else {
            out.push_str(&render_struct_field(typ, field, sets));
        }
    }
    out
}

fn render_marshal_aux_fields(
    typ: &TypeDef,
    sets: &GoStructTypeSets<'_>,
    trait_bridges: &[TraitBridgeConfig],
) -> String {
    let mut out = String::new();
    for field in binding_fields(&typ.fields).filter(|field| !is_tuple_field(field)) {
        if is_options_field_bridge_field(typ, field, trait_bridges) {
            continue;
        }
        let field_type = if matches!(&field.ty, TypeRef::Bytes) && !field_uses_base64_wire(field) {
            Cow::Borrowed("[]int")
        } else {
            go_struct_field_type(
                typ,
                field,
                sets.enums,
                sets.passthrough_enums,
                sets.data_enums,
                sets.structs,
            )
        };
        let json_tag = go_struct_field_json_tag(typ, field, sets, true);
        out.push_str(&crate::backends::go::template_env::render(
            "struct_marshal_aux_field.jinja",
            crate::alef_context! { field_name => to_go_name(&field.name), field_type => &field_type, json_tag => &json_tag },
        ));
    }
    out
}

fn render_marshal_aux_assignments(
    typ: &TypeDef,
    sets: &GoStructTypeSets<'_>,
    trait_bridges: &[TraitBridgeConfig],
) -> String {
    let mut out = String::new();
    for field in binding_fields(&typ.fields).filter(|field| !is_tuple_field(field)) {
        if is_options_field_bridge_field(typ, field, trait_bridges) {
            continue;
        }
        let go_field = to_go_name(&field.name);
        if !matches!(&field.ty, TypeRef::Bytes) && is_required_collection(typ, field) {
            let go_type = go_struct_field_type(
                typ,
                field,
                sets.enums,
                sets.passthrough_enums,
                sets.data_enums,
                sets.structs,
            );
            out.push_str(&crate::backends::go::template_env::render(
                "struct_marshal_required_collection.jinja",
                crate::alef_context! { go_field => &go_field, go_type => &go_type },
            ));
            continue;
        }
        // A Base64 field stays `[]byte`, which `encoding/json` writes as Base64. A required one must
        // not reach Rust as `null`. ~keep
        let base64 = field_uses_base64_wire(field);
        if base64 && matches!(&field.ty, TypeRef::Bytes) && !field.optional {
            out.push_str(&crate::backends::go::template_env::render(
                "struct_marshal_required_collection.jinja",
                crate::alef_context! { go_field => &go_field, go_type => "[]byte" },
            ));
            continue;
        }
        let template = if matches!(&field.ty, TypeRef::Bytes) && !base64 {
            let use_default_pointer = !field.optional && needs_omitempty_pointer(typ, field, sets.structs);
            if field.optional || use_default_pointer {
                "struct_marshal_bytes_field_pointer.jinja"
            } else {
                "struct_marshal_bytes_field_nonpointer.jinja"
            }
        } else {
            "struct_marshal_regular_field.jinja"
        };
        out.push_str(&crate::backends::go::template_env::render(
            template,
            crate::alef_context! { go_field => &go_field },
        ));
    }
    out
}

fn render_struct_marshal_json(
    typ: &TypeDef,
    go_name: &str,
    sets: &GoStructTypeSets<'_>,
    trait_bridges: &[TraitBridgeConfig],
    flattened: &[FlattenedGoField],
) -> String {
    if !binding_fields(&typ.fields).any(|field| {
        !is_tuple_field(field)
            && (matches!(&field.ty, TypeRef::Bytes) || is_required_collection(typ, field) || field.serde_flatten)
    }) {
        return String::new();
    }
    let mut out = String::new();
    out.push('\n');
    out.push_str(&crate::backends::go::template_env::render(
        "struct_marshal_json_header.jinja",
        crate::alef_context! {
            go_name => go_name,
            keeps_base64 => binding_fields(&typ.fields).any(field_uses_base64_wire),
            uses_wire_value => flattened.is_empty(),
        },
    ));
    out.push_str(&render_marshal_aux_fields(typ, sets, trait_bridges));
    out.push_str(&crate::backends::go::template_env::render(
        "struct_marshal_aux_init.jinja",
        minijinja::Value::default(),
    ));
    out.push_str(&render_marshal_aux_assignments(typ, sets, trait_bridges));
    if flattened.is_empty() {
        out.push_str(&crate::backends::go::template_env::render(
            "struct_marshal_json_footer.jinja",
            crate::alef_context! { go_name => go_name },
        ));
    } else {
        out.push_str(&crate::backends::go::template_env::render(
            "struct_marshal_json_flatten_footer.jinja",
            crate::alef_context! { flattened => &flattened },
        ));
    }
    out
}

struct DataEnumField {
    go_name: String,
    enum_go_name: String,
    is_slice: bool,
}

fn data_enum_fields(
    typ: &TypeDef,
    data_enum_names: &std::collections::HashSet<&str>,
    trait_bridges: &[TraitBridgeConfig],
) -> Vec<DataEnumField> {
    binding_fields(&typ.fields)
        .filter(|field| !is_tuple_field(field) && !field.serde_flatten)
        .filter(|field| !is_options_field_bridge_field(typ, field, trait_bridges))
        .filter_map(|field| {
            let (name, is_slice) = match &field.ty {
                TypeRef::Named(name) if data_enum_names.contains(name.as_str()) => (name, false),
                TypeRef::Optional(inner) => match inner.as_ref() {
                    TypeRef::Named(name) if data_enum_names.contains(name.as_str()) => (name, false),
                    _ => return None,
                },
                TypeRef::Vec(inner) => match inner.as_ref() {
                    TypeRef::Named(name) if data_enum_names.contains(name.as_str()) => (name, true),
                    _ => return None,
                },
                _ => return None,
            };
            Some(DataEnumField {
                go_name: to_go_name(&field.name),
                enum_go_name: go_type_name(name),
                is_slice,
            })
        })
        .collect()
}

fn render_unmarshal_raw_fields(
    typ: &TypeDef,
    fields: &[DataEnumField],
    sets: &GoStructTypeSets<'_>,
    trait_bridges: &[TraitBridgeConfig],
) -> String {
    let mut out = String::new();
    for field in binding_fields(&typ.fields).filter(|field| !is_tuple_field(field)) {
        if is_options_field_bridge_field(typ, field, trait_bridges) {
            continue;
        }
        out.push_str(&render_unmarshal_raw_field(typ, field, fields, sets));
    }
    out
}

fn render_unmarshal_raw_field(
    typ: &TypeDef,
    field: &FieldDef,
    fields: &[DataEnumField],
    sets: &GoStructTypeSets<'_>,
) -> String {
    let go_name = to_go_name(&field.name);
    let data_enum = fields.iter().find(|definition| definition.go_name == go_name);
    let field_type = data_enum.map_or_else(
        || {
            go_struct_field_type(
                typ,
                field,
                sets.enums,
                sets.passthrough_enums,
                sets.data_enums,
                sets.structs,
            )
        },
        |definition| {
            Cow::Borrowed(if definition.is_slice {
                "[]json.RawMessage"
            } else {
                "json.RawMessage"
            })
        },
    );
    let json_tag = data_enum.map_or_else(
        || go_struct_field_json_tag(typ, field, sets, false),
        |_| {
            let json_name = wire_field_name(
                &field.name,
                field.serde_rename.as_deref(),
                typ.serde_rename_all.as_deref(),
            );
            format!("json:\"{json_name},omitempty\"")
        },
    );
    crate::backends::go::template_env::render(
        "struct_unmarshal_raw_field.jinja",
        crate::alef_context! { go_field_name => &go_name, field_type => &field_type, json_tag => &json_tag },
    )
}

fn render_unmarshal_assignments(
    typ: &TypeDef,
    fields: &[DataEnumField],
    trait_bridges: &[TraitBridgeConfig],
) -> String {
    let mut out = String::new();
    for field in binding_fields(&typ.fields).filter(|field| !is_tuple_field(field)) {
        if is_options_field_bridge_field(typ, field, trait_bridges) {
            continue;
        }
        let go_name = to_go_name(&field.name);
        if fields.iter().all(|definition| definition.go_name != go_name) {
            out.push_str(&crate::backends::go::template_env::render(
                "struct_unmarshal_copy_field.jinja",
                crate::alef_context! { go_field_name => &go_name },
            ));
        }
    }
    for field in fields {
        let template = if field.is_slice {
            "struct_unmarshal_data_enum_slice.jinja"
        } else {
            "struct_unmarshal_data_enum_value.jinja"
        };
        out.push_str(&crate::backends::go::template_env::render(
            template,
            crate::alef_context! {
                go_name => &field.go_name,
                enum_go_name => &field.enum_go_name,
                unmarshal_fn => format!("Unmarshal{}", field.enum_go_name),
            },
        ));
    }
    out
}

fn render_struct_unmarshal_json(
    typ: &TypeDef,
    go_name: &str,
    sets: &GoStructTypeSets<'_>,
    trait_bridges: &[TraitBridgeConfig],
    flattened: &[FlattenedGoField],
) -> String {
    let fields = data_enum_fields(typ, sets.data_enums, trait_bridges);
    let owned_names: Vec<String> = owned_wire_names(typ)
        .iter()
        .map(|name| quoted_wire_name(name))
        .collect();
    if fields.is_empty() {
        if flattened.is_empty() {
            return String::new();
        }
        return format!(
            "\n{}",
            crate::backends::go::template_env::render(
                "struct_unmarshal_flatten_only.jinja",
                crate::alef_context! {
                    go_name => go_name,
                    flattened => &flattened,
                    owned_names => &owned_names,
                },
            )
        );
    }
    let mut out = String::new();
    out.push('\n');
    out.push_str(&crate::backends::go::template_env::render(
        "struct_unmarshal_json_header.jinja",
        crate::alef_context! { go_name => go_name },
    ));
    out.push_str(&render_unmarshal_raw_fields(typ, &fields, sets, trait_bridges));
    out.push_str(&crate::backends::go::template_env::render(
        "struct_unmarshal_after_raw.jinja",
        minijinja::Value::default(),
    ));
    out.push_str(&render_unmarshal_assignments(typ, &fields, trait_bridges));
    if !flattened.is_empty() {
        out.push_str(&crate::backends::go::template_env::render(
            "struct_unmarshal_flatten_fields.jinja",
            crate::alef_context! { flattened => &flattened, owned_names => &owned_names },
        ));
    }
    out.push_str(&crate::backends::go::template_env::render(
        "struct_unmarshal_json_footer.jinja",
        minijinja::Value::default(),
    ));
    out
}

/// Generate a Go struct type definition with json tags for marshaling.
/// Accepts enum_names (unit enums), passthrough_enum_names (untagged enums emitted
/// as `json.RawMessage`-backed named types) and data_enum_names (sealed-interface enums).
/// Struct schemas retain consumed wire keys even when their serialized values are omitted.
/// If any field has a data_enum type, emits custom UnmarshalJSON to dispatch to UnmarshalX().
pub(in crate::backends::go::gen_bindings) fn gen_struct_type(
    typ: &TypeDef,
    enum_names: &std::collections::HashSet<&str>,
    passthrough_enum_names: &std::collections::HashSet<&str>,
    data_enum_names: &std::collections::HashSet<&str>,
    struct_definitions: (&std::collections::HashSet<&str>, &[TypeDef], &[EnumDef]),
    trait_bridges: &[TraitBridgeConfig],
) -> String {
    let (struct_names, all_types, all_enums) = struct_definitions;
    let mut out = String::with_capacity(1024);

    let go_name = go_type_name(&typ.name);
    emit_type_doc(&mut out, &go_name, &typ.doc, "is a type.");
    out.push_str(&crate::backends::go::template_env::render(
        "struct_type_decl.jinja",
        crate::alef_context! {
            name => &go_name,
        },
    ));

    let sets = GoStructTypeSets {
        enums: enum_names,
        passthrough_enums: passthrough_enum_names,
        data_enums: data_enum_names,
        structs: struct_names,
    };
    out.push_str(&render_struct_fields(typ, &sets, trait_bridges));

    out.push_str(&crate::backends::go::template_env::render(
        "struct_type_end.jinja",
        minijinja::Value::default(),
    ));

    let flattened = flattened_go_fields(typ, &sets, all_types, all_enums);
    out.push_str(&render_struct_marshal_json(
        typ,
        &go_name,
        &sets,
        trait_bridges,
        &flattened,
    ));
    out.push_str(&render_struct_unmarshal_json(
        typ,
        &go_name,
        &sets,
        trait_bridges,
        &flattened,
    ));

    out
}

pub(super) fn is_options_field_bridge_field(
    typ: &TypeDef,
    field: &FieldDef,
    trait_bridges: &[TraitBridgeConfig],
) -> bool {
    let Some(field_type) = named_type_ref(&field.ty) else {
        return false;
    };
    trait_bridges.iter().any(|bridge| {
        bridge.bind_via == BridgeBinding::OptionsField
            && bridge.options_type.as_deref() == Some(typ.name.as_str())
            && bridge.resolved_options_field() == Some(field.name.as_str())
            && bridge.type_alias.as_deref() == Some(field_type)
    })
}

fn named_type_ref(ty: &TypeRef) -> Option<&str> {
    match ty {
        TypeRef::Named(name) => Some(name),
        TypeRef::Optional(inner) => named_type_ref(inner),
        _ => None,
    }
}
