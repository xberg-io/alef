mod enum_defaults;
mod enum_params;
mod panic_guard;
mod params;
mod primitives;
mod return_wrapping;
mod runtime;
mod secret_errors;
mod struct_conversion;

#[allow(unused_imports)]
pub(crate) use enum_defaults::{gen_convertible_enum_tainted, gen_enum_tainted_from_binding_to_core};
pub(crate) use enum_params::{
    ensure_enum_params_decodable, optional_enum_expr, record_enums_without_serde, required_enum_expr,
};
pub(crate) use panic_guard::{PANIC_GUARD_DEFINITION, catch_panics, guard_panics};
pub(crate) use params::{
    gen_php_call_args, gen_php_call_args_with_let_bindings, gen_php_call_args_with_let_bindings_vec,
    gen_php_function_params, gen_php_named_let_bindings, has_enum_named_field, has_json_param,
    nested_vec_plain_struct_name, param_conversion_is_fallible, references_named_type, wrap_body_in_ok,
};
#[allow(unused_imports)]
pub(crate) use primitives::core_prim_str;
pub(crate) use return_wrapping::php_wrap_return;
pub(crate) use runtime::gen_tokio_runtime;
pub(crate) use secret_errors::json_error_closure;
pub(crate) use struct_conversion::gen_php_lossy_binding_to_core_fields;

/// Whether the extension generates `from_json` on `typ`: every serde struct gets one, unless a
/// hand-written static `new` suppresses the generated constructors, or a hand-written `from_json`
/// already takes the name.
pub(super) fn struct_has_from_json(typ: &crate::core::ir::TypeDef, serde_available: bool) -> bool {
    let has_explicit_static_new = typ.methods.iter().any(|m| m.is_static && m.name == "new");
    let has_own_from_json = typ.methods.iter().any(|m| m.name == "from_json");
    serde_available && !has_explicit_static_new && !has_own_from_json && !typ.fields.is_empty()
}
