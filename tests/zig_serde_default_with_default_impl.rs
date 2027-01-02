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

fn computed() -> u32 {
    let base = 2;
    base * 2
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Disagreeing {
    #[serde(default = "default_true")]
    pub tables: bool,
    #[serde(default = "computed")]
    pub width: u32,
}

impl Default for Disagreeing {
    fn default() -> Self {
        Self { tables: false, width: 9 }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Based {
    pub named: u32,
    pub rest: u32,
}

impl Based {
    fn base() -> Self {
        let seven = 7;
        Self { named: seven, rest: seven }
    }
}

impl Default for Based {
    fn default() -> Self {
        Self { named: 1, ..Self::base() }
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

    // serde reads the path function, whatever `Default` says.
    const disagreeing = try std.json.parseFromSlice(bindings.Disagreeing, allocator, "{\"width\":1}", .{});
    defer disagreeing.deinit();
    try std.testing.expectEqual(true, disagreeing.value.tables);
    // A path function alef cannot read, and a field left to `..base`, have no Zig default.
    try std.testing.expectError(error.MissingField, std.json.parseFromSlice(bindings.Disagreeing, allocator, "{}", .{}));
    try std.testing.expectError(error.MissingField, std.json.parseFromSlice(bindings.Based, allocator, "{}", .{}));
    const based = try std.json.parseFromSlice(bindings.Based, allocator, "{\"rest\":5}", .{});
    defer based.deinit();
    try std.testing.expectEqual(@as(u32, 1), based.value.named);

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
