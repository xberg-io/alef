use crate::support::{Workspace, cargo, fixture, run, scaffold, write};
use alef::backends::zig::ZigBackend;
use alef::core::backend::Backend;
use alef::core::config::Language;
use std::path::Path;
use std::process::Command;

const DRIVER: &str = r#"
const std = @import("std");
const sample_core = @import("sample_core");
const service_api = sample_core.service_api;
// The Zig package wraps no static constructor, so the builder comes from the C ABI.
extern fn sample_route_builder_new(path: [*:0]const u8) u64;

test "the service registers routes, reports a rejection and runs" {
    const Host = struct {
        fn handle(_: *anyopaque, request: [*:0]const u8) callconv(.c) [*:0]u8 {
            const text = std.mem.span(request);
            var parts = std.mem.splitScalar(u8, text, '"');
            _ = parts.next();
            _ = parts.next();
            _ = parts.next();
            const path = parts.next().?;
            const response = std.fmt.allocPrintSentinel(std.heap.c_allocator, "{{\"body\":\"{s}\"}}", .{path}, 0);
            return (response catch unreachable).ptr;
        }
        fn free(response: [*:0]u8) callconv(.c) void {
            std.heap.c_allocator.free(std.mem.span(response));
        }
    };
    var context: u8 = 0;
    var app = service_api.App.init();
    defer app.deinit();
    var builder = sample_core.RouteBuilder{ ._handle = sample_route_builder_new("/built") };
    defer builder.free();
    try std.testing.expectEqual(@as(c_int, 0), app.route(Host.handle, Host.free, &context, "/ok"));
    try std.testing.expectEqual(@as(c_int, 1), app.route(Host.handle, Host.free, &context, "no"));
    try std.testing.expectEqual(@as(c_int, 0), app.mount(Host.handle, Host.free, &context, &builder));
    try std.testing.expectEqual(@as(c_int, 0), app.run());
}
"#;

#[test]
#[ignore = "requires cached Cargo dependencies and zig"]
fn generated_zig_service_compiles_and_runs() {
    let workspace = Workspace::new("zig");
    let root = workspace.path();
    let (api, mut config) = fixture(root, "");
    let manifest = crate::ffi::generate(root, &api, &mut config);
    cargo(root, &manifest, &["build", "--quiet"]);
    scaffold(root, &api, &config, Language::Zig, "packages/zig");
    let mut files = ZigBackend.generate_bindings(&api, &config).expect("bindings");
    files.extend(ZigBackend.generate_service_api(&api, &config).expect("service API"));
    for file in files {
        write(root, &file.path, &file.content);
    }
    // `zig build test` runs the tests of this file only, not of the module root.
    write(root, Path::new("packages/zig/test/sample_core_test.zig"), DRIVER);
    let target =
        std::env::var_os("ALEF_SERVICE_API_TARGET_DIR").map_or_else(|| root.join("target"), std::path::PathBuf::from);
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
