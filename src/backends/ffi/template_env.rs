use minijinja::Environment;

static TEMPLATES: &[(&str, &str)] = &[
    (
        "stream_handle_functions.rs.jinja",
        include_str!("templates/stream_handle_functions.rs.jinja"),
    ),
    ("cbindgen_toml.jinja", include_str!("templates/cbindgen_toml.jinja")),
    ("build_rs.jinja", include_str!("templates/build_rs.jinja")),
    ("last_error.jinja", include_str!("templates/last_error.jinja")),
    (
        "stream_error_carrier.rs.jinja",
        include_str!("templates/stream_error_carrier.rs.jinja"),
    ),
    (
        "stream_error_map.rs.jinja",
        include_str!("templates/stream_error_map.rs.jinja"),
    ),
    (
        "stream_error_capture.rs.jinja",
        include_str!("templates/stream_error_capture.rs.jinja"),
    ),
    ("free_string.jinja", include_str!("templates/free_string.jinja")),
    ("free_bytes.jinja", include_str!("templates/free_bytes.jinja")),
    ("version_fn.jinja", include_str!("templates/version_fn.jinja")),
    ("abi_version_fn.jinja", include_str!("templates/abi_version_fn.jinja")),
    (
        "handle_registry.rs.jinja",
        include_str!("templates/handle_registry.rs.jinja"),
    ),
    (
        "handle_acquisition.rs.jinja",
        include_str!("templates/handle_acquisition.rs.jinja"),
    ),
    (
        "ffi_tokio_runtime.jinja",
        include_str!("templates/ffi_tokio_runtime.jinja"),
    ),
    (
        "ffi_cancel_token.jinja",
        include_str!("templates/ffi_cancel_token.jinja"),
    ),
    (
        "cancel_state_resolve.jinja",
        include_str!("templates/cancel_state_resolve.jinja"),
    ),
    ("type_from_json.jinja", include_str!("templates/type_from_json.jinja")),
    (
        "type_take_factory_bytes.jinja",
        include_str!("templates/type_take_factory_bytes.jinja"),
    ),
    ("type_to_json.jinja", include_str!("templates/type_to_json.jinja")),
    ("type_free.jinja", include_str!("templates/type_free.jinja")),
    ("type_new.jinja", include_str!("templates/type_new.jinja")),
    (
        "field_accessor_header.jinja",
        include_str!("templates/field_accessor_header.jinja"),
    ),
    (
        "field_presence_accessor.jinja",
        include_str!("templates/field_presence_accessor.jinja"),
    ),
    ("enum_from_i32.jinja", include_str!("templates/enum_from_i32.jinja")),
    ("enum_to_i32.jinja", include_str!("templates/enum_to_i32.jinja")),
    ("enum_free.jinja", include_str!("templates/enum_free.jinja")),
    ("enum_to_json.jinja", include_str!("templates/enum_to_json.jinja")),
    ("enum_to_string.jinja", include_str!("templates/enum_to_string.jinja")),
    ("enum_from_json.jinja", include_str!("templates/enum_from_json.jinja")),
    (
        "ffi_set_out_error_helper.jinja",
        include_str!("templates/ffi_set_out_error_helper.jinja"),
    ),
    (
        "vtable_ref_delegation_method.jinja",
        include_str!("templates/vtable_ref_delegation_method.jinja"),
    ),
    (
        "options_field_bridge_setter.rs.jinja",
        include_str!("templates/options_field_bridge_setter.rs.jinja"),
    ),
    (
        "options_field_bridge_function.rs.jinja",
        include_str!("templates/options_field_bridge_function.rs.jinja"),
    ),
    (
        "vtable_struct_header.jinja",
        include_str!("templates/vtable_struct_header.jinja"),
    ),
    (
        "vtable_struct_footer.jinja",
        include_str!("templates/vtable_struct_footer.jinja"),
    ),
    ("bridge_struct.jinja", include_str!("templates/bridge_struct.jinja")),
    ("bridge_drop.jinja", include_str!("templates/bridge_drop.jinja")),
    (
        "constructor_impl.jinja",
        include_str!("templates/constructor_impl.jinja"),
    ),
    (
        "constructor_slice_cache_init.jinja",
        include_str!("templates/constructor_slice_cache_init.jinja"),
    ),
    (
        "constructor_impl_with_cache.jinja",
        include_str!("templates/constructor_impl_with_cache.jinja"),
    ),
    (
        "constructor_field_init.jinja",
        include_str!("templates/constructor_field_init.jinja"),
    ),
    (
        "plugin_impl_header.jinja",
        include_str!("templates/plugin_impl_header.jinja"),
    ),
    (
        "plugin_impl_version.jinja",
        include_str!("templates/plugin_impl_version.jinja"),
    ),
    (
        "plugin_impl_initialize.jinja",
        include_str!("templates/plugin_impl_initialize.jinja"),
    ),
    (
        "plugin_impl_shutdown.jinja",
        include_str!("templates/plugin_impl_shutdown.jinja"),
    ),
    (
        "register_fn_header.jinja",
        include_str!("templates/register_fn_header.jinja"),
    ),
    (
        "register_fn_vtable_check.jinja",
        include_str!("templates/register_fn_vtable_check.jinja"),
    ),
    (
        "register_fn_body.jinja",
        include_str!("templates/register_fn_body.jinja"),
    ),
    (
        "return_len_companion_body.jinja",
        include_str!("templates/return_len_companion_body.jinja"),
    ),
    (
        "c_string_conversion.jinja",
        include_str!("templates/c_string_conversion.jinja"),
    ),
    ("unsafe_fn_sig.jinja", include_str!("templates/unsafe_fn_sig.jinja")),
    (
        "value_to_c_conversion.jinja",
        include_str!("templates/value_to_c_conversion.jinja"),
    ),
    ("unregister_fn.jinja", include_str!("templates/unregister_fn.jinja")),
    ("clear_fn.jinja", include_str!("templates/clear_fn.jinja")),
    (
        "vtable_delegation_method.jinja",
        include_str!("templates/vtable_delegation_method.jinja"),
    ),
    (
        "vtable_super_trait_methods.jinja",
        include_str!("templates/vtable_super_trait_methods.jinja"),
    ),
    (
        "doc_comment_lines.jinja",
        include_str!("templates/doc_comment_lines.jinja"),
    ),
    (
        "doc_comment_lines_indented.jinja",
        include_str!("templates/doc_comment_lines_indented.jinja"),
    ),
    (
        "method_safety_doc.jinja",
        include_str!("templates/method_safety_doc.jinja"),
    ),
    (
        "streaming_method_wrapper.jinja",
        include_str!("templates/streaming_method_wrapper.jinja"),
    ),
    (
        "method_wrapper_header.jinja",
        include_str!("templates/method_wrapper_header.jinja"),
    ),
    (
        "free_function_header.jinja",
        include_str!("templates/free_function_header.jinja"),
    ),
    (
        "function_wrapper_footer.jinja",
        include_str!("templates/function_wrapper_footer.jinja"),
    ),
    (
        "null_check_self_ref.jinja",
        include_str!("templates/null_check_self_ref.jinja"),
    ),
    (
        "null_check_self_mut.jinja",
        include_str!("templates/null_check_self_mut.jinja"),
    ),
    (
        "null_check_self_owned.jinja",
        include_str!("templates/null_check_self_owned.jinja"),
    ),
    (
        "snapshot_handle_self_ref.jinja",
        include_str!("templates/snapshot_handle_self_ref.jinja"),
    ),
    (
        "snapshot_handle_self_owned.jinja",
        include_str!("templates/snapshot_handle_self_owned.jinja"),
    ),
    (
        "serialized_value_to_c.jinja",
        include_str!("templates/serialized_value_to_c.jinja"),
    ),
    (
        "error_match_void.jinja",
        include_str!("templates/error_match_void.jinja"),
    ),
    (
        "error_match_non_void.jinja",
        include_str!("templates/error_match_non_void.jinja"),
    ),
    (
        "param_optional_string_conversion.jinja",
        include_str!("templates/param_optional_string_conversion.jinja"),
    ),
    (
        "param_non_optional_string_conversion.jinja",
        include_str!("templates/param_non_optional_string_conversion.jinja"),
    ),
    (
        "param_optional_json_conversion.jinja",
        include_str!("templates/param_optional_json_conversion.jinja"),
    ),
    (
        "param_non_optional_json_conversion.jinja",
        include_str!("templates/param_non_optional_json_conversion.jinja"),
    ),
    (
        "param_optional_bool_conversion.jinja",
        include_str!("templates/param_optional_bool_conversion.jinja"),
    ),
    (
        "param_optional_numeric_conversion.jinja",
        include_str!("templates/param_optional_numeric_conversion.jinja"),
    ),
    (
        "param_optional_vec_map_conversion.jinja",
        include_str!("templates/param_optional_vec_map_conversion.jinja"),
    ),
    (
        "vtable_method_doc_line.jinja",
        include_str!("templates/vtable_method_doc_line.jinja"),
    ),
    (
        "vtable_method_doc_lines.jinja",
        include_str!("templates/vtable_method_doc_lines.jinja"),
    ),
    (
        "vtable_method_field.jinja",
        include_str!("templates/vtable_method_field.jinja"),
    ),
    ("code_line.jinja", include_str!("templates/code_line.jinja")),
    (
        "match_field_start.jinja",
        include_str!("templates/match_field_start.jinja"),
    ),
    ("match_arm_value.jinja", include_str!("templates/match_arm_value.jinja")),
    (
        "bytes_field_access.jinja",
        include_str!("templates/bytes_field_access.jinja"),
    ),
    (
        "emitted_code_block.jinja",
        include_str!("templates/emitted_code_block.jinja"),
    ),
    (
        "owned_value_to_c_bool.jinja",
        include_str!("templates/owned_value_to_c_bool.jinja"),
    ),
    (
        "method_call_inline.jinja",
        include_str!("templates/method_call_inline.jinja"),
    ),
    (
        "method_call_result.jinja",
        include_str!("templates/method_call_result.jinja"),
    ),
    (
        "param_path_conversion.jinja",
        include_str!("templates/param_path_conversion.jinja"),
    ),
    ("vec_string_refs.jinja", include_str!("templates/vec_string_refs.jinja")),
    ("call_inline.jinja", include_str!("templates/call_inline.jinja")),
    (
        "call_with_result.jinja",
        include_str!("templates/call_with_result.jinja"),
    ),
    (
        "static_method_call.jinja",
        include_str!("templates/static_method_call.jinja"),
    ),
    (
        "static_method_call_result.jinja",
        include_str!("templates/static_method_call_result.jinja"),
    ),
    (
        "instance_method_call.jinja",
        include_str!("templates/instance_method_call.jinja"),
    ),
    (
        "instance_method_call_result.jinja",
        include_str!("templates/instance_method_call_result.jinja"),
    ),
    (
        "param_optional_named_conversion.jinja",
        include_str!("templates/param_optional_named_conversion.jinja"),
    ),
    (
        "param_non_optional_path_conversion.jinja",
        include_str!("templates/param_non_optional_path_conversion.jinja"),
    ),
    (
        "param_primitive_bool.jinja",
        include_str!("templates/param_primitive_bool.jinja"),
    ),
    (
        "param_primitive_newtype.jinja",
        include_str!("templates/param_primitive_newtype.jinja"),
    ),
    (
        "param_primitive_passthrough.jinja",
        include_str!("templates/param_primitive_passthrough.jinja"),
    ),
    (
        "param_non_optional_named_conversion.jinja",
        include_str!("templates/param_non_optional_named_conversion.jinja"),
    ),
    (
        "param_non_optional_bytes_conversion.jinja",
        include_str!("templates/param_non_optional_bytes_conversion.jinja"),
    ),
    (
        "param_optional_bytes_conversion.jinja",
        include_str!("templates/param_optional_bytes_conversion.jinja"),
    ),
    (
        "param_optional_fallback.jinja",
        include_str!("templates/param_optional_fallback.jinja"),
    ),
    (
        "param_optional_passthrough.jinja",
        include_str!("templates/param_optional_passthrough.jinja"),
    ),
    (
        "param_duration_conversion.jinja",
        include_str!("templates/param_duration_conversion.jinja"),
    ),
    ("formatted_line.jinja", include_str!("templates/formatted_line.jinja")),
    (
        "ffi_async_body_indent.jinja",
        include_str!("templates/ffi_async_body_indent.jinja"),
    ),
    (
        "ffi_async_capture_param.jinja",
        include_str!("templates/ffi_async_capture_param.jinja"),
    ),
    (
        "ffi_async_cached_name_init.jinja",
        include_str!("templates/ffi_async_cached_name_init.jinja"),
    ),
    (
        "ffi_async_map_err_method.jinja",
        include_str!("templates/ffi_async_map_err_method.jinja"),
    ),
    (
        "ffi_async_box_error_map.jinja",
        include_str!("templates/ffi_async_box_error_map.jinja"),
    ),
    (
        "ffi_vtable_extract.jinja",
        include_str!("templates/ffi_vtable_extract.jinja"),
    ),
    (
        "ffi_return_default_4.jinja",
        include_str!("templates/ffi_return_default_4.jinja"),
    ),
    (
        "ffi_return_default_8.jinja",
        include_str!("templates/ffi_return_default_8.jinja"),
    ),
    (
        "ffi_opt_str_storage_and_ptr.jinja",
        include_str!("templates/ffi_opt_str_storage_and_ptr.jinja"),
    ),
    (
        "ffi_opt_json_storage_open.jinja",
        include_str!("templates/ffi_opt_json_storage_open.jinja"),
    ),
    (
        "ffi_opt_nullable_ptr.jinja",
        include_str!("templates/ffi_opt_nullable_ptr.jinja"),
    ),
    (
        "ffi_cs_match_open.jinja",
        include_str!("templates/ffi_cs_match_open.jinja"),
    ),
    (
        "ffi_nul_byte_param_err.jinja",
        include_str!("templates/ffi_nul_byte_param_err.jinja"),
    ),
    ("ffi_cs_as_ptr.jinja", include_str!("templates/ffi_cs_as_ptr.jinja")),
    (
        "ffi_json_to_string.jinja",
        include_str!("templates/ffi_json_to_string.jinja"),
    ),
    (
        "ffi_json_cs_match_open.jinja",
        include_str!("templates/ffi_json_cs_match_open.jinja"),
    ),
    (
        "ffi_nul_byte_json_err.jinja",
        include_str!("templates/ffi_nul_byte_json_err.jinja"),
    ),
    (
        "ffi_nul_byte_json_param_msg.jinja",
        include_str!("templates/ffi_nul_byte_json_param_msg.jinja"),
    ),
    (
        "ffi_nul_byte_param_msg.jinja",
        include_str!("templates/ffi_nul_byte_param_msg.jinja"),
    ),
    (
        "ffi_unsafe_fp_call.jinja",
        include_str!("templates/ffi_unsafe_fp_call.jinja"),
    ),
    (
        "ffi_serde_from_str_err.jinja",
        include_str!("templates/ffi_serde_from_str_err.jinja"),
    ),
    (
        "ffi_sync_serde_from_str_err.jinja",
        include_str!("templates/ffi_sync_serde_from_str_err.jinja"),
    ),
    ("ffi_ok_rc_as.jinja", include_str!("templates/ffi_ok_rc_as.jinja")),
    (
        "ffi_serde_from_str_default.jinja",
        include_str!("templates/ffi_serde_from_str_default.jinja"),
    ),
    (
        "ffi_decode_string_result.jinja",
        include_str!("templates/ffi_decode_string_result.jinja"),
    ),
    (
        "ffi_decode_string_value.jinja",
        include_str!("templates/ffi_decode_string_value.jinja"),
    ),
    (
        "ffi_vtable_error_check.jinja",
        include_str!("templates/ffi_vtable_error_check.jinja"),
    ),
    (
        "ffi_vtable_infallible_error_check.jinja",
        include_str!("templates/ffi_vtable_infallible_error_check.jinja"),
    ),
    (
        "ffi_vtable_not_initialised_msg.jinja",
        include_str!("templates/ffi_vtable_not_initialised_msg.jinja"),
    ),
    (
        "ffi_vtable_null_out_result_msg.jinja",
        include_str!("templates/ffi_vtable_null_out_result_msg.jinja"),
    ),
    (
        "ffi_unsafe_fp_tail.jinja",
        include_str!("templates/ffi_unsafe_fp_tail.jinja"),
    ),
    (
        "bytes_result_null_check.jinja",
        include_str!("templates/bytes_result_null_check.jinja"),
    ),
    (
        "bytes_result_match.jinja",
        include_str!("templates/bytes_result_match.jinja"),
    ),
    (
        "ffi_allow_clippy_attr.jinja",
        include_str!("templates/ffi_allow_clippy_attr.jinja"),
    ),
    (
        "ffi_btree_binding.jinja",
        include_str!("templates/ffi_btree_binding.jinja"),
    ),
    (
        "param_optional_duration_conversion.jinja",
        include_str!("templates/param_optional_duration_conversion.jinja"),
    ),
    (
        "ffi_optional_enum_discriminant_match.jinja",
        include_str!("templates/ffi_optional_enum_discriminant_match.jinja"),
    ),
    (
        "ffi_enum_discriminant_match.jinja",
        include_str!("templates/ffi_enum_discriminant_match.jinja"),
    ),
    (
        "ffi_enum_from_i32_rs_arm.jinja",
        include_str!("templates/ffi_enum_from_i32_rs_arm.jinja"),
    ),
    (
        "ffi_enum_from_i32_rs_helper.jinja",
        include_str!("templates/ffi_enum_from_i32_rs_helper.jinja"),
    ),
    (
        "ffi_opaque_constructor_call.jinja",
        include_str!("templates/ffi_opaque_constructor_call.jinja"),
    ),
    (
        "ffi_opaque_constructor_header.jinja",
        include_str!("templates/ffi_opaque_constructor_header.jinja"),
    ),
    (
        "ffi_opaque_constructor_named_param.jinja",
        include_str!("templates/ffi_opaque_constructor_named_param.jinja"),
    ),
    (
        "ffi_opaque_constructor_passthrough_param.jinja",
        include_str!("templates/ffi_opaque_constructor_passthrough_param.jinja"),
    ),
    (
        "ffi_opaque_constructor_string_param.jinja",
        include_str!("templates/ffi_opaque_constructor_string_param.jinja"),
    ),
    (
        "ffi_opaque_constructor_bool_param.jinja",
        include_str!("templates/ffi_opaque_constructor_bool_param.jinja"),
    ),
    (
        "ffi_string_bridge_null_check.jinja",
        include_str!("templates/ffi_string_bridge_null_check.jinja"),
    ),
    (
        "ffi_string_bridge_param_conversion.jinja",
        include_str!("templates/ffi_string_bridge_param_conversion.jinja"),
    ),
    ("ffi_trait_impl.jinja", include_str!("templates/ffi_trait_impl.jinja")),
    (
        "ffi_trait_method_impl.jinja",
        include_str!("templates/ffi_trait_method_impl.jinja"),
    ),
    (
        "ffi_visitor_result_default_arm.jinja",
        include_str!("templates/ffi_visitor_result_default_arm.jinja"),
    ),
    (
        "ffi_visitor_result_string_arm.jinja",
        include_str!("templates/ffi_visitor_result_string_arm.jinja"),
    ),
    (
        "ffi_visitor_result_unit_arm.jinja",
        include_str!("templates/ffi_visitor_result_unit_arm.jinja"),
    ),
    (
        "ffi_visitor_with_callback_function.jinja",
        include_str!("templates/ffi_visitor_with_callback_function.jinja"),
    ),
    (
        "ffi_visitor_no_callback_function.jinja",
        include_str!("templates/ffi_visitor_no_callback_function.jinja"),
    ),
    (
        "ffi_visitor_callback_field.jinja",
        include_str!("templates/ffi_visitor_callback_field.jinja"),
    ),
    (
        "ffi_visitor_context_field.jinja",
        include_str!("templates/ffi_visitor_context_field.jinja"),
    ),
    (
        "ffi_visitor_context_required_string_setup.jinja",
        include_str!("templates/ffi_visitor_context_required_string_setup.jinja"),
    ),
    (
        "ffi_visitor_context_optional_string_setup.jinja",
        include_str!("templates/ffi_visitor_context_optional_string_setup.jinja"),
    ),
    (
        "ffi_visitor_context_required_string_init.jinja",
        include_str!("templates/ffi_visitor_context_required_string_init.jinja"),
    ),
    (
        "ffi_visitor_context_optional_string_init.jinja",
        include_str!("templates/ffi_visitor_context_optional_string_init.jinja"),
    ),
    (
        "ffi_visitor_context_bool_init.jinja",
        include_str!("templates/ffi_visitor_context_bool_init.jinja"),
    ),
    (
        "ffi_visitor_context_enum_init.jinja",
        include_str!("templates/ffi_visitor_context_enum_init.jinja"),
    ),
    (
        "ffi_visitor_context_passthrough_init.jinja",
        include_str!("templates/ffi_visitor_context_passthrough_init.jinja"),
    ),
    (
        "ffi_visitor_result_constant.jinja",
        include_str!("templates/ffi_visitor_result_constant.jinja"),
    ),
    (
        "ffi_visitor_cstring_param_setup.jinja",
        include_str!("templates/ffi_visitor_cstring_param_setup.jinja"),
    ),
    (
        "ffi_visitor_optional_string_param_setup.jinja",
        include_str!("templates/ffi_visitor_optional_string_param_setup.jinja"),
    ),
    (
        "ffi_visitor_bool_param_setup.jinja",
        include_str!("templates/ffi_visitor_bool_param_setup.jinja"),
    ),
    (
        "ffi_visitor_string_list_param_setup.jinja",
        include_str!("templates/ffi_visitor_string_list_param_setup.jinja"),
    ),
    (
        "ffi_visitor_impl_body.jinja",
        include_str!("templates/ffi_visitor_impl_body.jinja"),
    ),
    (
        "ffi_visitor_impl_method.jinja",
        include_str!("templates/ffi_visitor_impl_method.jinja"),
    ),
    (
        "service_api_rs_header.rs.jinja",
        include_str!("templates/service_api_rs_header.rs.jinja"),
    ),
    (
        "service_api_h_callback_typedef.h.jinja",
        include_str!("templates/service_api_h_callback_typedef.h.jinja"),
    ),
    (
        "service_api_h_constructor_decl.h.jinja",
        include_str!("templates/service_api_h_constructor_decl.h.jinja"),
    ),
    (
        "service_api_h_destructor_decl.h.jinja",
        include_str!("templates/service_api_h_destructor_decl.h.jinja"),
    ),
    (
        "service_api_h_entrypoint_decl_start.h.jinja",
        include_str!("templates/service_api_h_entrypoint_decl_start.h.jinja"),
    ),
    (
        "service_api_h_header_end.h.jinja",
        include_str!("templates/service_api_h_header_end.h.jinja"),
    ),
    (
        "service_api_h_header_start.h.jinja",
        include_str!("templates/service_api_h_header_start.h.jinja"),
    ),
    (
        "service_api_h_opaque_typedef.h.jinja",
        include_str!("templates/service_api_h_opaque_typedef.h.jinja"),
    ),
    (
        "service_api_h_param_decl.h.jinja",
        include_str!("templates/service_api_h_param_decl.h.jinja"),
    ),
    (
        "service_api_h_registration_decl_start.h.jinja",
        include_str!("templates/service_api_h_registration_decl_start.h.jinja"),
    ),
    (
        "service_api_opaque.rs.jinja",
        include_str!("templates/service_api_opaque.rs.jinja"),
    ),
    (
        "service_api_handler_bridge_struct.rs.jinja",
        include_str!("templates/service_api_handler_bridge_struct.rs.jinja"),
    ),
    (
        "service_api_handler_bridge_impl.rs.jinja",
        include_str!("templates/service_api_handler_bridge_impl.rs.jinja"),
    ),
    (
        "service_api_registration_function.rs.jinja",
        include_str!("templates/service_api_registration_function.rs.jinja"),
    ),
    (
        "service_api_registration_variant.rs.jinja",
        include_str!("templates/service_api_registration_variant.rs.jinja"),
    ),
    (
        "service_api_configurator_function.rs.jinja",
        include_str!("templates/service_api_configurator_function.rs.jinja"),
    ),
    (
        "service_api_entrypoint_function.rs.jinja",
        include_str!("templates/service_api_entrypoint_function.rs.jinja"),
    ),
    (
        "service_api_entrypoint_return_opaque_result.rs.jinja",
        include_str!("templates/service_api_entrypoint_return_opaque_result.rs.jinja"),
    ),
    (
        "service_api_entrypoint_return_opaque_value.rs.jinja",
        include_str!("templates/service_api_entrypoint_return_opaque_value.rs.jinja"),
    ),
    (
        "service_api_entrypoint_return_result_status.rs.jinja",
        include_str!("templates/service_api_entrypoint_return_result_status.rs.jinja"),
    ),
    (
        "service_api_entrypoint_return_void_status.rs.jinja",
        include_str!("templates/service_api_entrypoint_return_void_status.rs.jinja"),
    ),
    (
        "service_api_registration_dispatch_result.rs.jinja",
        include_str!("templates/service_api_registration_dispatch_result.rs.jinja"),
    ),
    (
        "service_api_registration_dispatch_void.rs.jinja",
        include_str!("templates/service_api_registration_dispatch_void.rs.jinja"),
    ),
    (
        "service_api_arg.rs.jinja",
        include_str!("templates/service_api_arg.rs.jinja"),
    ),
    (
        "service_api_wrapper_ctor_arg.rs.jinja",
        include_str!("templates/service_api_wrapper_ctor_arg.rs.jinja"),
    ),
];

pub(crate) fn make_env() -> Environment<'static> {
    let mut env = Environment::new();
    crate::template::configure_env(&mut env);
    for (name, src) in TEMPLATES {
        env.add_template(name, src).expect("built-in template is valid");
    }
    env
}

pub(crate) fn render(template_name: &str, ctx: minijinja::Value) -> String {
    let rendered = make_env()
        .get_template(template_name)
        .unwrap_or_else(|_| panic!("template {template_name} not found"))
        .render(ctx)
        .unwrap_or_else(|e| panic!("template {template_name} failed to render: {e}"));
    crate::core::keep_marker::strip_keep_markers(&rendered)
}

#[cfg(test)]
mod template_registration_tests {
    use super::TEMPLATES;
    use std::collections::HashSet;
    use std::path::Path;

    /// `render()` resolves names against `TEMPLATES`, not the filesystem, so a
    /// `.jinja` file added to `templates/` but never wired into this array compiles fine
    /// (`include_str!` only runs for entries that are listed) and panics only once an
    /// emitter reaches it at generation time. Compare by content rather than by
    /// registered key: some backends register a file under a shortened or aliased name,
    /// which is fine, but every file's bytes must appear in `TEMPLATES` somewhere. ~keep
    #[test]
    fn every_template_file_is_registered() {
        let templates_dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src/backends/ffi/templates"));
        let registered_contents: HashSet<&str> = TEMPLATES.iter().map(|(_, content)| *content).collect();

        let mut unregistered = Vec::new();
        collect_unregistered(templates_dir, templates_dir, &registered_contents, &mut unregistered);
        unregistered.sort();
        assert!(
            unregistered.is_empty(),
            "found .jinja file(s) in templates/ whose content is not registered in TEMPLATES: {unregistered:?}"
        );
    }

    fn collect_unregistered(
        root: &Path,
        dir: &Path,
        registered_contents: &HashSet<&str>,
        unregistered: &mut Vec<String>,
    ) {
        for entry in std::fs::read_dir(dir).expect("read templates directory") {
            let entry = entry.expect("read templates directory entry");
            let path = entry.path();
            if path.is_dir() {
                collect_unregistered(root, &path, registered_contents, unregistered);
                continue;
            }
            if path.extension().and_then(|ext| ext.to_str()) != Some("jinja") {
                continue;
            }
            let content = std::fs::read_to_string(&path).expect("read template file");
            if !registered_contents.contains(content.as_str()) {
                let relative = path
                    .strip_prefix(root)
                    .expect("template path under templates root")
                    .to_str()
                    .expect("template path is valid UTF-8")
                    .replace('\\', "/");
                unregistered.push(relative);
            }
        }
    }
}
