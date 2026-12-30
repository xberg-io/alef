//! Compile, and where possible drive, the service API each backend generates for one fixture crate.

#[path = "service_api_native/dart.rs"]
mod dart;
#[path = "service_api_native/ffi.rs"]
mod ffi;
#[path = "service_api_native/php.rs"]
mod php;
#[path = "service_api_native/support.rs"]
mod support;
#[path = "service_api_native/swift.rs"]
mod swift;
#[path = "service_api_native/zig.rs"]
mod zig;
