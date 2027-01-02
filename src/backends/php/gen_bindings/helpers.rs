mod enum_defaults;
mod enum_params;
mod panic_guard;
mod params;
mod primitives;
mod return_wrapping;
mod runtime;
mod secret_errors;
mod struct_conversion;
mod text_args;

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
pub(crate) use text_args::warn_omitted;

/// Whether the extension generates `from_json` on `typ`: every serde struct gets one, unless a
/// hand-written static `new` suppresses the generated constructors.
pub(super) fn struct_has_from_json(typ: &crate::core::ir::TypeDef, serde_available: bool) -> bool {
    let has_explicit_static_new = typ.methods.iter().any(|m| m.is_static && m.name == "new");
    serde_available && !has_explicit_static_new && !typ.fields.is_empty()
}

/// The generated `from_json` of [`struct_has_from_json`]. PHP callers always find it under that
/// name; a hand-written method of the same Rust name is registered as `fromJson`, so the generated
/// one takes another Rust name beside it.
pub(super) fn from_json_constructor(typ: &crate::core::ir::TypeDef) -> String {
    let rust_name = if typ.methods.iter().any(|m| m.name == "from_json") {
        "alef_from_json"
    } else {
        "from_json"
    };
    format!(
        "#[php(name = \"from_json\")]\npub fn {rust_name}(json: String) -> PhpResult<Self> {{\n    \
         __alef_catch_panic(|| {{\n        \
         serde_json::from_str(&json)\n            \
         .map_err({})\n    \
         }})\n\
         }}",
        json_error_closure(&typ.name)
    )
}
