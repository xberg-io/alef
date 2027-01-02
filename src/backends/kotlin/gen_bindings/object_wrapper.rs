//! `object {Crate}` namespace, bridge calls, and Kotlin type/enum/error code emission.
//!
//! This module is split by generation concern while preserving the original
//! `object_wrapper::*` API used by sibling Kotlin modules.

mod dto;
mod enums;
mod errors;
mod methods;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_defaults;
#[cfg(test)]
mod tests_unions;
mod types;

// Coverage for the `&mut` DTO write-back fix (issue #380) lives in its own module.
#[cfg(test)]
mod mut_writeback_tests;

// Task #558's optional-enum-default security fix has its own module.
#[cfg(test)]
mod optional_enum_default_tests;

// The named-`#[serde(default = "path")]` deferral coverage has its own module.
#[cfg(test)]
mod named_serde_default_tests;

pub(crate) use dto::emit_type_with_imports;
pub(crate) use enums::{emit_enum, enum_uses_declarative_polymorphism};
pub(crate) use errors::{
    NativeThrow, emit_error_class, emit_error_factory, emit_error_type_with_imports, error_factory_name,
    interpolate_error_message_template,
};
pub(crate) use methods::{emit_function, format_param_with_imports};
pub(crate) use types::{default_constructible_type_names, kotlin_field_default, kotlin_type_with_string_imports};

#[cfg(test)]
mod value_method_getter_tests;
