//! Compile, and where possible drive, the service API each backend generates for one fixture crate.

#[path = "service_api_native/ffi.rs"]
mod ffi;
#[path = "service_api_native/support.rs"]
mod support;
