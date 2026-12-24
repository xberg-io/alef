use crate::codegen::generators::enum_has_data_variants;
use crate::codegen::naming::wire_variant_value;
use crate::codegen::serde_enum_repr::serde_enum_repr;
use crate::codegen::shared::binding_fields;
use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, EnumDef, EnumVariant};
use crate::docs::descriptions::generate_enum_variant_description;
use crate::docs::doc_cleaning::{clean_doc_in_api, clean_doc_inline_in_api, demote_headings_to_start_at};
use crate::docs::enum_payload_fields::variant_field_descriptions;
use crate::docs::formatting::escape_table_cell;
use crate::docs::is_doc_hidden;
use crate::docs::naming::{enum_variant_name, field_name, lang_code_fence, type_name};
use crate::docs::{doc_type, template_env, version_labels};

use super::function_render::push_version_annotation;

/// For a WASM untagged data enum, the note-plus-code-block that replaces the `Value |
/// Description` table below: that table's framing (a fixed set of named, referenceable
/// "values") does not hold for these types at all in the WASM binding -- `enums::gen_enum` is
/// never called for them (see its own `~keep` note), so there is no `Wasm{Enum}` class or
/// member to reference by name. What a JS/TS caller actually sees is the structural TypeScript
/// union `backends::wasm::docs_ts_type_for_untagged_enum` computes -- the SAME function the
/// WASM backend itself calls to emit the `.d.ts`, so this can never independently drift from
/// the real generated type the way the old per-variant table did. Returns `None` for every
/// other language, and for a WASM enum that does not lower this way (see that function's own
/// doc). ~keep
fn wasm_untagged_union_note(
    en: &EnumDef,
    lang: Language,
    config: &ResolvedCrateConfig,
    api: &ApiSurface,
) -> Option<String> {
    if lang != Language::Wasm {
        return None;
    }
    let ts_type = crate::backends::wasm::docs_ts_type_for_untagged_enum(en, api, config)?;
    let mut out = String::new();
    out.push_str(
        "This type has no dedicated class in the WASM binding. It is expressed as the following \
         structural TypeScript type:\n\n",
    );
    out.push_str(&template_env::render(
        "code_block.jinja",
        crate::alef_context! { lang_code => lang_code_fence(lang), body => ts_type },
    ));
    Some(out)
}

/// The spelling one enum variant must take in a language page's `Value` table.
///
/// A plain enum exposes a host member, which [`enum_variant_name`] resolves. A *tagged data*
/// enum has a different surface per language, and rendering the plain-enum member spelling
/// there documents a name the binding never declares (issue #980):
/// - Java lowers it to a sealed interface whose variants are nested records named after the
///   Rust variant verbatim (`gen_java_tagged_union`), e.g. `NodeContent.Formula`.
/// - Python and TypeScript lower it to a tag object/union, so the value a caller compares is
///   serde's wire discriminator (`"formula"`), not `FORMULA`/`Formula`. A variant carrying its
///   own `#[serde(untagged)]` is the exception: it serializes as a bare payload with no
///   discriminator, so it keeps the no-discriminator label (`enum_variant_name`) the
///   whole-untagged representation already uses.
///
/// Each arm asks the same predicate the backend's own emitter routes through, rather than
/// re-deriving the representation here. ~keep
fn enum_value_label(en: &EnumDef, variant: &EnumVariant, lang: Language, api: &ApiSurface, ffi_prefix: &str) -> String {
    match lang {
        Language::Java if crate::backends::java::gen_bindings::emits_sealed_interface(en) => variant.name.clone(),
        Language::Python
            if !variant.serde_untagged && enum_has_data_variants(en) && serde_enum_repr(en).tag().is_some() =>
        {
            wire_variant_value(
                &variant.name,
                variant.serde_rename.as_deref(),
                en.serde_rename_all.as_deref(),
            )
        }
        Language::Node if crate::backends::napi::emits_wire_discriminator(en, &api.types) => wire_variant_value(
            &variant.name,
            variant.serde_rename.as_deref(),
            en.serde_rename_all.as_deref(),
        ),
        _ => enum_variant_name(&variant.name, lang, ffi_prefix),
    }
}

fn variant_description(
    en: &EnumDef,
    variant: &EnumVariant,
    lang: Language,
    api: &ApiSurface,
    ffi_prefix: &str,
) -> String {
    let mut vdoc = if !variant.doc.is_empty() {
        clean_doc_inline_in_api(&variant.doc, lang, api, Some(&en.name), ffi_prefix)
    } else {
        generate_enum_variant_description(&variant.name)
    };
    let variant_fields: Vec<_> = if lang == Language::Rust {
        variant
            .fields
            .iter()
            .filter(|field| !is_doc_hidden(&field.binding_exclusion_reason))
            .collect()
    } else {
        binding_fields(&variant.fields).collect()
    };
    if !variant_fields.is_empty() {
        let (fields_desc, fields_label) = variant_field_descriptions(
            en,
            variant,
            &variant_fields,
            api,
            |name| field_name(name, lang),
            |f| doc_type(&f.ty, lang, ffi_prefix),
        );
        vdoc = format!("{vdoc} — {fields_label}: {}", fields_desc.join(", "));
    }
    if let Some(ref since) = variant.version.since {
        let since = version_labels::major_minor(since);
        vdoc = format!("{vdoc} — **Since:** `v{since}`");
    }
    if let Some(ref dep) = variant.version.deprecated {
        let dep_note = match (&dep.since, &dep.note) {
            (Some(s), Some(n)) => format!("Deprecated since `v{}`: {n}", version_labels::major_minor(s)),
            (Some(s), None) => format!("Deprecated since `v{}`", version_labels::major_minor(s)),
            (None, Some(n)) => format!("Deprecated: {n}"),
            (None, None) => "Deprecated".to_string(),
        };
        vdoc = format!("{vdoc} — {dep_note}");
    }
    vdoc
}

pub(super) fn render_enum(
    en: &EnumDef,
    lang: Language,
    config: &ResolvedCrateConfig,
    api: &ApiSurface,
    ffi_prefix: &str,
) -> String {
    let mut out = String::new();
    let ename = type_name(&en.name, lang, ffi_prefix);

    out.push_str(&template_env::render(
        "heading.jinja",
        crate::alef_context! { marker => "####", title => ename },
    ));

    push_version_annotation(&mut out, &en.version);

    let doc = clean_doc_in_api(&en.doc, lang, api, Some(&en.name), ffi_prefix);
    // Nest under the `####` heading emitted just above, rather than shifting by a fixed
    // number of levels. A fixed `+2` assumes the doc comment starts at `#`, and a section that
    // starts anywhere else lands ABOVE its own parent: a rustdoc `# Observability` surfaced as
    // `###` under a `####` item, so it read as a sibling of the page's `### Functions` section and
    // took a bogus entry in the table of contents with it. ~keep
    let doc = demote_headings_to_start_at(&doc, 5);
    if !doc.is_empty() {
        out.push_str(&doc);
        out.push('\n');
        out.push('\n');
    }

    if let Some(note) = wasm_untagged_union_note(en, lang, config, api) {
        out.push_str(&note);
        out.push('\n');
        return out;
    }

    out.push_str("| Value | Description |\n");
    out.push_str("|-------|-------------|\n");
    for variant in en
        .variants
        .iter()
        .filter(|variant| !is_doc_hidden(&variant.binding_exclusion_reason))
    {
        let vname = enum_value_label(en, variant, lang, api, ffi_prefix);
        let vdoc = variant_description(en, variant, lang, api, ffi_prefix);
        out.push_str(&template_env::render(
            "variant_row.jinja",
            crate::alef_context! { name => escape_table_cell(&vname), doc => escape_table_cell(&vdoc) },
        ));
    }
    out.push('\n');

    out
}

#[cfg(test)]
mod tests;
