use crate::codegen::cfg::is_host_owned_rust_path;
use crate::codegen::conversions::helpers::is_tuple_variant;
use crate::codegen::generators::type_paths::resolve_type_path;
use crate::core::ir::{EnumDef, EnumVariant};
use std::collections::HashMap;

/// A variant behind `#[cfg(...)]` needs different treatment depending on who owns the enum
/// (see [`is_host_owned_rust_path`], the same authority `codegen::cfg::collect_cfg_gates` uses
/// to decide which cfgs get a Cargo feature forwarded for them). A host-owned gated variant
/// keeps its match arm under a matching `#[cfg(...)]` guard -- forwarding already declared that
/// feature, so the gate is valid. A variant merged in from a foreign `[[crates.source_crates]]`
/// crate carries that crate's own cfg gate, which this generated crate's `Cargo.toml` never
/// declares as a feature; re-emitting it verbatim is an `unexpected cfg condition value` error,
/// so the arm is dropped entirely instead -- named and counted via `tracing::debug!`, not
/// silently; `codegen::foreign_cfg_variants` raises the same fact to WARN once for the whole run
/// rather than once per backend and direction -- mirroring `codegen::conversions::enums::emit_cfg_gated_arm` and
/// `backends::ffi::gen_bindings::types::gen_enum_from_i32_rs_helper`. ~keep
fn emit_cfg_gated_arm(
    enum_def: &EnumDef,
    variant: &EnumVariant,
    is_host_enum: bool,
    pattern: &str,
    expression: &str,
    direction: &str,
) -> Option<String> {
    if variant.cfg.is_some() && !is_host_enum {
        tracing::debug!(
            enum_name = %enum_def.name,
            enum_rust_path = %enum_def.rust_path,
            variant_name = %variant.name,
            cfg = variant.cfg.as_deref().unwrap_or_default(),
            direction = direction,
            "dropping extendr enum conversion match arm for a foreign-crate variant behind a \
             #[cfg(...)] this generated crate cannot declare as a Cargo feature; the variant is \
             unreachable from this conversion"
        );
        return None;
    }
    Some(crate::backends::extendr::template_env::render(
        format!("enum_from_{direction}_arm.jinja").as_str(),
        crate::alef_context! {
            pattern => pattern,
            expression => expression,
            cfg => variant.cfg.as_deref(),
        },
    ))
}

pub(super) fn gen_from_binding_to_core(
    enum_def: &EnumDef,
    core_import: &str,
    type_paths: &HashMap<String, String>,
    configured_features: Option<&[String]>,
) -> String {
    let core_path = resolve_type_path(&enum_def.name, core_import, type_paths);
    let binding_name = enum_def.name.as_str();
    let is_host_enum = is_host_owned_rust_path(core_import, &enum_def.rust_path);
    let arms: Vec<String> = enum_def
        .variants
        .iter()
        .filter_map(|variant| {
            let pattern = binding_pattern(binding_name, variant);
            let expression = core_expression(variant);
            emit_cfg_gated_arm(
                enum_def,
                variant,
                is_host_enum,
                &pattern,
                &expression,
                "binding_to_core",
            )
        })
        .collect();

    let catch_all = binding_to_core_catch_all(enum_def, &core_path, is_host_enum, configured_features);
    let gated_off = catch_all
        .is_none()
        .then(|| crate::codegen::conversions::gated_off_variant_cfg(enum_def, is_host_enum))
        .flatten();

    crate::backends::extendr::template_env::render(
        "enum_from_binding_to_core_impl.jinja",
        crate::alef_context! {
            binding_name => binding_name,
            core_path => core_path,
            arms => arms,
            catch_all => catch_all,
            gated_off => gated_off,
        },
    )
}

pub(super) fn gen_from_core_to_binding(
    enum_def: &EnumDef,
    core_import: &str,
    type_paths: &HashMap<String, String>,
    configured_features: Option<&[String]>,
) -> String {
    let core_path = resolve_type_path(&enum_def.name, core_import, type_paths);
    let binding_name = enum_def.name.as_str();
    let is_host_enum = is_host_owned_rust_path(core_import, &enum_def.rust_path);
    let arms: Vec<String> = enum_def
        .variants
        .iter()
        .filter_map(|variant| {
            let pattern = core_pattern(&core_path, variant);
            let expression = binding_expression(variant);
            emit_cfg_gated_arm(
                enum_def,
                variant,
                is_host_enum,
                &pattern,
                &expression,
                "core_to_binding",
            )
        })
        .collect();

    let catch_all = core_to_binding_catch_all(enum_def, &core_path, is_host_enum, configured_features);

    crate::backends::extendr::template_env::render(
        "enum_from_core_to_binding_impl.jinja",
        crate::alef_context! {
            binding_name => binding_name,
            core_path => core_path,
            arms => arms,
            catch_all => catch_all,
        },
    )
}

/// The wildcard the binding->core `From` impl needs, if any.
///
/// This match is over the BINDING enum extendr itself declares (`generators::gen_enum`, the
/// declaration used whenever this bespoke module is reached). Its variants are exactly the ones
/// this function emits arms for, minus a FOREIGN cfg-gated variant whose arm is dropped while the
/// declaration keeps it (see [`emit_cfg_gated_arm`]). `#[non_exhaustive]` says something about the
/// CORE type, not about the binding enum: the binding enum mirrors every variant alef extracted,
/// so the match stays exhaustive and no wildcard is needed. Counting the core attribute here (via
/// `EnumDef::admits_variants_beyond_generated_arms`) emitted `_ => Self::default()` in this
/// direction, where `Self` is the CORE type -- `E0599: no function or associated item named
/// 'default'` for a `#[non_exhaustive]` core enum with no `Default` (a downstream
/// crate's `WarningKind`). That is the same rule `codegen::conversions::gen_enum_from_binding_to_core_cfg`
/// already applies by passing `has_excluded_variants = false` for this direction.
///
/// `declaration_may_drop_variant` stays `true`: `generators::gen_enum` drops a foreign cfg-gated
/// variant this binding's own configured feature set proves unreachable, the same verdict
/// `enum_variant_declaration` computes, so the declaration and this arm list agree about it. ~keep
fn binding_to_core_catch_all(
    enum_def: &EnumDef,
    core_path: &str,
    is_host_enum: bool,
    configured_features: Option<&[String]>,
) -> Option<String> {
    let needs_catch_all = crate::codegen::conversions::enum_conversion_needs_catch_all_for_features(
        enum_def,
        is_host_enum,
        // Excluded variants never reach the binding declaration (`gen_enum` iterates `variants`
        // only), so they cannot leave this match non-exhaustive. ~keep
        false,
        configured_features,
        true,
    ) || has_data_variants(enum_def);
    needs_catch_all.then(|| {
        let fallback = binding_to_core_fallback(enum_def, core_path, "A binding variant with no core counterpart");
        crate::backends::extendr::template_env::render(
            "enum_from_binding_to_core_catch_all.jinja",
            crate::alef_context! {
                note => fallback.note,
                expression => fallback.expression,
            },
        )
    })
}

/// The wildcard the core->binding `From` impl needs, if any.
///
/// This match is over the real CORE type, which alef does not declare and cannot influence, so
/// `enum_conversion_needs_catch_all_for_features` gets `declaration_may_drop_variant = true`: the
/// configured feature proof about the dependency is already the complete answer.
/// `#[non_exhaustive]` and excluded variants genuinely admit variants with no generated arm here,
/// so the wildcard stays -- and it must stay documented, because it maps an unknown core variant
/// onto one the binding does know. ~keep
fn core_to_binding_catch_all(
    enum_def: &EnumDef,
    core_path: &str,
    is_host_enum: bool,
    configured_features: Option<&[String]>,
) -> Option<String> {
    let needs_catch_all = crate::codegen::conversions::enum_conversion_needs_catch_all_for_features(
        enum_def,
        is_host_enum,
        enum_def.admits_variants_beyond_generated_arms(),
        configured_features,
        true,
    ) || has_data_variants(enum_def);
    needs_catch_all.then(|| {
        crate::backends::extendr::template_env::render(
            "enum_from_core_to_binding_catch_all.jinja",
            crate::alef_context! {
                note => vec![
                    format!("`{core_path}` can carry a variant this binding has no arm for: it is"),
                    "`#[non_exhaustive]`, excludes a variant, or a cfg-gated variant's arm was dropped.".to_string(),
                    "Map such a variant to the binding enum's documented `Default` variant; this fallback is".to_string(),
                    "lossy by nature, but it keeps the infallible `From` conversion total.".to_string(),
                ],
            },
        )
    })
}

fn has_data_variants(enum_def: &EnumDef) -> bool {
    enum_def.variants.iter().any(|variant| !variant.fields.is_empty())
}

/// The value a binding->core `From` impl returns for a binding value the core type cannot
/// represent, plus the note that documents it in the generated code.
///
/// `Self::default()` is only a legal fallback when the CORE enum really implements `Default`
/// (`EnumDef::has_default`, recorded by the extractor for both `#[derive(Default)]` and a manual
/// `impl Default`). When it does not, an infallible `From` still has to return a core value, so
/// the fallback is the first unit variant with no `#[cfg(...)]` gate -- a variant that exists in
/// every build -- and the generated comment says exactly which one and why. Silently mapping onto
/// an unrelated variant without that comment is the semantic lie this helper exists to prevent. A
/// core enum whose unit variants are all cfg-gated, or which has no unit variant at all, leaves no
/// value that exists in every build, so the arm documents and panics instead. ~keep
pub(super) struct CoreFallback {
    pub expression: String,
    pub note: Vec<String>,
}

pub(super) fn binding_to_core_fallback(enum_def: &EnumDef, core_path: &str, subject: &str) -> CoreFallback {
    if enum_def.has_default {
        return CoreFallback {
            expression: "Self::default()".to_string(),
            note: vec![format!("{subject} maps to `{core_path}`'s `Default` implementation.")],
        };
    }
    match enum_def
        .variants
        .iter()
        .find(|variant| variant.fields.is_empty() && variant.cfg.is_none())
    {
        Some(variant) => CoreFallback {
            expression: core_expression(variant),
            note: vec![
                format!("{subject} cannot be represented in `{core_path}`, which implements no `Default`."),
                format!(
                    "Map it to `{core_path}::{}`, the documented fallback that exists in every build:",
                    variant.name
                ),
                "an ungated unit variant, so no `#[cfg(...)]` can remove it (E0599 avoided).".to_string(),
            ],
        },
        None => CoreFallback {
            expression: format!(
                "unreachable!(\"`{}` has no ungated unit variant to fall back to\")",
                enum_def.name
            ),
            note: vec![
                format!("{subject} has no representable core value: `{core_path}` implements no `Default`"),
                "and has no ungated unit variant, so no feature subset can rely on this conversion.".to_string(),
            ],
        },
    }
}

fn binding_pattern(binding_name: &str, variant: &EnumVariant) -> String {
    format!("{binding_name}::{}", variant.name)
}

fn core_pattern(core_path: &str, variant: &EnumVariant) -> String {
    if variant.fields.is_empty() {
        format!("{core_path}::{}", variant.name)
    } else if is_tuple_variant(&variant.fields) {
        format!("{core_path}::{}(..)", variant.name)
    } else {
        format!("{core_path}::{} {{ .. }}", variant.name)
    }
}

fn core_expression(variant: &EnumVariant) -> String {
    if variant.fields.is_empty() {
        format!("Self::{}", variant.name)
    } else if is_tuple_variant(&variant.fields) {
        let defaults = variant
            .fields
            .iter()
            .map(|_| "Default::default()")
            .collect::<Vec<_>>()
            .join(", ");
        format!("Self::{}({defaults})", variant.name)
    } else {
        let defaults = variant
            .fields
            .iter()
            .map(|field| format!("{}: Default::default()", field.name))
            .collect::<Vec<_>>()
            .join(", ");
        format!("Self::{} {{ {defaults} }}", variant.name)
    }
}

fn binding_expression(variant: &EnumVariant) -> String {
    format!("Self::{}", variant.name)
}
