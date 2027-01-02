mod carried_fields;
mod family_interfaces;
pub(crate) use family_interfaces::{
    FamilyInterfaceNames, default_interface_names, family_interface_names_with_reserved, interface_name,
};
mod hierarchy;
pub(crate) use carried_fields::{CarriedField, carried_error_field, serde_type_names};
pub use hierarchy::{
    ClassFamilies, ExceptionNaming, additional_exception_families, exception_families, exception_lineage,
    lineage_methods, same_exception_lineage, shared_exception_classes, shared_introspection,
    validate_exception_hierarchy, validate_family_interface_names,
};
mod host_langs;
mod last_error_fields;
mod napi_wasm;
mod native;
mod php;
mod pyo3;
mod python_names;
mod ruby;
mod rustler;
pub use php::{
    gen_php_error_dispatch, gen_php_error_stubs, gen_php_error_types, php_error_class_names, php_error_interface_names,
    php_error_interface_names_with_root,
};
pub use ruby::{gen_magnus_error_class_registrations, gen_magnus_error_converter, gen_magnus_error_dispatch};
mod shared;

pub(crate) use shared::{to_snake_case, uncoded_variant_prefixes, variant_dispatch_prefix};

pub(crate) use host_langs::{
    DurationShape, csharp_error_bases_with_last_error_fields, csharp_last_error_getter_name, duration_shape,
    gen_csharp_error_types_with_interfaces, gen_csharp_family_interface_with_names,
    gen_java_error_types_with_interfaces, gen_java_family_interface_with_names, java_boxed_type, java_default_value,
    java_field_name, java_getter_name, shared_extra_methods, typeref_to_csharp_type, typeref_to_java_type,
};
pub use host_langs::{
    GoErrorMethodField, family_interface_type_name, gen_csharp_error_types, gen_csharp_error_types_with_errors,
    gen_csharp_family_interface, gen_go_error_struct, gen_go_error_types, gen_go_sentinel_errors, gen_java_error_types,
    gen_java_error_types_with_errors, gen_java_error_types_with_parent, gen_java_error_types_with_parent_and_errors,
    gen_java_family_interface, go_error_method_fields, go_error_sentinel_name,
};
pub(crate) use last_error_fields::jni_extra_error_methods;
pub use last_error_fields::{LastErrorField, LastErrorFieldKind, last_error_field_kind, last_error_fields};
pub(crate) use napi_wasm::gen_napi_error_dispatch_with_bridge_source;
pub use napi_wasm::{
    NAPI_ERROR_INFO_MARKER, NapiErrorProperty, gen_napi_error_class, gen_napi_error_converter, gen_napi_error_dispatch,
    gen_napi_error_types, gen_wasm_error_converter, gen_wasm_error_dispatch, gen_wasm_error_methods,
    napi_converter_fn_name, napi_error_properties, wasm_converter_fn_name,
};
pub use native::{
    gen_ffi_error_codes, gen_ffi_error_methods, gen_magnus_error_methods_struct, gen_php_error_converter,
    gen_php_error_converter_with_errors, gen_php_error_methods_impl, magnus_converter_fn_name,
    magnus_error_methods_registrations, php_converter_fn_name,
};
pub(crate) use pyo3::{PYO3_ERROR_DISPATCH, gen_pyo3_error_converter_with_host_source, gen_pyo3_error_dispatch};
pub use pyo3::{
    converter_fn_name, gen_pyo3_error_converter, gen_pyo3_error_methods_impl, gen_pyo3_error_registration,
    gen_pyo3_error_types, gen_pyo3_error_types_with_parent, gen_pyo3_shared_exception_setup, pyo3_class_attributes,
    pyo3_error_attribute_fields, pyo3_error_has_methods, pyo3_error_info_field_specs, pyo3_error_info_fn_name,
    pyo3_error_info_struct_name,
};
pub(crate) use python_names::{
    ReservedClassNames, reserve_class_names, reserve_php_class_names, reserve_python_class_names,
};
pub use rustler::{
    RustlerErrorReader, gen_rustler_error_converter, gen_rustler_error_support, rustler_converter_fn_name,
    rustler_error_module_name, rustler_error_readers, rustler_typed_errors,
};
pub(crate) use shared::error_variant_wildcard_pattern;
pub use shared::{acronym_aware_snake_phrase, python_exception_name, strip_thiserror_placeholders};

#[cfg(test)]
#[path = "error_gen/tests.rs"]
mod tests;
