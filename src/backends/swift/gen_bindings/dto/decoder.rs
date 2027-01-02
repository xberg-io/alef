use super::field_defaults::{EnumDefaults, non_optional_fallback};
use super::{swift_field_type, swift_typed_default_literal};
use crate::backends::swift::gen_bindings::bytes_wire::{self, WireForm};
use crate::backends::swift::naming::swift_source_ident as swift_case_ident;
use crate::backends::swift::type_map::SwiftMapper;
use crate::core::ir::{FieldDef, TypeRef};
use heck::ToLowerCamelCase;
use std::collections::HashSet;

/// Decodes absent keys through proven field defaults while preserving required siblings.
/// Absent defaults and explicit null values are distinct, including for existing owner decoders.
#[cfg(test)]
pub(crate) fn emit_decoder_init(
    mapper: &SwiftMapper,
    visible_fields: &[&FieldDef],
    zero_arg_constructible_names: &HashSet<String>,
    every_field_may_be_absent: bool,
    deny_unknown_fields: bool,
    out: &mut String,
) {
    emit_decoder_init_with_aliases(
        mapper,
        visible_fields,
        zero_arg_constructible_names,
        every_field_may_be_absent,
        out,
        DecoderKeys {
            strict: deny_unknown_fields,
            aliases: None,
            wire_key_type: "AlefWireKey",
            skipped_assignments: "",
            flatten: None,
            enum_defaults: EnumDefaults {
                own_cases: &Default::default(),
                serde_container_default: false,
                default_documents: &Default::default(),
            },
        },
    );
}

pub(super) struct DecoderKeys<'a> {
    pub(super) strict: bool,
    pub(super) aliases: Option<&'a super::aliases::AliasDecoding>,
    pub(super) wire_key_type: &'a str,
    pub(super) skipped_assignments: &'a str,
    pub(super) flatten: Option<&'a FlattenSpec>,
    pub(super) enum_defaults: EnumDefaults<'a>,
}

/// The emitter-wide decoder inputs, kept together so a caller passes one value rather than the
/// pair `(wire_key_type, flatten)` at every call site.
pub(super) struct DecoderSetup<'a> {
    pub(super) wire_key_type: &'a str,
    pub(super) flatten: Option<&'a FlattenSpec>,
    pub(super) enum_default_cases: &'a std::collections::HashMap<String, String>,
    pub(super) default_documents: &'a std::collections::HashMap<String, String>,
}

/// A `#[serde(flatten)]` field: the Swift property that receives the bag and
/// the wire keys already claimed by named siblings. `key_type` names the dynamic `CodingKey`
/// struct the owning type declares.
pub(super) struct FlattenSpec {
    pub(super) field: String,
    pub(super) shape: super::serde_policy::FlattenShape,
    pub(super) known_keys: Vec<String>,
    pub(super) key_type: String,
}

impl FlattenSpec {
    fn known_key_literals(&self) -> Vec<String> {
        self.known_keys
            .iter()
            .map(|key| format!("\"{}\"", crate::e2e::escape::escape_swift(key)))
            .collect()
    }
}

impl DecoderKeys<'_> {
    fn field(&self, field: &FieldDef, canonical: &str) -> String {
        self.aliases
            .and_then(|aliases| aliases.keys.get(&field.name))
            .cloned()
            .unwrap_or_else(|| format!(".{canonical}"))
    }
}

fn emit_preamble(keys: &DecoderKeys<'_>, visible_fields: &[&FieldDef], out: &mut String) {
    out.push_str("    public init(from decoder: any Decoder) throws {\n");
    out.push_str(keys.skipped_assignments);
    if let Some(aliases) = keys.aliases {
        out.push_str(&aliases.preamble);
    } else {
        if keys.strict {
            out.push_str(&crate::backends::swift::template_env::render(
                "swift_strict_unknown_keys.swift.jinja",
                crate::alef_context! { wire_key_type => keys.wire_key_type },
            ));
        }
        // A struct that is only a flattened bag reads nothing by name, and Swift warns on an
        // unused container. ~keep
        if keys.flatten.is_none() || visible_fields.iter().any(|field| !field.serde_flatten) {
            out.push_str("        let container = try decoder.container(keyedBy: CodingKeys.self)\n");
        }
    }
    if let Some(flatten) = keys.flatten {
        emit_flatten_decode(flatten, out);
    }
}

pub(super) fn emit_decoder_init_with_aliases(
    mapper: &SwiftMapper,
    visible_fields: &[&FieldDef],
    zero_arg_constructible_names: &HashSet<String>,
    every_field_may_be_absent: bool,
    out: &mut String,
    keys: DecoderKeys<'_>,
) {
    emit_preamble(&keys, visible_fields, out);
    for field in visible_fields.iter().copied().filter(|field| !field.serde_flatten) {
        let camel = swift_case_ident(&field.name.to_lower_camel_case());
        let key = keys.field(field, &camel);
        let already_optional = matches!(&field.ty, TypeRef::Optional(_));
        let is_optional = field.optional || already_optional;
        let swift_ty = swift_field_type(mapper, &field.ty);

        let literal = field.typed_default.as_ref().and_then(swift_typed_default_literal);

        if bytes_wire::contains_bytes(&field.ty) {
            let wire = WireForm::new(mapper, &field.ty, field.optional);
            let (method, fallback) = if is_optional {
                ("decodeIfPresent", literal)
            } else {
                let fallback = non_optional_fallback(
                    field,
                    &swift_ty,
                    zero_arg_constructible_names,
                    every_field_may_be_absent,
                    keys.enum_defaults,
                );
                ("decode", fallback)
            };
            let expr = format!(
                "try container.{method}({}.self, forKey: {key}){}",
                wire.decoded, wire.read
            );
            out.push_str(&crate::backends::swift::template_env::render(
                "swift_decode_wire_assignment.swift.jinja",
                crate::alef_context! { field => camel, key => key, expr => expr, fallback => fallback },
            ));
            continue;
        }

        if is_optional {
            let inner_ty = swift_ty.strip_suffix('?').unwrap_or(&swift_ty);
            // `Option<T>` defaulting to `Some(x)` reaches the IR as the bare literal for `x`, so
            // decoding an absent key as `nil` would substitute a value the source crate never
            // produces. Only a genuinely absent literal keeps the `?? nil` rendering. ~keep
            match &literal {
                Some(fb) => out.push_str(&crate::backends::swift::template_env::render(
                    "swift_decode_missing_optional_default_assignment.swift.jinja",
                    crate::alef_context! {
                        field => camel,
                        key => key,
                        ty => inner_ty,
                        fallback => fb,
                    },
                )),
                None => out.push_str(&crate::backends::swift::template_env::render(
                    "swift_decode_optional_assignment.swift.jinja",
                    crate::alef_context! {
                        field => camel,
                        key => key,
                        ty => inner_ty,
                    },
                )),
            }
            continue;
        }

        let fallback = non_optional_fallback(
            field,
            &swift_ty,
            zero_arg_constructible_names,
            every_field_may_be_absent,
            keys.enum_defaults,
        );

        match fallback {
            Some(fb) => {
                out.push_str(&crate::backends::swift::template_env::render(
                    "swift_decode_missing_default_assignment.swift.jinja",
                    crate::alef_context! {
                        field => camel,
                        key => key,
                        ty => swift_ty,
                        fallback => fb,
                    },
                ));
            }
            None => {
                out.push_str(&crate::backends::swift::template_env::render(
                    "swift_decode_required_assignment.swift.jinja",
                    crate::alef_context! {
                        field => camel,
                        key => key,
                        ty => swift_ty,
                    },
                ));
            }
        }
    }
    out.push_str("    }\n");
}

fn emit_flatten_decode(flatten: &FlattenSpec, out: &mut String) {
    out.push_str(&crate::backends::swift::template_env::render(
        "swift_structural_flatten_decode.swift.jinja",
        crate::alef_context! {
            field => flatten.field,
            known_keys => flatten.known_key_literals(),
            shape => flatten.shape.template_name(),
            key_type => flatten.key_type,
        },
    ));
}
