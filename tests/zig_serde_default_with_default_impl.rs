//! #1618: a field serde fills when absent has a Zig default, whether or not the struct implements
//! `Default`.

use alef::core::backend::Backend;
use alef::core::config::{ResolvedCrateConfig, new_config::NewAlefConfig};

fn render() -> String {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("lib.rs");
    std::fs::write(
        &path,
        r#"
fn default_true() -> bool {
    true
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Manual {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub tables: bool,
    #[serde(default)]
    pub label: String,
    pub name: String,
}

impl Default for Manual {
    fn default() -> Self {
        Self { enabled: false, tables: true, label: "x".to_string(), name: "n".to_string() }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Container {
    pub depth: u32,
    pub label: String,
}

impl Default for Container {
    fn default() -> Self {
        Self { depth: 3, label: "deep".to_string() }
    }
}
"#,
    )
    .unwrap();
    let surface = alef::extract::extractor::extract(&[&path], "fixture", "1.0.0", None).unwrap();
    let raw: NewAlefConfig =
        toml::from_str("[workspace]\nlanguages = ['zig']\n[[crates]]\nname = 'fixture'\nsources = ['src/lib.rs']\n")
            .unwrap();
    let config: ResolvedCrateConfig = raw.resolve().unwrap().remove(0);
    alef::backends::zig::ZigBackend
        .generate_bindings(&surface, &config)
        .unwrap()
        .into_iter()
        .map(|file| file.content)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn should_parse_the_documents_serde_accepts_into_the_generated_zig_structs() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("bindings.zig"), render()).unwrap();
    std::fs::write(
        directory.path().join("probe.zig"),
        r#"
const std = @import("std");
const bindings = @import("bindings.zig");
test "omitted fields" {
    const allocator = std.testing.allocator;
    const manual = try std.json.parseFromSlice(bindings.Manual, allocator, "{\"name\":\"a\"}", .{});
    defer manual.deinit();
    try std.testing.expectEqual(false, manual.value.enabled);
    try std.testing.expectEqual(true, manual.value.tables);
    // A bare field default is the field type's, not the struct's `Default`.
    try std.testing.expectEqualStrings("", manual.value.label);
    try std.testing.expectError(error.MissingField, std.json.parseFromSlice(bindings.Manual, allocator, "{}", .{}));

    const container = try std.json.parseFromSlice(bindings.Container, allocator, "{}", .{});
    defer container.deinit();
    try std.testing.expectEqual(@as(u32, 3), container.value.depth);
    try std.testing.expectEqualStrings("deep", container.value.label);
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
