mod fields;
mod private_fields;
mod render;
mod wrappers;

pub use fields::{field_conversion_to_core, field_conversion_to_core_cfg};
pub(crate) use render::select_constructor;
pub use render::{
    can_generate_ref_conversion, gen_from_binding_ref_to_core_cfg, gen_from_binding_to_core,
    gen_from_binding_to_core_cfg, gen_from_lifetime_type_constructor,
};
pub use wrappers::apply_core_wrapper_to_core;
pub(crate) use wrappers::wrap_self_field_in_arc;

#[cfg(test)]
mod builder_field_tests;
#[cfg(test)]
mod field_default_tests;
#[cfg(test)]
mod legacy_newtype_tests;
#[cfg(test)]
mod tests;
