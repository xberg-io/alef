//! Tests of the generated Ruby sum-type classes (`[crates.ruby] wrapper_tests`).

use std::fmt::Write as _;
use std::path::Path;

use crate::backends::magnus::gen_bindings::classes::{is_write_only_variant_field, variant_field_wire_name};
use crate::codegen::serde_enum_repr::{serde_enum_repr, serde_flattens_newtype_payload, tagged_object_tag_key};
use crate::core::backend::GeneratedFile;
use crate::core::hash::{self, CommentStyle};
use crate::core::ir::{EnumDef, EnumVariant, PrimitiveType, TypeDef, TypeRef};

#[cfg(test)]
mod tests;

const SUITE: &str = include_str!("alef_wrappers_spec.rb.template");

/// The spec for the `Data` classes of `enums`, in `spec/` beside `lib_dir`.
///
/// Variants whose wire form is not "the tag beside the named fields" (tuple payloads, adjacent
/// tagging, fields serde only reads) have no expectation to state, so they are left out.
pub(super) fn generate(
    lib_dir: &Path,
    gem_name: &str,
    module_name: &str,
    enums: &[&EnumDef],
    types: &[TypeDef],
) -> Option<GeneratedFile> {
    let mut table = String::new();
    for definition in enums {
        let tag = tagged_object_tag_key(definition);
        for variant in definition.variants.iter().filter(|v| is_plain(definition, v, types)) {
            let wire = crate::codegen::naming::wire_variant_value(
                &variant.name,
                variant.serde_rename.as_deref(),
                definition.serde_rename_all.as_deref(),
            );
            let fields: Vec<String> = variant
                .fields
                .iter()
                .enumerate()
                .map(|(index, field)| {
                    let wire_name = (!field.serde_skip)
                        .then(|| variant_field_wire_name(field, index, variant, definition))
                        .map_or("nil".to_string(), |name| format!("{name:?}"));
                    let (value, written) = sample(&field.ty, &field.name, index);
                    format!("{:?} => [{wire_name}, {value}, {written}]", field.name)
                })
                .collect();
            let _ = writeln!(
                table,
                "  [{:?}, {:?}, \"{}?\", {:?}, {:?}, {{ {} }}],",
                definition.name,
                format!("{}{}", definition.name, variant.name),
                crate::codegen::naming::pascal_to_snake(&variant.name),
                tag,
                wire,
                fields.join(", ")
            );
        }
    }
    if table.is_empty() {
        return None;
    }
    let suite = SUITE
        .replace("@GEM@", gem_name)
        .replace("@MODULE@", module_name)
        .replace("  # @VARIANTS@\n", &table);
    Some(GeneratedFile {
        path: lib_dir
            .parent()
            .unwrap_or(Path::new(""))
            .join("spec/alef_wrappers_spec.rb"),
        content: format!("{}{suite}", hash::header(CommentStyle::Hash)),
        generated_header: true,
    })
}

fn is_plain(definition: &EnumDef, variant: &EnumVariant, types: &[TypeDef]) -> bool {
    serde_enum_repr(definition).content().is_none()
        && !serde_flattens_newtype_payload(definition, variant, types)
        && variant
            .fields
            .iter()
            .all(|field| field.name != "_0" && !is_write_only_variant_field(definition, variant, field))
}

/// A Ruby value of `ty` for the field `name`, and what `to_json` writes for it, as parsed JSON.
fn sample(ty: &TypeRef, name: &str, index: usize) -> (String, String) {
    let text = format!("\"alef-{name}\"");
    match ty {
        TypeRef::Optional(inner) => sample(inner, name, index),
        TypeRef::Vec(inner) => {
            let (value, written) = sample(inner, name, index);
            (format!("[{value}]"), format!("[{written}]"))
        }
        TypeRef::Primitive(PrimitiveType::Bool) => ("true".to_string(), "true".to_string()),
        TypeRef::Primitive(PrimitiveType::F32 | PrimitiveType::F64) => (format!("{index}.5"), format!("{index}.5")),
        TypeRef::Primitive(_) | TypeRef::Duration => (format!("{}", index + 7), format!("{}", index + 7)),
        TypeRef::Bytes => (text.clone(), format!("{text}.bytes")),
        TypeRef::Map(_, _) | TypeRef::Json => {
            let value = format!("{{ \"alef\" => {text} }}");
            (value.clone(), format!("::JSON.generate({value})"))
        }
        _ => (text.clone(), text),
    }
}
