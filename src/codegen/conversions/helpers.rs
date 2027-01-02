mod clippy_allow;
mod core_wrappers;
mod eligibility;
mod enum_arms;
mod field_fragments;
mod newtypes;
mod paths;
mod primitives;
mod text_value;
mod type_discovery;

pub(crate) use clippy_allow::{clippy_allow_attr_line, needs_clippy_allow};
pub(crate) use core_wrappers::{
    unwrap_smart_pointer, unwrap_smart_pointer_in_option, wrap_smart_pointer, wrap_smart_pointer_in_option,
};
pub use eligibility::{
    can_generate_conversion, can_generate_enum_conversion, can_generate_enum_conversion_from_core, convertible_types,
    core_to_binding_convertible_types, core_to_binding_from_impl_emitted, has_sanitized_fields, is_newtype,
    is_tuple_variant, pyo3_from_json_eligible, pyo3_to_json_type_names, variant_emits_tuple_form,
};
pub(crate) use eligibility::{
    is_tuple_type_name, is_vec_of_named, map_holds_named, private_state_is_unserialized, unit_enum_stand_ins,
};
pub use enum_arms::{binding_to_core_match_arm_ext_cfg, core_to_binding_match_arm_ext_cfg};
pub(crate) use field_fragments::{
    sanitized_field_to_binding_expr, sanitized_map_field_to_core_expr, sanitized_vec_field_to_core_expr,
};
pub(crate) use newtypes::{
    PlainLeaves, apply_explicit_field_newtype_from_core, apply_explicit_field_newtype_to_core,
    apply_field_newtype_from_core, apply_field_newtype_to_core, apply_newtype_from_core,
    apply_newtype_from_core_after_optionals, apply_param_newtype_to_core, convert_plain_leaves, core_container_type,
    explicit_newtype_covers_non_identity_leaves, explicit_newtype_replaces_base_conversion,
    explicit_newtype_uses_wasm_jsvalue, has_ordered_keys, is_explicit_newtype, is_legacy_scalar_newtype,
    is_legacy_text_newtype, sort_map_keys,
};
pub use paths::{
    apply_crate_remaps, build_type_path_map, core_enum_path, core_enum_path_remapped, core_type_path,
    core_type_path_remapped, resolve_named_path,
};
pub(crate) use primitives::{
    binding_prim_str, cast_f32_leaves, core_prim_str, f32_map_conversion, is_f32_vec, needs_f64_cast, needs_i32_cast,
    needs_i64_cast,
};
pub(crate) use text_value::{text_value_companion, text_value_enum_names, text_value_field_is_optional};
pub use type_discovery::{close_over_field_types, field_references_excluded_type, input_type_names};
