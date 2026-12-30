use alef::core::backend::Backend;
use alef::core::config::{ResolvedCrateConfig, new_config::NewAlefConfig};
use alef::core::ir::ApiSurface;

fn surface() -> ApiSurface {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("lib.rs");
    std::fs::write(
        &path,
        r#"
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Options {
    #[serde(default)]
    pub flags: std::collections::HashMap<String, bool>,
    pub required_flags: std::collections::HashMap<String, bool>,
}
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Plain {
    #[serde(default)]
    pub flags: std::collections::HashMap<String, bool>,
}
#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Container {
    pub flags: std::collections::BTreeMap<String, u32>,
}
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Source {
    Tagged {
        name: String,
        #[serde(default)]
        flags: std::collections::HashMap<String, bool>,
    },
}
"#,
    )
    .unwrap();
    alef::extract::extractor::extract(&[&path], "fixture", "1.0.0", None).unwrap()
}

fn render(surface: &ApiSurface) -> String {
    let raw: NewAlefConfig =
        toml::from_str("[workspace]\nlanguages = ['zig']\n[[crates]]\nname = 'fixture'\nsources = ['src/lib.rs']\n")
            .unwrap();
    let config: ResolvedCrateConfig = raw.resolve().unwrap().remove(0);
    alef::backends::zig::ZigBackend
        .generate_bindings(surface, &config)
        .unwrap()
        .into_iter()
        .map(|file| file.content)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn should_default_only_maps_that_serde_fills_when_absent() {
    let generated = render(&surface());
    assert_eq!(
        generated.matches("flags: std.json.ArrayHashMap(bool) = .{},").count(),
        3,
        "{generated}"
    );
    assert!(
        generated.contains("flags: std.json.ArrayHashMap(u32) = .{},"),
        "{generated}"
    );
    assert!(
        generated.contains("required_flags: std.json.ArrayHashMap(bool),"),
        "{generated}"
    );
}

#[test]
fn should_construct_decode_and_encode_map_fields_in_generated_zig() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("bindings.zig"), render(&surface())).unwrap();
    std::fs::write(
        directory.path().join("probe.zig"),
        r#"
const std = @import("std");
const bindings = @import("bindings.zig");
test "omitted and explicit maps" {
    const allocator = std.testing.allocator;
    const omitted = bindings.Options{ .required_flags = .{} };
    try std.testing.expectEqual(@as(usize, 0), omitted.flags.map.count());

    var explicit = bindings.Options{ .required_flags = .{} };
    defer explicit.flags.deinit(allocator);
    try explicit.flags.map.put(allocator, "ocr", true);
    const encoded = try std.fmt.allocPrint(allocator, "{f}", .{std.json.fmt(explicit, .{})});
    defer allocator.free(encoded);
    try std.testing.expectEqualStrings("{\"flags\":{\"ocr\":true},\"required_flags\":{}}", encoded);

    const decoded = try std.json.parseFromSlice(bindings.Options, allocator, encoded, .{});
    defer decoded.deinit();
    try std.testing.expectEqual(true, decoded.value.flags.map.get("ocr").?);

    const absent = try std.json.parseFromSlice(bindings.Options, allocator, "{\"required_flags\":{}}", .{});
    defer absent.deinit();
    try std.testing.expectEqual(@as(usize, 0), absent.value.flags.map.count());

    try std.testing.expectError(error.MissingField, std.json.parseFromSlice(bindings.Options, allocator, "{}", .{}));

    const container = try std.json.parseFromSlice(bindings.Container, allocator, "{}", .{});
    defer container.deinit();
    try std.testing.expectEqual(@as(usize, 0), container.value.flags.map.count());
}
"#,
    )
    .unwrap();
    let output = std::process::Command::new("zig")
        .current_dir(directory.path())
        .args(["test", "probe.zig"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(String::from_utf8_lossy(&output.stderr).contains("All 1 tests passed."));
}
