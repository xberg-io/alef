//! Private mirror-struct storage for skipped fields whose value is carried (alef#1127).
//!
//! The storage is spelled with the same mirror types as ordinary fields, not the core types.
//! flutter_rust_bridge resolves a type by its name, so `core::Foo` inside a mirror struct becomes
//! the distinct `crate::Foo` in `frb_generated.rs`, and `std` types such as `PathBuf` are emitted
//! there without their path. A carried value therefore converts exactly like an ordinary field of
//! the same type.

use std::collections::HashSet;

use super::conversions::frb_rust_type;
use super::mirror_conversions::{collect_named_types_from_type_ref, field_from_expr_to_core};
use crate::codegen::skipped_fields::{carried_field_name, is_carried_skipped_field};
use crate::core::ir::{ApiSurface, FieldDef};

/// Local the restore block binds the stored value to.
const CARRIED_VALUE: &str = "__alef_carried_value";

/// `None` is "not carried" (a value built in Dart). FRB rejects `Option<Option<T>>`, so an
/// optional field stores `Option<Vec<T>>`: `Some(vec![])` is carried `None`.
pub(super) fn storage_type(field: &FieldDef) -> String {
    let mirror_ty = frb_rust_type(&field.ty, field.optional);
    match mirror_ty
        .strip_prefix("Option<")
        .and_then(|rest| rest.strip_suffix('>'))
    {
        Some(inner) => format!("Option<Vec<{inner}>>"),
        None => format!("Option<{mirror_ty}>"),
    }
}

/// Wrap the ordinary core-to-mirror expression of `field` into its storage.
pub(super) fn from_core_expr(field: &FieldDef, converted: &str) -> String {
    if field.optional {
        format!("Some({converted}.into_iter().collect())")
    } else {
        format!("Some({converted})")
    }
}

/// Move a carried value back into the core struct.
pub(super) fn restore_statement(field: &FieldDef, source_crate_name: &str) -> String {
    let carry_name = carried_field_name(&field.name);
    let mut local = field.clone();
    local.name = CARRIED_VALUE.to_string();
    let converted =
        field_from_expr_to_core(&local, source_crate_name).replace(&format!("v.{CARRIED_VALUE}"), CARRIED_VALUE);
    let unwrap = if field.optional {
        format!("let {CARRIED_VALUE} = {CARRIED_VALUE}.into_iter().next(); ")
    } else {
        String::new()
    };
    format!(
        "if let Some({CARRIED_VALUE}) = v.{carry_name} {{ {unwrap}__result.{} = {converted}; }}",
        field.name
    )
}

/// Stop carrying fields that name a type `[crates.dart] exclude_types` removes: it has no mirror
/// to store the value in.
pub(super) fn drop_unmirrored_carries(api: &mut ApiSurface, exclude_types: &HashSet<String>) {
    for typ in &mut api.types {
        for field in &mut typ.fields {
            let unmirrored = collect_named_types_from_type_ref(&field.ty)
                .iter()
                .any(|name| exclude_types.contains(name));
            if unmirrored && is_carried_skipped_field(field) {
                field.carried_core_eligible = Some(false);
            }
        }
    }
}
