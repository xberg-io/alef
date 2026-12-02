//! Tests for [`super::compare`] -- the structural fallback `alef verify` uses when a generated
//! file cannot be byte-compared (alef#989).

use super::*;
use std::path::Path;

fn swift_ext(disk: &str, fresh: &str) -> Option<StructuralDrift> {
    compare(
        Path::new("packages/swift/Sources/RustBridge/liter-llm-swift.swift"),
        disk,
        fresh,
    )
}

fn zig(disk: &str, fresh: &str) -> Option<StructuralDrift> {
    compare(Path::new("packages/zig/src/liter_llm.zig"), disk, fresh)
}

const SWIFT_FRESH: &str = r#"import RustBridgeC

extension AssistantMessageRef {
    public func thoughtSignatures() -> RustString {
        RustString(ptr: __swift_bridge__$AssistantMessage$thought_signatures(ptr))
    }

    public func text() -> RustString {
        RustString(ptr: __swift_bridge__$AssistantMessage$text(ptr))
    }
}

public struct AssistantMessage {
    public let role: String
    public var content: RustString
}
"#;

#[test]
fn swift_member_missing_from_a_fresh_render_is_reported() {
    let disk = SWIFT_FRESH.replace(
        "    public func thoughtSignatures() -> RustString {\n        RustString(ptr: __swift_bridge__$AssistantMessage$thought_signatures(ptr))\n    }\n\n",
        "",
    );

    let drift = swift_ext(&disk, SWIFT_FRESH).expect("the file exposes a comparable Swift surface");

    assert_eq!(drift.only_on_disk, Vec::<String>::new());
    assert_eq!(
        drift.only_in_render,
        vec!["AssistantMessageRef.functhoughtSignatures()->RustString".to_owned()],
        "the fresh render must name the member disk lost: {drift:?}"
    );
    assert!(
        drift.describe().contains("thoughtSignatures"),
        "the finding must name the missing member: {}",
        drift.describe()
    );
}

#[test]
fn swift_formatting_only_differences_compare_equal() {
    let reformatted = r#"import RustBridgeC
extension AssistantMessageRef
{
  public func thoughtSignatures(
  ) -> RustString {
    RustString(ptr: __swift_bridge__$AssistantMessage$thought_signatures(ptr))
  }

  public func text() -> RustString { RustString(ptr: __swift_bridge__$AssistantMessage$text(ptr)) }
}
public struct AssistantMessage
{
  public let role: String
  public var content: RustString
}
"#;

    let drift = swift_ext(reformatted, SWIFT_FRESH).expect("a Swift surface exists on both sides");
    assert!(
        drift.is_empty(),
        "whitespace, line breaks and brace placement are formatting, not public-surface drift: {drift:?}"
    );
}

#[test]
fn swift_property_type_change_is_reported() {
    let disk = SWIFT_FRESH.replace("public var content: RustString", "public var content: String");
    let drift = swift_ext(&disk, SWIFT_FRESH).expect("a Swift surface exists on both sides");

    assert_eq!(
        drift.only_on_disk,
        vec!["AssistantMessage.varcontent:String".to_owned()],
        "a member that changes shape must be reported: {drift:?}"
    );
    assert_eq!(
        drift.only_in_render,
        vec!["AssistantMessage.varcontent:RustString".to_owned()]
    );
}

const ZIG_FRESH: &str = r#"const std = @import("std");

pub const Client = struct {
    ptr: *anyopaque,

    pub fn text(self: Client) []const u8 {
        return "text";
    }

    pub fn thoughtSignatures(self: Client) []const u8 {
        return "signatures";
    }
};

pub fn assistantMessageTextFromJson(json: []const u8) ![]const u8 {
    return json;
}

pub const Error = error{Invalid};
"#;

#[test]
fn zig_member_missing_from_a_fresh_render_is_reported() {
    let start = ZIG_FRESH.find("    pub fn thoughtSignatures").expect("fixture member");
    let end = ZIG_FRESH[start..].find("\n    }\n").expect("fixture member close") + start + "\n    }\n".len();
    let disk = format!("{}{}", &ZIG_FRESH[..start], &ZIG_FRESH[end..]);

    let drift = zig(&disk, ZIG_FRESH).expect("the file exposes a comparable Zig surface");

    assert_eq!(drift.only_on_disk, Vec::<String>::new());
    assert_eq!(
        drift.only_in_render,
        vec!["Client.fnthoughtSignatures(self:Client)[]constu8".to_owned()],
        "the fresh render must name the member disk lost: {drift:?}"
    );
    assert!(
        drift.describe().contains("thoughtSignatures"),
        "the finding must name the missing member: {}",
        drift.describe()
    );
}

#[test]
fn zig_formatting_only_differences_compare_equal() {
    let reformatted = r#"const std = @import("std");
pub const Client = struct
{
    ptr: *anyopaque,
    pub fn text(
        self: Client,
    ) []const u8 { return "text"; }
    pub fn thoughtSignatures(self: Client) []const u8
    { return "signatures"; }
};
pub fn assistantMessageTextFromJson(
    json: []const u8,
) ![]const u8 { return json; }
pub const Error = error{Invalid};
"#;

    let drift = zig(reformatted, ZIG_FRESH).expect("a Zig surface exists on both sides");
    assert!(
        drift.is_empty(),
        "zig fmt changes layout, not the public surface: {drift:?}"
    );
}

#[test]
fn a_file_that_loses_every_declaration_is_drift_not_an_absence_of_surface() {
    let drift = zig("const std = @import(\"std\");\n", ZIG_FRESH).expect("the fresh render has a surface");

    assert_eq!(drift.only_on_disk, Vec::<String>::new());
    assert!(
        drift
            .only_in_render
            .iter()
            .any(|declaration| declaration.contains("thoughtSignatures")),
        "deleting the whole body must report every fresh declaration as missing: {drift:?}"
    );
}

#[test]
fn an_unsupported_extension_has_no_structural_surface() {
    assert_eq!(
        compare(Path::new("packages/python/liter_llm/__init__.py"), "x = 1\n", "x = 2\n"),
        None
    );
}

#[test]
fn two_files_with_no_public_declarations_are_unchecked() {
    assert_eq!(swift_ext("import Foundation\n", "import Foundation\n"), None);
    assert_eq!(
        zig("const std = @import(\"std\");\n", "const std = @import(\"std\");\n"),
        None
    );
}

#[test]
fn overloads_keep_their_multiplicity() {
    let fresh = "public struct X { public func f(a: Int) {} public func f(a: Int) {} }\n";
    let disk = "public struct X { public func f(a: Int) {} }\n";
    let drift = swift_ext(disk, fresh).expect("a Swift surface exists on both sides");

    assert_eq!(drift.only_in_render.len(), 1);
    assert_eq!(drift.only_in_render[0], "X.funcf(a:Int)");
}

#[test]
fn swift_member_moved_between_types_is_reported() {
    let fresh = "public struct A { public func f() {} }\npublic struct B {}\n";
    let disk = "public struct A {}\npublic struct B { public func f() {} }\n";
    let drift = swift_ext(disk, fresh).expect("a Swift surface exists on both sides");

    assert_eq!(drift.only_on_disk, vec!["B.funcf()".to_owned()]);
    assert_eq!(drift.only_in_render, vec!["A.funcf()".to_owned()]);
}

#[test]
fn swift_extension_member_moved_between_types_is_reported() {
    let fresh = "extension A { public func f() {} }\nextension B {}\n";
    let disk = "extension A {}\nextension B { public func f() {} }\n";
    let drift = swift_ext(disk, fresh).expect("a Swift surface exists on both sides");

    assert_eq!(drift.only_on_disk, vec!["B.funcf()".to_owned()]);
    assert_eq!(drift.only_in_render, vec!["A.funcf()".to_owned()]);
}

#[test]
fn swift_static_and_mutating_modifiers_are_part_of_the_key() {
    let fresh = "public struct A { public static func f() {} public mutating func g() {} }\n";
    let disk = "public struct A { public func f() {} public nonmutating func g() {} }\n";
    let drift = swift_ext(disk, fresh).expect("a Swift surface exists on both sides");

    assert_eq!(
        drift.only_on_disk,
        vec!["A.funcf()".to_owned(), "A.nonmutatingfuncg()".to_owned()]
    );
    assert_eq!(
        drift.only_in_render,
        vec!["A.mutatingfuncg()".to_owned(), "A.staticfuncf()".to_owned()]
    );
}

#[test]
fn zig_member_moved_between_types_is_reported() {
    let fresh = "pub const A = struct { pub fn f() void {} };\npub const B = struct {};\n";
    let disk = "pub const A = struct {};\npub const B = struct { pub fn f() void {} };\n";
    let drift = zig(disk, fresh).expect("a Zig surface exists on both sides");

    assert_eq!(drift.only_on_disk, vec!["B.fnf()void".to_owned()]);
    assert_eq!(drift.only_in_render, vec!["A.fnf()void".to_owned()]);
}

#[test]
fn zig_inline_modifier_is_part_of_the_key() {
    let fresh = "pub const A = struct { pub inline fn f() void {} };\n";
    let disk = "pub const A = struct { pub fn f() void {} };\n";
    let drift = zig(disk, fresh).expect("a Zig surface exists on both sides");

    assert_eq!(drift.only_on_disk, vec!["A.fnf()void".to_owned()]);
    assert_eq!(drift.only_in_render, vec!["A.inlinefnf()void".to_owned()]);
}

#[test]
fn zig_public_field_type_change_is_reported() {
    let fresh = "pub const Client = struct { ptr: *anyopaque };\n";
    let disk = "pub const Client = struct { ptr: usize };\n";
    let drift = zig(disk, fresh).expect("a Zig surface exists on both sides");

    assert_eq!(
        drift.only_on_disk,
        vec!["field:Client.ptr:usize".to_owned()],
        "a field type change must be drift: {drift:?}"
    );
    assert_eq!(drift.only_in_render, vec!["field:Client.ptr:*anyopaque".to_owned()]);
}

#[test]
fn zig_error_set_member_change_is_reported() {
    let fresh = "pub const Error = error{Invalid};\n";
    let disk = "pub const Error = error{Other};\n";
    let drift = zig(disk, fresh).expect("a Zig surface exists on both sides");

    assert_eq!(drift.only_on_disk, vec!["error:Error.Other".to_owned()]);
    assert_eq!(drift.only_in_render, vec!["error:Error.Invalid".to_owned()]);
}

#[test]
fn zig_nested_public_type_field_change_is_reported() {
    let fresh = "pub const Outer = struct { pub const Inner = struct { value: u32 } };\n";
    let disk = "pub const Outer = struct { pub const Inner = struct { value: usize } };\n";
    let drift = zig(disk, fresh).expect("a Zig surface exists on both sides");

    assert_eq!(drift.only_on_disk, vec!["field:Outer.Inner.value:usize".to_owned()]);
    assert_eq!(drift.only_in_render, vec!["field:Outer.Inner.value:u32".to_owned()]);
}

#[test]
fn zig_initializer_split_across_lines_compares_equal() {
    let fresh = "pub const Client = struct { ptr: *anyopaque };\n";
    let disk = "pub const Client =\n    struct {\n        ptr: *anyopaque,\n    };\n";
    let drift = zig(disk, fresh).expect("a Zig surface exists on both sides");

    assert!(
        drift.is_empty(),
        "an initializer wrapped onto the next line is formatting, not drift: {drift:?}"
    );
}

#[test]
fn zig_initializer_split_across_lines_still_reports_a_field_change() {
    let fresh = "pub const Client = struct { ptr: *anyopaque };\n";
    let disk = "pub const Client =\n    struct {\n        ptr: usize,\n    };\n";
    let drift = zig(disk, fresh).expect("a Zig surface exists on both sides");

    assert_eq!(drift.only_on_disk, vec!["field:Client.ptr:usize".to_owned()]);
}

#[test]
fn swift_property_type_annotation_split_across_lines_compares_equal() {
    let fresh = "public struct A { public var content: RustString }\n";
    let disk = "public struct A { public var content:\n    RustString }\n";
    let drift = swift_ext(disk, fresh).expect("a Swift surface exists on both sides");

    assert!(
        drift.is_empty(),
        "a property type annotation wrapped onto the next line is formatting: {drift:?}"
    );
}

#[test]
fn swift_property_type_annotation_split_across_lines_still_reports_a_change() {
    let fresh = "public struct A { public var content: RustString }\n";
    let disk = "public struct A { public var content:\n    String }\n";
    let drift = swift_ext(disk, fresh).expect("a Swift surface exists on both sides");

    assert_eq!(drift.only_on_disk, vec!["A.varcontent:String".to_owned()]);
    assert_eq!(drift.only_in_render, vec!["A.varcontent:RustString".to_owned()]);
}

#[test]
fn zig_error_constant_before_a_struct_does_not_hide_its_scope() {
    let fresh = "pub const default_error = error.Invalid;\npub const Client = struct { ptr: *anyopaque };\n";
    let scopes = zig_scopes(fresh);
    assert!(
        scopes.iter().any(|scope| scope.path == "Client"),
        "the struct after an error constant must still get a scope: {scopes:?}"
    );
    assert!(
        zig_type_member_keys(fresh, &scopes).contains(&"field:Client.ptr:*anyopaque".to_owned()),
        "the Client scope must contribute its ptr field"
    );

    let disk = "pub const default_error = error.Invalid;\npub const Client = struct { ptr: usize };\n";
    let drift = zig(disk, fresh).expect("a Zig surface exists on both sides");
    assert_eq!(drift.only_on_disk, vec!["field:Client.ptr:usize".to_owned()]);
    assert_eq!(drift.only_in_render, vec!["field:Client.ptr:*anyopaque".to_owned()]);
}
