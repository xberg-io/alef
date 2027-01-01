//! A Zig service passes an optional bool as `?bool`, and `null` reaches core as `None`.
#![cfg(unix)]

use alef::backends::ffi::FfiBackend;
use alef::backends::zig::ZigBackend;
use alef::core::backend::Backend;
use alef::core::config::Language;
use std::path::{Path, PathBuf};
use std::process::Command;

#[allow(dead_code)]
#[path = "service_api_native/support.rs"]
mod support;

use support::{Workspace, cargo, fixture_from, run, scaffold, standalone, write};

const CORE: &str = r#"
use serde::{Deserialize, Serialize};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Request {
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Response {
    pub body: String,
}

#[derive(Debug)]
pub struct RouteError(pub String);

impl std::fmt::Display for RouteError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for RouteError {}

pub trait Handler: Send + Sync {
    fn call(
        &self,
        request: Request,
    ) -> Pin<Box<dyn Future<Output = Result<Response, Box<dyn std::error::Error + Send + Sync>>> + Send + '_>>;
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum Method {
    Get,
    Post,
}

#[derive(Clone)]
pub struct RouteBuilder {
    method: Method,
    secure: Option<bool>,
}

impl RouteBuilder {
    pub fn new(method: Method, secure: Option<bool>) -> Self {
        Self { method, secure }
    }
}

#[derive(Default)]
pub struct App {
    log: Vec<String>,
}

impl App {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn route(&mut self, builder: RouteBuilder, handler: Arc<dyn Handler>) -> Result<(), RouteError> {
        let _ = handler;
        self.log.push(format!("route {:?} {:?}", builder.method, builder.secure));
        Ok(())
    }

    pub fn mount(&mut self, cached: Option<bool>, strict: bool, handler: Arc<dyn Handler>) -> Result<(), RouteError> {
        let _ = handler;
        self.log.push(format!("mount {cached:?} {strict}"));
        Ok(())
    }

    pub fn serve(self, expected: String, verbose: Option<bool>) -> Result<(), RouteError> {
        let mut log = self.log;
        log.push(format!("serve {verbose:?}"));
        let actual = log.join("; ");
        if actual == expected {
            Ok(())
        } else {
            Err(RouteError(actual))
        }
    }
}
"#;

const CONFIGURATION: &str = r#"
[workspace]
languages = ["ffi", "zig"]

[[crates]]
name = "sample-core"
sources = ["crates/sample-core/src/lib.rs"]
version_from = "crates/sample-core/Cargo.toml"

[crates.package_metadata]
authors = ["Sample Author"]
license = "MIT"

[crates.ffi]
prefix = "sample"
lib_name = "sample_core_ffi"

[[crates.services]]
owner_type = "App"
constructor = "new"
[[crates.services.registrations]]
method = "route"
callback_param = "handler"
callback_bound = "Handler"
callback_contract = "Handler"
[[crates.services.registrations.variants]]
name = "get"
fixed = { method = "Get" }
[[crates.services.registrations]]
method = "mount"
callback_param = "handler"
callback_bound = "Handler"
callback_contract = "Handler"
[[crates.services.entrypoints]]
method = "serve"
kind = "run"

[[crates.handler_contracts]]
trait_name = "Handler"
dispatch_method = "call"
wire_request_type = "Request"
wire_response_type = "Response"
"#;

const DRIVER: &str = r#"
const std = @import("std");
const service_api = @import("sample_core").service_api;

test "optional bools reach core, absent ones as None" {
    const Host = struct {
        fn handle(_: *anyopaque, _: [*:0]const u8) callconv(.c) [*:0]u8 {
            unreachable;
        }
        fn free(_: [*:0]u8) callconv(.c) void {}
    };
    var context: u8 = 0;
    var app = service_api.App.init();
    defer app.deinit();
    try std.testing.expectEqual(@as(c_int, 0), app.get(Host.handle, Host.free, &context, null));
    try std.testing.expectEqual(@as(c_int, 0), app.get(Host.handle, Host.free, &context, false));
    try std.testing.expectEqual(@as(c_int, 0), app.mount(Host.handle, Host.free, &context, null, true));
    try std.testing.expectEqual(@as(c_int, 0), app.mount(Host.handle, Host.free, &context, true, false));
    try std.testing.expectEqual(@as(c_int, 0), app.serve(
        "route Get None; route Get Some(false); mount None true; mount Some(true) false; serve None",
        null,
    ));
}
"#;

#[test]
fn zig_service_optional_bools_compile_and_reach_core() {
    let workspace = Workspace::new("optional-zig");
    let root = workspace.path();
    let (api, mut config) = fixture_from(root, CORE, CONFIGURATION);
    config
        .output_paths
        .insert("ffi".into(), "crates/sample-core-ffi/src".into());
    scaffold(root, &api, &config, Language::Ffi, "crates/sample-core-ffi");
    let mut files = FfiBackend.generate_bindings(&api, &config).expect("bindings");
    files.extend(FfiBackend.generate_service_api(&api, &config).expect("service API"));
    for file in files {
        write(root, &file.path, &file.content);
    }
    let manifest = standalone(root, "crates/sample-core-ffi");
    cargo(root, &manifest, &["build", "--quiet"]);

    scaffold(root, &api, &config, Language::Zig, "packages/zig");
    let mut files = ZigBackend.generate_bindings(&api, &config).expect("Zig bindings");
    files.extend(ZigBackend.generate_service_api(&api, &config).expect("Zig service API"));
    for file in files {
        write(root, &file.path, &file.content);
    }
    // `zig build test` runs the tests of this file only, not of the module root.
    write(root, Path::new("packages/zig/test/sample_core_test.zig"), DRIVER);
    let target = std::env::var_os("ALEF_SERVICE_API_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from);
    run(Command::new("zig")
        .args(["build", "test"])
        .arg(format!("-Dffi_path={}", target.join("debug").display()))
        .arg(format!(
            "-Dffi_include_path={}",
            root.join("crates/sample-core-ffi/include").display()
        ))
        .current_dir(root.join("packages/zig"))
        .env("DYLD_LIBRARY_PATH", target.join("debug"))
        .env("LD_LIBRARY_PATH", target.join("debug")));
}
