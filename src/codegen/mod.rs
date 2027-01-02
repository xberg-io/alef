//! Shared code generation utilities for all language backends.
//! Provides struct/enum/function generators, type mapping, and conversion helpers.

pub(crate) mod template_env;

pub(crate) mod binding_projection;
pub(crate) mod borrow_shapes;
pub mod builder;
pub mod c_consumer;
pub mod cfg;
pub(crate) mod cfg_variants;
pub(crate) mod checked_int;
pub mod component;
pub mod component_go;
pub mod component_host;
pub mod component_producer;
pub mod component_proxy;
pub mod config_gen;
pub mod conversions;
pub mod coordinates;
pub(crate) mod core_cancellation;
pub mod crate_attributes;
pub mod defaults;
pub mod doc_emission;
pub mod enum_variant_size;
pub mod error_gen;
pub mod field_init;
pub mod fn_dedup;
pub mod foreign_cfg_variants;
pub mod generators;
pub(crate) mod handle_locks;
pub mod identifier_grammar;
pub mod java_literal;
pub mod json_wire_types;
pub mod keywords;
pub(crate) mod mandatory_features;
pub mod mut_writeback;
pub mod naming;
pub mod private_accessors;
pub(crate) mod serde_default;
pub mod serde_enum_repr;
pub(crate) mod shadowed_params;
pub mod shared;
pub mod skipped_fields;
pub(crate) mod str_slices;
pub mod type_mapper;
pub(crate) mod visitor_accessor;
pub(crate) mod visitor_context;
pub(crate) mod visitor_context_abi;
#[cfg(test)]
mod visitor_context_scope_tests;
pub(crate) mod visitor_result;
pub(crate) mod worker_offload;
pub(crate) mod wrapper_samples;

/// `alef_block_on`, emitted next to the shared runtime of a backend whose exports block a host thread.
pub(crate) fn wide_stack_block_on_helper() -> String {
    template_env::render("generators/wide_stack_block_on.rs.jinja", minijinja::Value::default())
}

#[cfg(test)]
mod duration_wire_cross_backend_tests;
pub(crate) mod secret_errors;
#[cfg(test)]
mod secret_errors_cross_backend_tests;
#[cfg(test)]
mod serde_enum_wire_cross_backend_tests;
#[cfg(test)]
mod untagged_enum_wire_cross_backend_tests;
#[cfg(test)]
mod wasm_flattened_enum_camel_recase_lockstep_tests;
