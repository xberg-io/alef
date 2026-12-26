//! Verifies that Zig e2e codegen does NOT wrap _result_json with std.mem.span()
//! because the Zig wrapper functions return []u8 (owned slices), not C pointers.
//!
//! In zig 0.16+, calling std.mem.span() on a slice is a compile error:
//! "invalid type given to std.mem.span: []u8"
//!
//! The wrapper always converts the FFI return value to []u8 before returning
//! to the test, so e2e tests pass slices directly to parseFromSlice.

use alef::core::config::NewAlefConfig;
use alef::e2e::codegen::E2eCodegen;
use alef::e2e::codegen::zig::ZigE2eCodegen;
use alef::e2e::fixture::{Assertion, Fixture, FixtureGroup};

fn make_fixture_with_assertions(id: &str, assertions: Vec<Assertion>) -> Fixture {
    Fixture {
        follow_up: Vec::new(),
        repeat: None,
        docs: None,
        requirements: Vec::new(),
        id: id.to_string(),
        category: Some("smoke".to_string()),
        description: "test fixture".to_string(),
        tags: Vec::new(),
        skip: None,
        env: None,
        setup: Vec::new(),
        call: None,
        input: serde_json::json!({ "request": { "model": "gpt-4o", "messages": [] } }),
        mock_response: Some(alef::e2e::fixture::MockResponse {
            status: 200,
            body: Some(serde_json::Value::Null),
            stream_chunks: None,
            headers: std::collections::BTreeMap::new(),
            delay_ms: None,
            stream_chunk_delay_ms: None,
        }),
        visitor: None,
        args: Vec::new(),
        assertion_recipes: Vec::new(),
        assertions,
        source: "smoke.json".to_string(),
        http: None,
        asyncapi: None,
        websocket: None,
        client_options: None,
        preserve_input_urls: false,
        config: None,
    }
}

fn make_group(_id: &str, fixture: Fixture) -> FixtureGroup {
    FixtureGroup {
        category: "smoke".to_string(),
        fixtures: vec![fixture],
    }
}

fn render_zig_test(toml: &str, fixture_id: &str, fixture: Fixture) -> String {
    let cfg: NewAlefConfig = toml::from_str(toml).expect("config parses");
    let resolved = cfg.clone().resolve().expect("config resolves").remove(0);
    let e2e = cfg.crates[0].e2e.clone().expect("e2e config present");
    let groups = vec![make_group(fixture_id, fixture)];
    let files = ZigE2eCodegen
        .generate(&groups, &e2e, &resolved, &[], &[], &[], &[])
        .expect("generation succeeds");
    files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("smoke_test.zig"))
        .expect("smoke_test.zig is emitted")
        .content
        .clone()
}

const BASE_TOML: &str = r#"
[workspace]
languages = ["ffi", "zig"]

[[crates]]
name = "demo-client"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "samplellm"

[crates.e2e]
fixtures = "fixtures"
output = "e2e"

[crates.e2e.call]
function = "chat"
module = "demo_client"
result_var = "result"

[[crates.e2e.call.args]]
name = "request"
field = "input.request"
type = "json_object"
"#;

/// Verify that _result_json is passed directly to parseFromSlice without std.mem.span.
#[test]
fn result_slice_passed_directly_to_parse_from_slice() {
    let toml = format!(
        r#"{}
[crates.e2e.call.overrides.zig]
result_is_json_struct = true
"#,
        BASE_TOML
    );

    let fixture = make_fixture_with_assertions(
        "parse_span_test",
        vec![Assertion {
            skip: None,
            assertion_type: "contains".to_string(),
            field: Some("id".to_string()),
            value: Some(serde_json::Value::String("test".to_string())),
            values: None,
            method: None,
            check: None,
            args: None,
            return_type: None,
        }],
    );

    let rendered = render_zig_test(&toml, "parse_span_test", fixture);

    assert!(
        !rendered.contains("std.mem.span(_result_json)"),
        "must NOT wrap _result_json with std.mem.span when it's already a []u8 slice. Rendered:\n{rendered}"
    );
    assert!(
        rendered.contains("parseFromSlice(std.json.Value, allocator, _result_json"),
        "must pass _result_json directly to parseFromSlice. Rendered:\n{rendered}"
    );
}

/// The `interact` function name, which used to be special-cased into a JSON wrapper.
///
/// `eb5cd0a98` deleted that special case: `render_test_fn` matched the *called function's name*
/// against a hard-coded `"interact" => Some("interaction")` and, on a hit, emitted a
/// `std.fmt.allocPrint` that re-wrapped the binding's own JSON under an invented `interaction`
/// key before parsing it. The binding never produced that shape, so the accessor chain it
/// existed to satisfy was addressing a key alef had just fabricated. `interaction.` is a virtual
/// namespace label that every other backend strips; zig was alone in materialising it.
///
/// This test used to require that `allocPrint`, which is why it outlived the fix: it asserted the
/// *span-free* spelling of the wrapper rather than the wrapper's existence, so deleting the
/// wrapper left it demanding emitted text nothing emits any more. It now asserts what the
/// surviving `interact` path must actually do, and the no-wrapper half is pinned in its own right
/// by `e2e::codegen::zig::result_is_json_struct_ir_tests::
/// json_result_is_not_wrapped_based_on_function_name`, which covers `process` and `interact`
/// together so the name-based branch cannot come back for one name only. ~keep
#[test]
fn result_slice_preserves_json_shape_for_interact() {
    let toml = format!(
        r#"{}
[crates.e2e.call.overrides.zig]
function = "interact"
result_is_json_struct = true
"#,
        BASE_TOML
    );

    let fixture = make_fixture_with_assertions(
        "interact_format_span_test",
        vec![Assertion {
            skip: None,
            assertion_type: "contains".to_string(),
            field: Some("interaction.action_results".to_string()),
            value: Some(serde_json::Value::String("success".to_string())),
            values: None,
            method: None,
            check: None,
            args: None,
            return_type: None,
        }],
    );

    let rendered = render_zig_test(&toml, "interact_format_span_test", fixture);

    assert!(
        !rendered.contains("std.mem.span(_result_json)"),
        "must NOT wrap the owned _result_json slice with std.mem.span. Rendered:\n{rendered}"
    );
    assert!(
        rendered.contains("parseFromSlice(std.json.Value, allocator, _result_json, .{})")
            && rendered.contains("defer std.heap.c_allocator.free(_result_json);"),
        "interact must parse and release the returned slice directly. Rendered:\n{rendered}"
    );
    assert!(
        !rendered.contains("_wrapped_json")
            && !rendered.contains("allocPrint")
            && rendered.contains("result.object.get(\"interaction\").?.object.get(\"action_results\").?")
            && rendered.contains("try testing.expect(std.mem.indexOf(u8, _js, \"success\") != null);"),
        "interact must preserve the returned JSON shape for nested assertions. Rendered:\n{rendered}"
    );
}

/// Verify that _result_json slice is passed directly without std.mem.span
/// when the result is a JSON struct but the wrap_field is None.
#[test]
fn result_slice_passed_directly_in_parse_without_wrap_field() {
    let toml = format!(
        r#"{}
[crates.e2e.call.overrides.zig]
function = "extract"
result_is_json_struct = true
"#,
        BASE_TOML
    );

    let fixture = make_fixture_with_assertions(
        "extract_span_test",
        vec![Assertion {
            skip: None,
            assertion_type: "contains".to_string(),
            field: Some("text".to_string()),
            value: Some(serde_json::Value::String("hello".to_string())),
            values: None,
            method: None,
            check: None,
            args: None,
            return_type: None,
        }],
    );

    let rendered = render_zig_test(&toml, "extract_span_test", fixture);

    assert!(
        !rendered.contains("std.mem.span(_result_json)"),
        "must NOT wrap _result_json with std.mem.span when it's already a slice. Rendered:\n{rendered}"
    );
    assert!(
        rendered.contains("parseFromSlice(std.json.Value, allocator, _result_json"),
        "must pass _result_json directly to parseFromSlice. Rendered:\n{rendered}"
    );
}
