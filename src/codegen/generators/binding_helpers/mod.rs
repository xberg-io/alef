mod analysis;
mod async_body;
mod call_args;
mod element_args;
pub(crate) use element_args::element_argument;
mod error_conversion;
mod let_bindings;
mod lossy_fields;
mod returns;
mod unimplemented;

pub(crate) use analysis::api_has_maps;
pub use analysis::{
    can_auto_delegate_function_with_named_let_bindings, has_named_params, is_simple_non_opaque_binding_param,
    is_simple_non_opaque_param,
};
pub(crate) use analysis::{is_container_binding_param, is_named_list};
pub use async_body::{gen_async_body, gen_async_body_with_error_type};
pub(crate) use call_args::{
    apply_param_newtype_argument, decoded_map_argument, map_argument, map_values_argument, named_map_argument,
    opaque_optional_arg,
};
pub use call_args::{
    core_bytes_from_owned, gen_call_args, gen_call_args_cfg, gen_call_args_no_promote,
    gen_call_args_no_promote_json_values, gen_call_args_vec, gen_call_args_with_let_bindings,
    gen_call_args_with_let_bindings_json_str, gen_call_args_with_let_bindings_json_str_cast_vec,
    gen_call_args_with_let_bindings_json_str_no_promote, gen_call_args_with_let_bindings_json_str_vec,
    gen_call_args_with_let_bindings_mutex, gen_call_args_with_let_bindings_mutex_json_str,
    gen_call_args_with_let_bindings_mutex_no_promote, gen_call_args_with_let_bindings_no_promote,
};
pub(crate) use error_conversion::resolve_err_conv;
pub(in crate::codegen::generators) use let_bindings::{gen_named_let_bindings, gen_named_let_bindings_by_ref};
pub use let_bindings::{
    gen_named_let_bindings_no_promote, gen_named_let_bindings_pub, gen_named_let_bindings_pub_with_paths,
    gen_named_let_bindings_with_augmented, gen_serde_let_bindings,
};
pub use lossy_fields::{gen_lossy_binding_to_core_fields, gen_lossy_binding_to_core_fields_mut};
pub(crate) use returns::map_return;
pub use returns::{
    apply_return_newtype_unwrap, copy_lent_numbers, host_list_suffix, owned_number_slice, primitive_return_cast_suffix,
    wrap_return, wrap_return_with_mutex, wrap_return_with_mutex_mapped,
};
pub use unimplemented::gen_unimplemented_body;

/// What a PyO3 future resolves to for a Rust `()`: a future hands `()` to Python as an empty
/// tuple, where a plain return would give `None`. ~keep
pub(crate) const PYO3_ASYNC_UNIT: &str = "None::<()>";
