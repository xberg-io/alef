pub(in crate::backends::rustler) mod args;
mod async_functions;
mod async_methods;
mod cfg_dedup;
mod default_deserialization;
pub(in crate::backends::rustler) mod shared;
pub(in crate::backends::rustler) mod sync_functions;
mod sync_methods;

pub(super) use async_functions::gen_nif_async_function;
pub(super) use async_methods::gen_nif_async_method;
pub(super) use cfg_dedup::regate_ungated_same_name_functions;
pub(super) use sync_functions::{SchedulerConfig, gen_nif_function};
pub(super) use sync_methods::gen_nif_method;
