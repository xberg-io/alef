//! #1618: a field serde fills when absent has a Zig default, whether or not the struct implements
//! `Default`.

use alef::core::backend::Backend;
use alef::core::config::{ResolvedCrateConfig, new_config::NewAlefConfig};

fn render(source: &str) -> String {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("lib.rs");
    std::fs::write(&path, source).unwrap();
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

/// Runs the one Zig test of `probe` against the bindings generated for `source`.
fn run_zig(source: &str, probe: &str) {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("bindings.zig"), render(source)).unwrap();
    std::fs::write(directory.path().join("probe.zig"), probe).unwrap();
    let output = std::process::Command::new("zig")
        .current_dir(directory.path())
        .args(["test", "probe.zig"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(String::from_utf8_lossy(&output.stderr).contains("All 1 tests passed."));
}

#[test]
fn should_parse_the_documents_serde_accepts_into_the_generated_zig_structs() {
    run_zig(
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
    );
}

/// `Owner` implements `Default` with other values, which serde never reads for these fields.
#[test]
fn should_default_a_field_whose_path_is_a_std_constructor_to_the_empty_value() {
    run_zig(
        r#"
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Owner {
    #[serde(default = "Vec::new")]
    pub tags: Vec<String>,
    #[serde(default = "String::new")]
    pub label: String,
    #[serde(default = "Default::default")]
    pub count: u32,
    #[serde(default = "bool::default")]
    pub enabled: bool,
}

impl Default for Owner {
    fn default() -> Self {
        Self { tags: vec!["a".to_string()], label: "x".to_string(), count: 4, enabled: true }
    }
}
"#,
        r#"
const std = @import("std");
const bindings = @import("bindings.zig");
test "std constructor paths" {
    const owner = try std.json.parseFromSlice(bindings.Owner, std.testing.allocator, "{}", .{});
    defer owner.deinit();
    try std.testing.expectEqual(@as(usize, 0), owner.value.tags.len);
    try std.testing.expectEqualStrings("", owner.value.label);
    try std.testing.expectEqual(@as(u32, 0), owner.value.count);
    try std.testing.expectEqual(false, owner.value.enabled);
}
"#,
    );
}

#[test]
fn should_default_an_enum_field_to_the_variant_its_path_function_returns() {
    run_zig(
        r#"
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    Slow,
    #[default]
    Fast,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub enum Level {
    Low,
    High,
}

impl Default for Level {
    fn default() -> Self {
        Self::High
    }
}

fn default_mode() -> Mode {
    Mode::default()
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Owner {
    #[serde(default = "default_mode")]
    pub called: Mode,
    #[serde(default = "Mode::default")]
    pub named: Mode,
}

impl Default for Owner {
    fn default() -> Self {
        Self { called: Mode::Slow, named: Mode::Slow }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Plain {
    #[serde(default = "Level::default")]
    pub manual: Level,
    #[serde(default = "default_mode")]
    pub called: Mode,
    #[serde(default = "Mode::default")]
    pub named: Mode,
}
"#,
        r#"
const std = @import("std");
const bindings = @import("bindings.zig");
test "enum paths" {
    const owner = try std.json.parseFromSlice(bindings.Owner, std.testing.allocator, "{}", .{});
    defer owner.deinit();
    try std.testing.expectEqual(bindings.Mode.fast, owner.value.called);
    try std.testing.expectEqual(bindings.Mode.fast, owner.value.named);
    const plain = try std.json.parseFromSlice(bindings.Plain, std.testing.allocator, "{}", .{});
    defer plain.deinit();
    try std.testing.expectEqual(bindings.Mode.fast, plain.value.called);
    try std.testing.expectEqual(bindings.Mode.fast, plain.value.named);
    try std.testing.expectEqual(bindings.Level.high, plain.value.manual);
}
"#,
    );
}

/// A newtype becomes its inner integer, whose zero is not what a hand-written `impl Default` returns.
#[test]
fn should_not_default_a_resolved_newtype_to_zero_unless_its_default_is_zero() {
    run_zig(
        r#"
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Timeout(pub u64);

impl Default for Timeout {
    fn default() -> Self {
        Self(30)
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Retries(pub u32);

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Named {
    #[serde(default = "Timeout::default")]
    pub timeout: Timeout,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Traited {
    #[serde(default = "Default::default")]
    pub timeout: Timeout,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Owned {
    #[serde(default = "Timeout::default")]
    pub named: Timeout,
    #[serde(default = "Default::default")]
    pub traited: Timeout,
}

impl Default for Owned {
    fn default() -> Self {
        Self { named: Timeout(1), traited: Timeout(1) }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Derived {
    #[serde(default = "Retries::default")]
    pub named: Retries,
    #[serde(default = "Default::default")]
    pub traited: Retries,
}
"#,
        r#"
const std = @import("std");
const bindings = @import("bindings.zig");
test "newtype defaults" {
    inline for (.{ bindings.Named, bindings.Traited, bindings.Owned }) |T| {
        try std.testing.expectError(error.MissingField, std.json.parseFromSlice(T, std.testing.allocator, "{}", .{}));
    }
    const derived = try std.json.parseFromSlice(bindings.Derived, std.testing.allocator, "{}", .{});
    defer derived.deinit();
    try std.testing.expectEqual(@as(u32, 0), derived.value.named);
    try std.testing.expectEqual(@as(u32, 0), derived.value.traited);
}
"#,
    );
}

#[test]
fn should_require_a_serde_default_newtype_field_whose_own_default_is_not_zero() {
    run_zig(
        r#"
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Timeout(pub u64);

impl Default for Timeout {
    fn default() -> Self {
        Self(30)
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Retries(pub u32);

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Plain {
    #[serde(default)]
    pub timeout: Timeout,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Bare {
    #[serde(default)]
    pub timeout: Timeout,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Contained {
    pub timeout: Timeout,
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Written {
    pub timeout: Timeout,
}

impl Default for Written {
    fn default() -> Self {
        Self { timeout: Timeout::default() }
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Zeroed {
    pub retries: Retries,
    #[serde(default)]
    pub again: Retries,
}
"#,
        r#"
const std = @import("std");
const bindings = @import("bindings.zig");
test "newtype serde defaults" {
    inline for (.{ bindings.Plain, bindings.Bare, bindings.Contained, bindings.Written }) |T| {
        try std.testing.expectError(error.MissingField, std.json.parseFromSlice(T, std.testing.allocator, "{}", .{}));
    }
    const zeroed = try std.json.parseFromSlice(bindings.Zeroed, std.testing.allocator, "{}", .{});
    defer zeroed.deinit();
    try std.testing.expectEqual(@as(u32, 0), zeroed.value.retries);
    try std.testing.expectEqual(@as(u32, 0), zeroed.value.again);
}
"#,
    );
}

/// xberg's `ImageExtractionConfig.svg`: a bare serde default on a struct is that struct's `Default`.
#[test]
fn should_default_a_struct_field_whose_zig_defaults_equal_its_rust_default() {
    run_zig(
        r#"
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SvgOptions {
    pub sanitize: bool,
    pub render_dpi: f32,
}

impl Default for SvgOptions {
    fn default() -> Self {
        Self { sanitize: true, render_dpi: 96.0 }
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Derived {
    pub svg: SvgOptions,
    pub label: Option<String>,
    pub count: u32,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ImageExtractionConfig {
    #[serde(default)]
    pub svg: SvgOptions,
    #[serde(default)]
    pub nested: Derived,
}

impl Default for ImageExtractionConfig {
    fn default() -> Self {
        Self { svg: SvgOptions::default(), nested: Derived::default() }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Plain {
    #[serde(default)]
    pub svg: SvgOptions,
}
"#,
        r#"
const std = @import("std");
const bindings = @import("bindings.zig");
test "struct defaults" {
    const config = try std.json.parseFromSlice(bindings.ImageExtractionConfig, std.testing.allocator, "{}", .{});
    defer config.deinit();
    try std.testing.expectEqual(true, config.value.svg.sanitize);
    try std.testing.expectEqual(@as(f32, 96.0), config.value.svg.render_dpi);
    try std.testing.expectEqual(true, config.value.nested.svg.sanitize);
    try std.testing.expect(config.value.nested.label == null);
    const plain = try std.json.parseFromSlice(bindings.Plain, std.testing.allocator, "{}", .{});
    defer plain.deinit();
    try std.testing.expectEqual(true, plain.value.svg.sanitize);
}
"#,
    );
}

/// `.{}` would give each of these another value than Rust's `Default`, or does not compile.
#[test]
fn should_require_a_struct_field_whose_zig_defaults_differ_from_its_rust_default() {
    run_zig(
        r#"
fn default_true() -> bool {
    true
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Renamed {
    #[serde(default)]
    pub label: String,
}

impl Default for Renamed {
    fn default() -> Self {
        Self { label: "x".to_string() }
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Derived {
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Required {
    pub name: String,
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Optional {
    pub limit: Option<u32>,
}

impl Default for Optional {
    fn default() -> Self {
        Self { limit: Some(4) }
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Outer {
    #[serde(default)]
    pub inner: Required,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Tuned {
    pub flag: bool,
}

impl Default for Tuned {
    fn default() -> Self {
        Self { flag: false }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Overridden {
    pub svg: Flags,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Flags {
    pub flag: bool,
}

impl Default for Overridden {
    fn default() -> Self {
        Self { svg: Flags { flag: true } }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct LabelledOwner {
    #[serde(default)]
    pub field: Renamed,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct SwitchedOwner {
    #[serde(default)]
    pub field: Derived,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct NamedOwner {
    #[serde(default)]
    pub field: Required,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct LimitedOwner {
    #[serde(default)]
    pub field: Optional,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct NestedOwner {
    #[serde(default)]
    pub field: Outer,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ToggledOwner {
    #[serde(default)]
    pub field: Tuned,
}
"#,
        r#"
const std = @import("std");
const bindings = @import("bindings.zig");
test "required structs" {
    inline for (.{ bindings.LabelledOwner, bindings.SwitchedOwner, bindings.NamedOwner, bindings.LimitedOwner, bindings.NestedOwner, bindings.ToggledOwner, bindings.Overridden }) |T| {
        try std.testing.expectError(error.MissingField, std.json.parseFromSlice(T, std.testing.allocator, "{}", .{}));
    }
}
"#,
    );
}

/// `Some(Default::default())` folds like `Default::default()`, which is `None` in an optional field.
#[test]
fn should_require_a_struct_whose_default_fills_an_optional_member() {
    run_zig(
        r#"
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Numbered {
    pub limit: Option<u32>,
}

impl Default for Numbered {
    fn default() -> Self {
        Self { limit: Some(Default::default()) }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Listed {
    pub tags: Option<Vec<String>>,
}

impl Default for Listed {
    fn default() -> Self {
        Self { tags: Some(Vec::new()) }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Absent {
    pub tags: Option<Vec<String>>,
}

impl Default for Absent {
    fn default() -> Self {
        Self { tags: None }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Owner {
    #[serde(default)]
    pub numbered: Numbered,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Other {
    #[serde(default)]
    pub listed: Listed,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Kept {
    #[serde(default)]
    pub absent: Absent,
}
"#,
        r#"
const std = @import("std");
const bindings = @import("bindings.zig");
test "optional members" {
    inline for (.{ bindings.Owner, bindings.Other }) |T| {
        try std.testing.expectError(error.MissingField, std.json.parseFromSlice(T, std.testing.allocator, "{}", .{}));
    }
    const kept = try std.json.parseFromSlice(bindings.Kept, std.testing.allocator, "{}", .{});
    defer kept.deinit();
    try std.testing.expect(kept.value.absent.tags == null);
}
"#,
    );
}

/// Zig leaves a skipped or private member out, so serde fills it without asking the parent's `Default`.
#[test]
fn should_require_a_struct_whose_unbound_member_is_not_filled_as_its_default_fills_it() {
    run_zig(
        r#"
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Skipped {
    #[serde(default)]
    pub flag: bool,
    #[doc(hidden)]
    #[serde(default)]
    pub hidden: u32,
}

impl Default for Skipped {
    fn default() -> Self {
        Self { flag: false, hidden: 5 }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Private {
    #[serde(default)]
    pub flag: bool,
    #[serde(default)]
    secret: u32,
}

impl Default for Private {
    fn default() -> Self {
        Self { flag: false, secret: 5 }
    }
}

fn seven() -> u32 {
    7
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Pathed {
    #[serde(default)]
    pub flag: bool,
    #[doc(hidden)]
    #[serde(default = "seven")]
    pub hidden: u32,
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Contained {
    pub flag: bool,
    #[doc(hidden)]
    pub hidden: u32,
    secret: u32,
}

impl Default for Contained {
    fn default() -> Self {
        Self { flag: true, hidden: 5, secret: 5 }
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Zeroed {
    #[serde(default)]
    pub flag: bool,
    #[doc(hidden)]
    #[serde(default)]
    pub hidden: u32,
    #[serde(default)]
    secret: u32,
}

fn some_number() -> Option<u32> {
    Some(0)
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Number {
    #[serde(default)]
    pub flag: bool,
    #[doc(hidden)]
    #[serde(default = "some_number")]
    pub hidden: Option<u32>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct NumberOwner {
    #[serde(default)]
    pub field: Number,
}

fn some_switch() -> Option<bool> {
    Some(false)
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Switch {
    #[serde(default)]
    pub flag: bool,
    #[doc(hidden)]
    #[serde(default = "some_switch")]
    pub hidden: Option<bool>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct SwitchOwner {
    #[serde(default)]
    pub field: Switch,
}

fn some_text() -> Option<String> {
    Some(String::new())
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Text {
    #[serde(default)]
    pub flag: bool,
    #[doc(hidden)]
    #[serde(default = "some_text")]
    pub hidden: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct TextOwner {
    #[serde(default)]
    pub field: Text,
}

fn some_fallback() -> Option<u32> {
    Some(Default::default())
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Fallback {
    #[serde(default)]
    pub flag: bool,
    #[doc(hidden)]
    #[serde(default = "some_fallback")]
    pub hidden: Option<u32>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct FallbackOwner {
    #[serde(default)]
    pub field: Fallback,
}

fn no_number() -> Option<u32> {
    None
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Unset {
    #[serde(default)]
    pub flag: bool,
    #[doc(hidden)]
    #[serde(default = "no_number")]
    pub hidden: Option<u32>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct First {
    #[serde(default)]
    pub field: Skipped,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Second {
    #[serde(default)]
    pub field: Private,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Third {
    #[serde(default)]
    pub field: Pathed,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Kept {
    #[serde(default)]
    pub contained: Contained,
    #[serde(default)]
    pub zeroed: Zeroed,
    #[serde(default)]
    pub unset: Unset,
}
"#,
        r#"
const std = @import("std");
const bindings = @import("bindings.zig");
test "unbound members" {
    inline for (.{
        bindings.First,       bindings.Second,      bindings.Third,         bindings.NumberOwner,
        bindings.SwitchOwner, bindings.TextOwner,   bindings.FallbackOwner,
    }) |T| {
        try std.testing.expectError(error.MissingField, std.json.parseFromSlice(T, std.testing.allocator, "{}", .{}));
    }
    const kept = try std.json.parseFromSlice(bindings.Kept, std.testing.allocator, "{}", .{});
    defer kept.deinit();
    try std.testing.expectEqual(true, kept.value.contained.flag);
    try std.testing.expectEqual(false, kept.value.zeroed.flag);
    try std.testing.expectEqual(false, kept.value.unset.flag);
}
"#,
    );
}
