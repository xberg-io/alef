//! Binding -> core construction for a core type with private fields: seed `Default`, then assign
//! the public fields.

use super::render::{
    carried_restore_statement, carries_skipped, cfg_gated_statement, field_core_conversion, fill_omitted_field,
};
use crate::codegen::conversions::ConversionConfig;
use crate::codegen::conversions::helpers::{field_references_excluded_type, needs_clippy_allow};
use crate::core::ir::TypeDef;

/// Build a `From<Binding> for Core` impl for a type whose core struct has private
/// (non-`pub`) fields.
///
/// Such a type cannot be constructed with struct-literal syntax from a foreign crate, so
/// we seed the core type's `Default` — which fills the private fields with their defaults
/// inside the defining crate — and assign only the public binding fields onto it.
///
/// When the core type does not implement `Default`, there is no foreign-crate construction
/// path (a struct literal cannot set the private fields, and there is no base to seed), so
/// we emit a `compile_error!` guiding the core author to derive `Default` (or otherwise
/// expose a constructor / exclude the type from this backend). Per-field serde `Deserialize`
/// is deliberately not used as a fallback: it suffers from `into()` target-type ambiguity
/// and fragile placeholder generation, which would trade a clear compile error for a subtle
/// runtime one.
pub(super) fn gen_private_field_construction(
    typ: &TypeDef,
    core_path: &str,
    binding_name: &str,
    config: &ConversionConfig,
) -> String {
    let mut assignments = Vec::new();
    let mut gated_statements = Vec::new();
    for field in &typ.fields {
        if field.binding_excluded {
            continue;
        }
        let references_excluded =
            !config.exclude_types.is_empty() && field_references_excluded_type(&field.ty, config.exclude_types);
        if references_excluded && typ.has_stripped_cfg_fields {
            continue;
        }
        if field.cfg.is_some()
            && !config.never_skip_cfg_field_names.contains(&field.name)
            && config.strip_cfg_fields_from_binding_struct
        {
            continue;
        }
        let optionalized = config.field_is_optionalized(typ, field);
        let conversion = field_core_conversion(field, typ, config, optionalized, references_excluded);
        let conversion = fill_omitted_field(conversion, field, typ, config);
        let Some(expr) = conversion.strip_prefix(&format!("{}: ", field.name)) else {
            continue;
        };
        if expr == "Default::default()" {
            continue;
        }
        // The binding field exists only under its gate, so the read must repeat it. ~keep
        if field.cfg.as_deref().is_some_and(|gate| !gate.is_empty()) {
            let statement = format!("__result.{} = {expr};", field.name);
            gated_statements.push(cfg_gated_statement(field, config, statement));
        } else {
            assignments.push(crate::codegen::conversions::construction::FieldAssign {
                core_field: field.name.clone(),
                expr: expr.to_string(),
            });
        }
    }

    // When the core type has no `Default`, the emitted impl is a bare `compile_error!` that
    // never references `assignments` at all, so neither lint can fire regardless of their
    // content.
    let post_statements: Vec<String> = gated_statements
        .into_iter()
        .chain(
            typ.fields
                .iter()
                .filter(|field| carries_skipped(field, config))
                .map(|field| carried_restore_statement(field, typ, config, false)),
        )
        .collect();
    let (needs_redundant_closure_allow, needs_useless_conversion_allow) = if typ.has_default {
        needs_clippy_allow(
            assignments
                .iter()
                .map(|a| a.expr.as_str())
                .chain(post_statements.iter().map(String::as_str)),
        )
    } else {
        (false, false)
    };
    let mut allow_attrs: Vec<&str> = vec!["clippy::field_reassign_with_default, clippy::let_and_return"];
    match (needs_redundant_closure_allow, needs_useless_conversion_allow) {
        (true, true) => allow_attrs.push("clippy::redundant_closure, clippy::useless_conversion"),
        (true, false) => allow_attrs.push("clippy::redundant_closure"),
        (false, true) => allow_attrs.push("clippy::useless_conversion"),
        (false, false) => {}
    }

    crate::codegen::conversions::construction::gen_private_field_from_impl(
        &crate::codegen::conversions::construction::PrivateFieldImpl {
            core_path,
            binding_name,
            param: "val",
            has_default: typ.has_default,
            assignments: &assignments,
            post_statements: &post_statements,
            allow_attrs: &allow_attrs,
        },
    )
}
