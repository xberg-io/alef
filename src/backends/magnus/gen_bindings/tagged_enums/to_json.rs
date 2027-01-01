//! `to_json` for a tagged enum's `Data` variant classes. The native `TryConvert` reads any object
//! that is not a `String` through `to_json`, and `Data` has none of its own.

use crate::backends::magnus::gen_bindings::classes::{is_write_only_variant_field, variant_field_wire_name};
use crate::codegen::conversions::helpers::variant_emits_tuple_form;
use crate::codegen::serde_enum_repr::{serde_enum_repr, serde_flattens_newtype_payload};
use crate::core::ir::{EnumDef, EnumVariant, FieldDef, TypeDef, TypeRef};

/// Render the variant's `to_json`: its serde tag and wire field names around its values.
pub(super) fn variant_to_json_method(
    enum_def: &EnumDef,
    variant: &EnumVariant,
    tag_field: &str,
    types: &[TypeDef],
) -> String {
    let wire_tag = crate::codegen::naming::wire_variant_value(
        &variant.name,
        variant.serde_rename.as_deref(),
        enum_def.serde_rename_all.as_deref(),
    );
    let tag = format!("{} => {}", ruby_string(tag_field), ruby_string(&wire_tag));
    crate::backends::magnus::template_env::render(
        "tagged_enum_to_json.rb.jinja",
        crate::alef_context! {
            has_fields => !variant.fields.is_empty(),
            wire_value => wire_value(enum_def, variant, &tag, types, |field| {
                !field.serde_skip && !is_write_only_variant_field(enum_def, variant, field)
            }),
            input_value => variant
                .fields
                .iter()
                .any(|field| is_write_only_variant_field(enum_def, variant, field))
                .then(|| wire_value(enum_def, variant, &tag, types, |field| !field.serde_skip)),
        },
    )
}

/// The Ruby hash of `variant`'s wire form, holding the fields `written` accepts.
fn wire_value(
    enum_def: &EnumDef,
    variant: &EnumVariant,
    tag: &str,
    types: &[TypeDef],
    written: impl Fn(&FieldDef) -> bool,
) -> String {
    if variant.fields.is_empty() {
        return format!("{{ {tag} }}");
    }
    if serde_flattens_newtype_payload(enum_def, variant, types) {
        // A DTO payload has no `to_h`, so its keys are read back from its own `to_json`. ~keep
        return format!("::JSON.parse(::JSON.generate(fields.fetch(:value))).merge({tag})");
    }
    let content = serde_enum_repr(enum_def).content().map(ruby_string);
    if let Some(content) = &content
        && variant_emits_tuple_form(enum_def, variant)
    {
        let values: Vec<String> = variant.fields.iter().filter(|f| written(f)).map(field_value).collect();
        let payload = match values.as_slice() {
            [] if variant.fields.len() == 1 => return format!("{{ {tag} }}"),
            [single] if variant.fields.len() == 1 => single.clone(),
            _ => format!("[{}]", values.join(", ")),
        };
        return format!("{{ {tag}, {content} => {payload} }}");
    }
    let entries: Vec<String> = variant
        .fields
        .iter()
        .enumerate()
        .filter(|(_, field)| written(field))
        .map(|(index, field)| {
            let wire = variant_field_wire_name(field, index, variant, enum_def);
            format!("{} => {}", ruby_string(&wire), field_value(field))
        })
        .collect();
    let entries = entries.join(", ");
    match content {
        Some(content) => format!("{{ {tag}, {content} => {{ {entries} }} }}"),
        None => format!("{{ {tag}, {entries} }}"),
    }
}

/// The Ruby expression giving `field` the JSON shape of the type the native enum declares for it.
fn field_value(field: &FieldDef) -> String {
    let name = if field.name == "_0" { "value" } else { &field.name };
    let access = format!("fields.fetch(:{name})");
    converted(&field.ty, &access, field.optional).unwrap_or(access)
}

/// `None` when `value` already serializes as its type. Maps and JSON values are declared as JSON
/// text in the native enum, and byte fields as an integer array.
fn converted(ty: &TypeRef, value: &str, optional: bool) -> Option<String> {
    let expression = match ty {
        TypeRef::Optional(inner) => return converted(inner, value, true),
        TypeRef::Map(_, _) | TypeRef::Json => {
            format!("({value}.is_a?(::String) ? {value} : ::JSON.generate({value}))")
        }
        TypeRef::Bytes => format!("({value}.is_a?(::String) ? {value}.bytes : {value})"),
        TypeRef::Vec(inner) => format!("{value}.map {{ |item| {} }}", converted(inner, "item", false)?),
        _ => return None,
    };
    Some(if optional {
        format!("({value}.nil? ? nil : {expression})")
    } else {
        expression
    })
}

fn ruby_string(value: &str) -> String {
    format!("'{}'", value.replace('\\', "\\\\").replace('\'', "\\'"))
}
