use std::collections::HashSet;

use crate::core::ir::{DefaultValue, FieldDef, TypeDef, TypeRef};

use super::shared::{constructor_fields, default_value_for_field_in_type, use_unwrap_or_default};

/// Whether this field's default must be left to `Default::default()` instead of being spelled
/// as a literal in the generated `new(opts)` constructor.
///
/// Two shapes cannot be spelled here. A `Named` field's binding-side type is a generated wrapper,
/// so the core-crate path the renderer produces would not typecheck. And an `EnumVariant` default
/// on a `String`-typed field renders as the variant's *wire* string, which the binding struct's
/// field cannot be initialised from without knowing the enum — the shared renderer snake-cases it
/// for a reason that only holds on the far side of serde.
///
/// This used to be decided by sniffing the rendered Rust source for `::` or a leading quote.
/// `StringLiteral("hello")` renders as `"hello".to_string()`, which starts with a quote, so an
/// ordinary `String` field with a real default was misread as an enum variant and collapsed to
/// `.unwrap_or_default()` — `""` where the source crate says `"hello"`. Asking `typed_default`
/// what the value *is*, rather than asking the rendered text what it looks like, cannot make that
/// mistake. ~keep
fn defers_to_field_type_default(field: &FieldDef) -> bool {
    if matches!(&field.ty, TypeRef::Named(_)) {
        return true;
    }
    matches!(&field.typed_default, Some(DefaultValue::EnumVariant(_)))
        && matches!(&field.ty, TypeRef::String | TypeRef::Char)
}

/// One field's constructor expression: a present term must decode into the field's type, while an
/// absent key falls back to the field default.
///
/// ~keep `opts.get(..).and_then(|t| t.decode().ok())` turned a present-but-wrong term (a string
/// where an integer belongs, a float, an out-of-range number) into the default, so a resource
/// limit silently widened instead of failing. Only an absent key may fall back; a present term
/// that does not decode is an error naming the field and the expected type (alef #1030).
fn field_assignment(field: &FieldDef, typ: &TypeDef, type_mapper: &dyn Fn(&TypeRef) -> String) -> String {
    let name = &field.name;
    let expected = type_mapper(&field.ty);
    let decode = format!(
        "t.decode().map_err(|_| rustler::Error::Term(Box::new(format!(\"{}: expected {{}}\", stringify!({expected})))))?",
        name.replace('"', "\\\"")
    );
    let fallback = if field.optional {
        "None".to_string()
    } else if use_unwrap_or_default(field) || defers_to_field_type_default(field) {
        "Default::default()".to_string()
    } else {
        default_value_for_field_in_type(field, "rust", typ)
    };
    format!("match opts.get(\"{name}\") {{ None => {fallback}, Some(t) => {decode} }}")
}

pub fn gen_rustler_kwargs_constructor_with_exclude(
    typ: &TypeDef,
    type_mapper: &dyn Fn(&TypeRef) -> String,
    exclude_fields: &HashSet<String>,
) -> String {
    let fields: Vec<_> = constructor_fields(typ)
        .filter(|f| !exclude_fields.contains(&f.name))
        .map(|field| {
            crate::alef_context! {
                name => crate::codegen::naming::internal_rust_identifier(&field.name),
                assignment => field_assignment(field, typ, type_mapper),
            }
        })
        .collect();

    crate::codegen::template_env::render(
        "config_gen/rustler_kwargs_constructor.jinja",
        crate::alef_context! {
            fields => fields,
        },
    )
}

/// Generate a Rustler (Elixir) kwargs constructor for a type with `has_default`.
/// Accepts keyword list or map, applies defaults for missing fields.
pub fn gen_rustler_kwargs_constructor(typ: &TypeDef, type_mapper: &dyn Fn(&TypeRef) -> String) -> String {
    let fields: Vec<_> = constructor_fields(typ)
        .map(|field| {
            crate::alef_context! {
                name => crate::codegen::naming::internal_rust_identifier(&field.name),
                assignment => field_assignment(field, typ, type_mapper),
            }
        })
        .collect();

    crate::codegen::template_env::render(
        "config_gen/rustler_kwargs_constructor.jinja",
        crate::alef_context! {
            fields => fields,
        },
    )
}
