use std::collections::HashSet;

use ahash::AHashSet;
use heck::ToSnakeCase;

use crate::core::ir::{DefaultValue, FieldDef, TypeDef, TypeRef};

use super::shared::{carried_field_inits, constructor_fields, default_value_for_field_in_type, use_unwrap_or_default};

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

/// Local binding holding the core type's `Default` converted into the binding struct. An absent key
/// takes its field from here, so the binding never substitutes its own `#[derive(Default)]` value
/// (`false`, `0`, `""`) for a core default that differs (a config whose core `Default` sets
/// `allow_local_file_inputs` to `true` would otherwise be built with `false`).
const CORE_DEFAULT_BINDING: &str = "alef_core_defaults";

fn core_default_prelude(core_default: Option<&str>) -> String {
    core_default
        .map(|core_path| format!("let {CORE_DEFAULT_BINDING} = Self::from({core_path}::default());"))
        .unwrap_or_default()
}

/// One field's constructor expression: a present term must decode into the field's type, while an
/// absent key falls back to the field default.
///
/// ~keep `opts.get(..).and_then(|t| t.decode().ok())` turned a present-but-wrong term (a string
/// where an integer belongs, a float, an out-of-range number) into the default, so a resource
/// limit silently widened instead of failing. Only an absent key may fall back; a present term
/// that does not decode is an error naming the field and the expected type (alef #1030).
fn field_fallback(field: &FieldDef, typ: &TypeDef, core_default: Option<&str>) -> String {
    if core_default.is_some() {
        return format!(
            "{CORE_DEFAULT_BINDING}.{}",
            crate::codegen::naming::internal_rust_identifier(&field.name)
        );
    }
    if field.optional {
        "None".to_string()
    } else if use_unwrap_or_default(field) || defers_to_field_type_default(field) {
        "Default::default()".to_string()
    } else {
        default_value_for_field_in_type(field, "rust", typ)
    }
}

fn field_assignment(
    field: &FieldDef,
    typ: &TypeDef,
    type_mapper: &dyn Fn(&TypeRef) -> String,
    core_default: Option<&str>,
) -> String {
    let name = &field.name;
    let expected = type_mapper(&field.ty);
    let decode = format!(
        "t.decode().map_err(|_| rustler::Error::Term(Box::new(format!(\"{}: expected {{}}\", stringify!({expected})))))?",
        name.replace('"', "\\\"")
    );
    let fallback = field_fallback(field, typ, core_default);
    format!("match opts.get(\"{name}\") {{ None => {fallback}, Some(t) => {decode} }}")
}

pub fn gen_rustler_kwargs_constructor_with_exclude(
    typ: &TypeDef,
    type_mapper: &dyn Fn(&TypeRef) -> String,
    exclude_fields: &HashSet<String>,
    core_default: Option<&str>,
) -> String {
    let fields: Vec<_> = constructor_fields(typ)
        .filter(|f| !exclude_fields.contains(&f.name))
        .map(|field| {
            crate::alef_context! {
                name => crate::codegen::naming::internal_rust_identifier(&field.name),
                assignment => field_assignment(field, typ, type_mapper, core_default),
            }
        })
        .collect();

    crate::codegen::template_env::render(
        "config_gen/rustler_kwargs_constructor.jinja",
        crate::alef_context! {
            prelude => core_default_prelude(core_default),
            fields => fields,
            extra_inits => carried_field_inits(typ),
        },
    )
}

/// Generate the `from_term` decoder used by a `has_default` DTO NIF parameter.
///
/// The parameter used to arrive as a JSON string and be decoded with `serde_json::from_str`, which
/// turned every `bytes` field into a JSON array of decimal numbers before the NIF ever saw it.
/// A native term keeps a byte payload an Erlang binary and decodes through the mirror struct's
/// `AlefBytes` field type instead. Three shapes must match the previous serde behaviour:
///
/// - An absent key and the struct's private default marker mean "not supplied": the field
///   default applies. Only fields whose Elixir `defstruct` emitted that marker accept it; a
///   present `nil` is a value: an option field decodes it to `None`, while a required field
///   rejects it instead of silently taking the default.
/// - A present value that does not decode is an error naming the field, never a silent default.
/// - A nested `has_default` mirror struct is decoded through its own `from_term`, so a partial
///   `%Config{}` keeps working at any depth.
///
/// `term_decoded_types` is the set of mirror types that have a `from_term`; only those recurse.
/// `core_default` is the core type's path when the binding can convert it: every absent field then
/// takes the core `Default` value instead of the binding struct's derived default.
pub fn gen_rustler_term_decoder(
    typ: &TypeDef,
    type_mapper: &dyn Fn(&TypeRef) -> String,
    exclude_fields: &HashSet<String>,
    term_decoded_types: &AHashSet<String>,
    core_default: Option<&str>,
) -> String {
    gen_rustler_term_decoder_with_markers(
        typ,
        type_mapper,
        exclude_fields,
        term_decoded_types,
        core_default,
        &AHashSet::new(),
        &AHashSet::new(),
    )
}

/// Generate the term decoder with the field names whose Elixir `defstruct` emitted the default
/// marker. Only those fields treat the marker as "not supplied"; every other present atom decodes
/// as a real value, so a legitimate `:default` enum variant is never swallowed. ~keep
pub fn gen_rustler_term_decoder_with_markers(
    typ: &TypeDef,
    type_mapper: &dyn Fn(&TypeRef) -> String,
    exclude_fields: &HashSet<String>,
    term_decoded_types: &AHashSet<String>,
    core_default: Option<&str>,
    default_marker_fields: &AHashSet<String>,
    from_term_enums: &AHashSet<String>,
) -> String {
    let has_marker_field = constructor_fields(typ)
        .filter(|f| !exclude_fields.contains(&f.name))
        .any(|f| default_marker_fields.contains(&f.name));
    let fields: Vec<_> = constructor_fields(typ)
        .filter(|f| !exclude_fields.contains(&f.name))
        .map(|field| {
            let expected = field_type_for_term(field, type_mapper);
            crate::alef_context! {
                name => crate::codegen::naming::internal_rust_identifier(&field.name),
                key => field.name.to_snake_case(),
                optional => field_is_optional(field),
                uses_default_marker => default_marker_fields.contains(&field.name),
                decode => term_field_decode(field, &expected, term_decoded_types, from_term_enums),
                fallback => field_fallback(field, typ, core_default),
            }
        })
        .collect();

    let mut prelude_lines = Vec::new();
    let core_prelude = core_default_prelude(core_default);
    if !core_prelude.is_empty() {
        prelude_lines.push(core_prelude);
    }
    if has_marker_field {
        prelude_lines.push(
            "let alef_default_marker = rustler::Atom::from_str(term.get_env(), \"$alef_default\")\n            .map_err(|error| format!(\"could not intern default marker atom: {error:?}\"))?;".to_string(),
        );
    }
    let prelude = prelude_lines.join("\n        ");
    let (carried_restore, extra_inits) = rustler_carried_json_restore(typ);

    crate::codegen::template_env::render(
        "config_gen/rustler_term_decoder.jinja",
        crate::alef_context! {
            prelude => prelude,
            fields => fields,
            carried_restore => carried_restore,
            extra_inits => extra_inits,
        },
    )
}

fn rustler_carried_json_restore(typ: &TypeDef) -> (String, Vec<String>) {
    if !crate::codegen::skipped_fields::carried_fields_are_json_roundtrippable(typ) {
        return (String::new(), carried_field_inits(typ));
    }
    let fields: Vec<&FieldDef> = crate::codegen::skipped_fields::carried_skipped_fields(typ).collect();
    let tuple_types: Vec<String> = fields
        .iter()
        .map(|field| {
            let core = crate::codegen::skipped_fields::carried_core_type(field, "", None, &[]);
            format!("Option<{core}>")
        })
        .collect();
    let tuple_type = if tuple_types.len() == 1 {
        format!("({},)", tuple_types[0])
    } else {
        format!("({})", tuple_types.join(", "))
    };
    let defaults = std::iter::repeat_n("None", fields.len()).collect::<Vec<_>>().join(", ");
    let defaults = if fields.len() == 1 {
        format!("({defaults},)")
    } else {
        format!("({defaults})")
    };
    let redact = crate::codegen::secret_errors::redact_json(&tuple_type);
    let restore = format!(
        "let __alef_carried: {tuple_type} = match alef_term_map_field(term, \"__alef_carried_state\")? {{\n            \
         Some(value) => {{\n                \
         let __alef_carried_json: String = value\n                    \
         .decode()\n                    \
         .map_err(|_| \"__alef_carried_state: expected a string\".to_string())?;\n                \
         serde_json::from_str::<{tuple_type}>(&__alef_carried_json){redact}\n                    \
         .map_err(|error| format!(\"could not decode carried state: {{error}}\"))?\n            \
         }}\n            \
         None => {defaults},\n        }};"
    );
    let extra_inits = fields
        .iter()
        .enumerate()
        .map(|(index, field)| {
            format!(
                "{}: __alef_carried.{index}",
                crate::codegen::skipped_fields::carried_field_name(&field.name)
            )
        })
        .collect();
    (restore, extra_inits)
}

fn field_type_for_term(field: &FieldDef, type_mapper: &dyn Fn(&TypeRef) -> String) -> String {
    let base = type_mapper(&field.ty);
    if field.optional && !matches!(field.ty, TypeRef::Optional(_)) {
        format!("Option<{base}>")
    } else {
        base
    }
}

fn term_field_decode(
    field: &FieldDef,
    expected: &str,
    term_decoded_types: &AHashSet<String>,
    from_term_enums: &AHashSet<String>,
) -> String {
    let key = field.name.to_snake_case();
    if let Some(nested) = nested_default_type(&field.ty, term_decoded_types) {
        let decoded = format!("{nested}::from_term(value)?");
        return if field_is_optional(field) {
            format!("Some({decoded})")
        } else {
            decoded
        };
    }
    if let Some(from_term_enum) = from_term_enum_type(&field.ty, from_term_enums) {
        let decoded = format!("{from_term_enum}::from_term(value).map_err(|error| format!(\"{key}: {{error}}\"))?");
        return if field_is_optional(field) {
            format!("Some({decoded})")
        } else {
            decoded
        };
    }
    // Only a `Vec<Named>` decodes element-wise through `from_term`. A `Vec<Option<Named>>` is left
    // to the ordinary `Decoder` impl: the element-wise path would build `Vec<Nested>` where the
    // field expects `Vec<Option<Nested>>`.
    if let TypeRef::Vec(inner) = &field.ty {
        if let TypeRef::Named(nested) = inner.as_ref()
            && term_decoded_types.contains(nested)
        {
            let nested = nested.as_str();
            let decoded = format!(
                "value.decode::<rustler::ListIterator>().map_err(|_| \"{key}: expected a list of {nested}\".to_string())?\
                 .map({nested}::from_term).collect::<Result<Vec<{nested}>, String>>()?"
            );
            return if field.optional {
                format!("Some({decoded})")
            } else {
                decoded
            };
        }
        // Bare elements only, for the same reason: `from_term_enum_type` would see through `Option`.
        if let TypeRef::Named(from_term_enum) = inner.as_ref()
            && from_term_enums.contains(from_term_enum)
        {
            let decoded = format!(
                "value.decode::<rustler::ListIterator>().map_err(|_| \"{key}: expected a list of {from_term_enum}\".to_string())?\
                 .map(|item| {from_term_enum}::from_term(item).map_err(|error| format!(\"{key}: {{error}}\")))\
                 .collect::<Result<Vec<{from_term_enum}>, String>>()?"
            );
            return if field.optional {
                format!("Some({decoded})")
            } else {
                decoded
            };
        }
    }
    format!("value.decode::<{expected}>().map_err(|_| \"{key}: expected {expected}\".to_string())?")
}

fn from_term_enum_type<'a>(ty: &'a TypeRef, from_term_enums: &AHashSet<String>) -> Option<&'a str> {
    match ty {
        TypeRef::Named(name) if from_term_enums.contains(name) => Some(name.as_str()),
        TypeRef::Optional(inner) => from_term_enum_type(inner, from_term_enums),
        _ => None,
    }
}

/// The mirror type name when a field's value is itself a `has_default` DTO we can decode natively.
fn nested_default_type<'a>(ty: &'a TypeRef, term_decoded_types: &'a AHashSet<String>) -> Option<&'a str> {
    match ty {
        TypeRef::Named(name) if term_decoded_types.contains(name) => Some(name.as_str()),
        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::Named(name) if term_decoded_types.contains(name) => Some(name.as_str()),
            _ => None,
        },
        _ => None,
    }
}

fn field_is_optional(field: &FieldDef) -> bool {
    field.optional || matches!(field.ty, TypeRef::Optional(_))
}

/// Generate a Rustler (Elixir) kwargs constructor for a type with `has_default`.
/// Accepts keyword list or map, applies defaults for missing fields.
pub fn gen_rustler_kwargs_constructor(typ: &TypeDef, type_mapper: &dyn Fn(&TypeRef) -> String) -> String {
    let fields: Vec<_> = constructor_fields(typ)
        .map(|field| {
            crate::alef_context! {
                name => crate::codegen::naming::internal_rust_identifier(&field.name),
                assignment => field_assignment(field, typ, type_mapper, None),
            }
        })
        .collect();

    crate::codegen::template_env::render(
        "config_gen/rustler_kwargs_constructor.jinja",
        crate::alef_context! {
            prelude => "",
            fields => fields,
            extra_inits => carried_field_inits(typ),
        },
    )
}
