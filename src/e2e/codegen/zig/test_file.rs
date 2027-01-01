use super::args::build_args_and_setup;
use super::assertion_runtime::{append_assertions, has_unavailable_fields};
use super::assertions::{assertion_emits_code, render_assertion, render_json_assertion};
use super::http::render_http_test_case;
use super::repeat_follow_up::{append_follow_ups, append_release_helper, released_call};
use super::stubs::{insert_unregister_defers, test_backend_out_err_var_name};
use super::visitor::{emit_visitor_test_body, resolve_zig_visitor_call_symbols};
use super::*;
use crate::core::hash::{self, CommentStyle};
use crate::e2e::codegen::mock_assertions;

mod snippet_body;
pub(super) use snippet_body::render_in_session;
#[cfg(test)]
pub(super) use snippet_body::render_snippet_body;

#[path = "snippet_stream.rs"]
mod snippet_stream;

#[path = "stream_error.rs"]
mod stream_error;

/// Emit a call whose Zig wrapper reports success via an `i32` return code plus an
/// `out_error` pointer — the trait-bridge `register_*` shape — instead of a Zig
/// error union. `_ = call(...)` alone discards both the return code and the
/// pointer, so a registration that fails (bad vtable, duplicate name, a backend
/// that fails its own validation) is indistinguishable from one that succeeds.
/// This checks the return code, surfaces the `out_error` message naming the
/// failing call, and frees the message on the failure path so it cannot leak. ~keep
fn emit_test_backend_register_call(
    out: &mut String,
    call_prefix: &str,
    function_name: &str,
    args_str: &str,
    out_err_var: &str,
) {
    let _ = writeln!(out, "    const _rc = {call_prefix}.{function_name}({args_str});");
    let _ = writeln!(out, "    if (_rc != 0) {{");
    let _ = writeln!(
        out,
        "        const _msg = if ({out_err_var}) |_m| std.mem.span(_m) else \"unknown error\";"
    );
    let _ = writeln!(
        out,
        "        std.debug.print(\"{function_name} failed: {{s}}\\n\", .{{_msg}});"
    );
    let _ = writeln!(out, "        if ({out_err_var}) |_m| {call_prefix}._free_string(_m);");
    let _ = writeln!(out, "        return error.TestUnexpectedResult;");
    let _ = writeln!(out, "    }}");
}

struct ErrorExpressions {
    name: String,
    message: String,
}

/// Close the error arm of the `if (call) |_| {..} else |_| {..}` shape and, when the fixture
/// declares an `error` value this backend can substantiate, actually compare it — or, when the
/// value names a real variant Zig cannot substantiate, emit the registered skip instead of an
/// assertion that can never pass.
///
/// ~keep Zig sits on the same C ABI as the `c` backend, which reports a failure as
/// `set_last_error(alef_ffi_error_code(&e), &e.to_string())` — a Display message plus a numeric
/// taxonomy code. The generated binding exposes the message as `_last_error()` and dispatches the
/// code to a declared error-set member ONLY for variants that declared `#[alef(error_code = N)]`
/// (`declared_error_variant::classify` decides this once); an uncoded variant collapses to
/// `error.UnknownFfiError`, which `@errorName` can never match against a real variant's name.
/// Before this, the declared value was discarded and every valued `error` assertion was
/// weakened to a bare "the call failed" check that could not tell one failure from another.
///
/// ~keep The unsubstantiable arm still captures the error, and captures rather than discards it:
/// the variant's *identity* is out of reach, but the ABI's two failure-reporting channels are
/// not. `set_last_error(alef_ffi_error_code(&e), &e.to_string())` fills both on every failure
/// path, so a binding that reports neither — empty message AND the catch-all error-set member —
/// is a real regression this arm now fails on. `_ = _err;` made it pass unconditionally.
fn emit_declared_error_value_assertion(
    out: &mut String,
    fixture: &Fixture,
    errors: &[crate::core::ir::ErrorDef],
    expressions: &ErrorExpressions,
    for_docs: bool,
) {
    // ~keep A documentation snippet is a `main`, not a `test`: `testing` is never bound in
    // `zig/snippet_body.jinja`, so `try testing.expect(..)` would not compile there, and the
    // snippet emitter rewrites the literal `else |_| {}` arm into a printing one. Snippet output
    // therefore stays byte-identical to before this change.
    if for_docs {
        out.push_str(&render_declared_error_branch("bare", expressions, "", ""));
        return;
    }
    use crate::e2e::codegen::declared_error_variant::{DeclaredErrorAssertion, classify, skip_line};
    match classify("zig", fixture, errors) {
        DeclaredErrorAssertion::Undeclared => {
            out.push_str(&render_declared_error_branch("bare", expressions, "", ""));
        }
        DeclaredErrorAssertion::Assert(declared) => {
            out.push_str(&render_declared_error_branch(
                "assert",
                expressions,
                &escape_zig(declared),
                "",
            ));
        }
        DeclaredErrorAssertion::Unsubstantiable(variant) => {
            let skip = skip_line("        ", "//", variant, &fixture.id, "zig");
            out.push_str(&render_declared_error_branch("unsubstantiable", expressions, "", &skip));
        }
    }
}

/// The error-set member `backends::zig::gen_bindings::helpers::gen_last_error_helpers` collapses
/// every uncoded variant — and every code matching no declared variant — onto. Named here rather
/// than spelled inline so the generated assertion and the generator that produces the value it
/// tests against move together. ~keep
const ZIG_UNKNOWN_ERROR_NAME: &str = "UnknownFfiError";

fn render_declared_error_branch(kind: &str, expressions: &ErrorExpressions, expected: &str, skip_line: &str) -> String {
    crate::e2e::template_env::render(
        "zig/declared_error_branch.jinja",
        crate::alef_context! {
            kind => kind,
            message_expression => expressions.message,
            error_name_expression => expressions.name,
            expected => expected,
            skip_line => skip_line,
            unknown_error_name => ZIG_UNKNOWN_ERROR_NAME,
        },
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_test_file(
    category: &str,
    fixtures: &[&Fixture],
    e2e_config: &E2eConfig,
    function_name: &str,
    result_var: &str,
    args: &[crate::e2e::config::ArgMapping],
    module_name: &str,
    ffi_prefix: &str,
    config: &crate::core::config::ResolvedCrateConfig,
    type_defs: &[crate::core::ir::TypeDef],
    errors: &[crate::core::ir::ErrorDef],
    ir: crate::e2e::codegen::call_ir::CallIr<'_>,
    enums: &[crate::core::ir::EnumDef],
) -> String {
    let mut out = String::new();
    out.push_str(&hash::e2e_header(CommentStyle::DoubleSlash));
    let _ = writeln!(out, "const std = @import(\"std\");");
    let _ = writeln!(out, "const testing = std.testing;");
    let _ = writeln!(out, "const {module_name} = @import(\"{module_name}\");");
    let _ = writeln!(out);

    // Propagate the configured e2e environment to native code that reads it via getenv. Zig has no per-suite setup
    // hook, so each test body calls allow_private_network(). The managed environment does not reach libc, so push each
    // value through setenv. ~keep
    if !e2e_config.env.is_empty() {
        let _ = writeln!(
            out,
            "extern \"c\" fn setenv(name: [*:0]const u8, value: [*:0]const u8, overwrite: c_int) c_int;"
        );
        let _ = writeln!(out, "fn allow_private_network() void {{");
        // `env` is a `BTreeMap`, so this already iterates in key order -- no separate sort
        // needed to keep generation reproducible. ~keep
        for (k, v) in &e2e_config.env {
            let _ = writeln!(out, "    _ = setenv(\"{k}\", \"{v}\", 1);");
        }
        let _ = writeln!(out, "}}");
        let _ = writeln!(out);
    }

    let _ = writeln!(out, "// E2e tests for category: {category}");
    let _ = writeln!(out);

    let render_call = |out: &mut String, fixture: &Fixture, wrap_as_test: bool| {
        render_test_fn(
            out,
            fixture,
            e2e_config,
            function_name,
            result_var,
            args,
            module_name,
            ffi_prefix,
            config,
            type_defs,
            errors,
            wrap_as_test,
            false,
            ir,
            enums,
        );
    };
    for fixture in fixtures {
        if fixture.http.is_some() {
            render_http_test_case(&mut out, fixture);
        } else {
            let start = out.len();
            render_call(&mut out, fixture, true);
            append_follow_ups(&mut out, fixture, |out, step| render_call(out, step, false));
            insert_unregister_defers(&mut out, start, fixture, e2e_config, config, module_name);
        }
        let _ = writeln!(out);
    }

    // Emit the `mock.*` once-per-suite request-count helper (alef issue #443) iff this file's
    // rendered tests actually call it. It is a top-level, non-`pub` function appended directly
    // to `out` -- matching this backend's own `allow_private_network()` top-level helper -- so
    // it needs no import list change (see `zig/mock_request_helper.zig.jinja`).
    if let Ok(capture) = mock_assertions::mock_capture("zig")
        && out.contains(capture.helper_name)
        && let Some(rendered) = mock_assertions::render_helper("zig")
    {
        out.push('\n');
        out.push_str(&rendered);
    }
    append_release_helper(&mut out);

    out
}

#[derive(Debug, Clone)]
struct ZigStreamingAdapterMetadata {
    owner_type: String,
    item_type: String,
    request_type: String,
    adapter_name: String,
}

fn resolve_zig_streaming_adapter(
    config: &ResolvedCrateConfig,
    function_name: &str,
) -> Option<ZigStreamingAdapterMetadata> {
    config
        .adapters
        .iter()
        .find(|adapter| matches!(adapter.pattern, AdapterPattern::Streaming) && adapter.name == function_name)
        .and_then(|adapter| {
            Some(ZigStreamingAdapterMetadata {
                owner_type: adapter.owner_type.clone()?,
                item_type: adapter.item_type.clone()?,
                request_type: adapter
                    .request_type
                    .as_deref()
                    .and_then(|path| path.rsplit("::").next())
                    .filter(|name| !name.is_empty())
                    .map(str::to_string)?,
                adapter_name: adapter.name.clone(),
            })
        })
}

#[allow(clippy::too_many_arguments)]
fn render_test_fn(
    out: &mut String,
    fixture: &Fixture,
    e2e_config: &E2eConfig,
    _function_name: &str,
    _result_var: &str,
    _args: &[crate::e2e::config::ArgMapping],
    module_name: &str,
    ffi_prefix: &str,
    config: &crate::core::config::ResolvedCrateConfig,
    type_defs: &[crate::core::ir::TypeDef],
    errors: &[crate::core::ir::ErrorDef],
    wrap_as_test: bool,
    for_docs: bool,
    ir: crate::e2e::codegen::call_ir::CallIr<'_>,
    enums: &[crate::core::ir::EnumDef],
) {
    // Resolve per-fixture call config.
    let call_config = e2e_config.resolve_call_for_fixture(
        fixture.call.as_deref(),
        &fixture.id,
        &fixture.resolved_category(),
        &fixture.tags,
        &fixture.input,
    );
    let (ir_reachable_fields, ir_known_excluded_fields, ir_optional_fields) = FieldResolver::ir_field_sets(type_defs);
    let lang = "zig";
    let call_root_type = crate::e2e::codegen::call_ir::resolve_declared_result_type(call_config, lang, ir);
    let call_overrides = call_config.overrides.get(lang);
    // `field_resolver.is_enum` consults `effective_enum_fields` (hand-maintained config) first
    // and only then the IR-derived classification (`with_ir_enum_map`), so an explicit config
    // entry still wins. Mirrors the gleam e2e generator's fix for the same defect: a config-only
    // check answered `false` for every enum-typed field a consumer's `alef.toml` never listed,
    // so a typed-struct `equals` assertion on it compared a Zig enum value against a raw
    // `[]const u8` literal via `testing.expectEqual` — a type mismatch `zig build` rejects. ~keep
    let call_field_resolver = FieldResolver::new(
        e2e_config.effective_fields(call_config),
        e2e_config.effective_fields_optional(call_config),
        e2e_config.effective_result_fields(call_config),
        e2e_config.effective_fields_array(call_config),
        e2e_config.effective_fields_method_calls(call_config),
    ).with_list_result(call_config, lang, ir)
    .with_ir_fields(ir_reachable_fields, ir_known_excluded_fields, ir_optional_fields)
    .with_wire_optional_fields(FieldResolver::ir_wire_optional_fields(type_defs))
    .with_enum_fields(super::enum_field_config::effective_enum_fields(
        e2e_config,
        call_config,
        call_overrides,
    ))
    .with_ir_enum_map(FieldResolver::ir_enum_fields(type_defs, enums), call_root_type.clone())
    // Wire-optionality is per owner type: a skipped `data` on one struct must not guard a
    // required `data` on another (alef#899). Anchoring also makes `is_optional` resolve the
    // owning type along each assertion path, like the other backends. ~keep
    .with_ir_result_fields(FieldResolver::ir_result_field_facts(type_defs, lang), call_root_type)
    // `with_ir_fields` only proves a bare field name optional, with no path context; anchors
    // this fixture's assertion paths via the IR's real per-type walk instead, matching
    // `presentation.rs`'s existing `with_anchored_optional_paths` use. ~keep
    .with_anchored_optional_paths(fixture.assertions.iter().filter_map(|a| a.field.as_deref()));
    let field_resolver = &call_field_resolver;
    let function_name = call_overrides
        .and_then(|o| o.function.as_ref())
        .cloned()
        .unwrap_or_else(|| call_config.function.clone());
    let result_var = fixture.result_local(call_config, "zig");
    let recipe = crate::e2e::codegen::recipe::ResolvedE2eCallRecipe::resolve(lang, fixture, call_config, type_defs);
    let args = recipe.args;
    // A `test_backend` arg means `emit_test_backend` (stubs.rs) declared an `out_error`
    // pointer for this call. Combined with `call_returns_error_union == false` below, that
    // identifies the register-fn shape: an `i32` return code plus an out-param, not a Zig
    // error union `try` can unwrap. `None` when no such arg is present, so the ordinary
    // `_ = call(...)` / `try` paths are unaffected. ~keep
    let register_out_err_var = args
        .iter()
        .any(|arg| arg.arg_type == "test_backend")
        .then(|| test_backend_out_err_var_name(&fixture.id));
    // Client factory: when set, the test instantiates a client object via
    // `module.factory_fn(...)` and calls methods on the instance rather than
    // calling top-level package functions directly.
    // Mirrors the go codegen pattern (go.rs:981-1028 / CallOverride.client_factory).
    let client_factory = call_overrides.and_then(|o| o.client_factory.as_deref()).or_else(|| {
        e2e_config
            .call
            .overrides
            .get(lang)
            .and_then(|o| o.client_factory.as_deref())
    });

    // When `result_is_json_struct = true`, the Zig function returns `[]u8` JSON.
    // The test parses it with `std.json.parseFromSlice(std.json.Value, ...)` and
    // traverses the dynamic JSON object for field assertions.
    //
    // Client-factory methods on opaque handles always return JSON `[]u8` because
    // the zig backend serializes struct results via the FFI's `*_to_json` helper
    // (see alef-backend-zig/src/gen_bindings/opaque_handles.rs). Force the flag
    // on whenever a client_factory is in play so the test path parses the JSON
    // result rather than attempting direct field access on `[]u8`.
    //
    // Exception: when the call returns raw bytes (e.g. speech/file_content use the
    // FFI byte-buffer out-pointer shape and return `[]u8` audio/file bytes rather
    // than a serialised struct). Detect this by checking the call-level flag first
    // and then falling back to any per-language override that declares `result_is_bytes`.
    // The zig and C bindings share the same byte-buffer convention, so a C override
    // of `result_is_bytes = true` is a reliable proxy when no zig override exists.
    let call_result_is_bytes = call_config.result_is_bytes || call_config.overrides.values().any(|o| o.result_is_bytes);
    // The IR fallback closes the gap `zig_return_type` opens: it maps EVERY `Named` struct
    // return with `has_serde` to `[]u8` unconditionally, whether or not the e2e call config
    // ever declared `result_is_json_struct` or a `client_factory`. Additive only — `||`'d onto
    // the existing config-driven checks, so an explicit `false` cannot be produced here, only a
    // `true` a config author never had to spell out. See `result_shape::ir_says_json_struct`.
    let result_is_json_struct = !call_result_is_bytes
        && (call_overrides.is_some_and(|o| o.result_is_json_struct)
            || client_factory.is_some()
            || super::result_shape::ir_says_json_struct(call_config, lang, ir, type_defs)
            // The wrapper returns every `Vec<T>` as JSON, so an element can only be reached by
            // parsing it. ~keep
            || fixture.assertions.iter().filter_map(|a| a.field.as_deref()).any(|f| {
                field_resolver.list_element_split(field_resolver.resolve(f)).is_some()
            }));

    // Whether the bare wrapper return type is `?T` (Optional). The zig backend
    // emits `?[]u8` for nullable JSON results and `?<Primitive>` for nullable
    // primitives, so assertions on the bare result must use null-checks rather
    // than `.len`.
    let result_is_option = call_overrides.is_some_and(|o| o.result_is_option) || call_config.result_is_option;

    // `result_is_simple` is a Rust-side property of the call's return type and
    // applies identically to every binding. Read it from the call-level field
    // first (preferred), and fall back to the per-call language override for
    // backwards compatibility.
    let result_is_simple = call_config.result_is_simple || call_overrides.is_some_and(|o| o.result_is_simple);

    // Whether the Zig wrapper returns an error union (`try` is required).
    //
    // The Zig backend nearly always returns an error union: any function with
    // string/path/json_object/bytes parameters must allocate a null-terminated
    // copy (→ `error{OutOfMemory}!T`), any fallible function (`returns_result`)
    // wraps a `DomainError||error{OutOfMemory}!T`, and any function whose return
    // type is a string/JSON/collection blob also needs heap allocation.
    //
    // The ONLY case where `try` is incorrect is a function that is:
    //   - genuinely infallible (no Rust Result<T,E>)
    //   - takes no allocating parameters (no string/path/bytes/json_object args)
    //   - returns a primitive directly (u64, bool, etc.)
    //
    // Rather than attempting to infer this from incomplete config information,
    // we default to emitting `try` and require an explicit opt-out:
    //
    //   [crates.e2e.calls.language_count.overrides.zig]
    //   returns_result = false
    //
    // Special case: functions named `unregister_*` always return error unions
    // (plugin trait unregister calls) and must always use `try`, regardless
    // of the `returns_result` override.
    //
    // This is safer than guessing wrong and producing un-compilable Zig.
    //
    // A free function the IR names needs no opt-out: the backend's own signature rule answers. A
    // trait bridge's lifecycle wrapper replaces the IR function of the same name, so it answers
    // first. ~keep
    let bridge_returns_error_union = client_factory
        .is_none()
        .then(|| crate::backends::zig::zig_trait_bridge_wrapper_returns_error_union(&function_name, config))
        .flatten();
    let ir_function = ir
        .functions
        .iter()
        .find(|function| client_factory.is_none() && function.name == function_name);
    let call_returns_error_union = bridge_returns_error_union.unwrap_or_else(|| match ir_function {
        Some(function) => crate::backends::zig::zig_wrapper_returns_error_union(function, type_defs, enums),
        None => {
            function_name.starts_with("unregister_") || call_overrides.and_then(|o| o.returns_result) != Some(false)
        }
    });

    let test_name = fixture.id.to_snake_case();
    let description = &fixture.description;
    let expects_error = fixture.assertions.iter().any(|a| a.assertion_type == "error");

    let (setup_lines, args_str, setup_needs_gpa) = build_args_and_setup(
        &fixture.input,
        args,
        &fixture.id,
        module_name,
        config,
        type_defs,
        fixture,
        crate::e2e::codegen::call_ir::TargetParams::resolve(call_config, lang, ir),
        enums,
    );
    // Append per-call zig extra_args (e.g. `["null"]` for the trailing
    // optional `query` parameter on `list_files` / `list_batches`). Mirrors
    // the same mechanism used by go/python/swift codegen — zig's method
    // signatures require every optional positional argument to be supplied
    // explicitly, so the e2e config carries a per-language extras list.
    let extra_args = recipe.extra_args;
    let args_str = if extra_args.is_empty() {
        args_str
    } else if args_str.is_empty() {
        extra_args.join(", ")
    } else {
        format!("{args_str}, {}", extra_args.join(", "))
    };

    // Pre-compute whether any assertion will emit code that references `result` /
    // `allocator`. Used to decide whether to emit the GPA allocator binding.
    let any_happy_emits_code = fixture
        .assertions
        .iter()
        .any(|a| assertion_emits_code(a, field_resolver));

    // `mock.*` assertions (alef issue #443) always emit code -- a real call into the once-per-
    // suite helper, self-contained via its own internal allocator (see
    // `assertion_mock_capture`'s module doc) -- but that code never references `result_var` or
    // the GPA `allocator` binding. Deliberately kept SEPARATE from `assertion_emits_code`/
    // `any_happy_emits_code` rather than folded into them: those two gate whether `result_var`
    // and the GPA allocator get bound at all, and a fixture whose ONLY assertion is `mock.*`
    // must render its call without ever binding either, or the binding sits unused -- a Zig
    // compile error. ~keep
    let has_mock_assertions = fixture
        .assertions
        .iter()
        .any(|a| a.field.as_deref().is_some_and(mock_assertions::is_mock_virtual_field));

    // Pre-compute streaming-virtual path conditions.
    let has_streaming_virtual_assertions = fixture.assertions.iter().any(|a| {
        a.field
            .as_ref()
            .is_some_and(|f| !f.is_empty() && is_streaming_virtual_field(f))
    });
    let is_stream_fn = function_name.contains("stream");
    let streaming_adapter = if client_factory.is_some() {
        resolve_zig_streaming_adapter(config, &function_name)
    } else {
        None
    };
    let uses_streaming_virtual_path = result_is_json_struct
        && (streaming_adapter.is_some() || (has_streaming_virtual_assertions && is_stream_fn))
        && client_factory.is_some();
    // Whether the streaming-virtual path also parses JSON (for non-streaming assertions).
    let streaming_path_has_non_streaming = !expects_error
        && uses_streaming_virtual_path
        && fixture.assertions.iter().any(|a| {
            !a.field
                .as_ref()
                .is_some_and(|f| !f.is_empty() && is_streaming_virtual_field(f))
                && !matches!(a.assertion_type.as_str(), "not_error" | "error")
                && a.field
                    .as_ref()
                    .is_some_and(|f| !f.is_empty() && field_resolver.is_valid_for_result(f))
        });

    if wrap_as_test {
        let _ = writeln!(out, "test \"{test_name}\" {{");
        let _ = writeln!(out, "    // {description}");
        if !e2e_config.env.is_empty() {
            let _ = writeln!(out, "    allow_private_network();");
        }
    }

    // Visitor fixtures bypass the high-level `convert(html, options)` wrapper
    // and inline the FFI sequence so we can attach the generated visitor callbacks
    // vtable to the options handle. The vtable is populated by per-fixture
    // C-callable thunks emitted by `zig_visitors::build_zig_visitor`.
    if let Some(visitor_spec) = &fixture.visitor {
        let html = fixture.input.get("html").and_then(|v| v.as_str()).unwrap_or_default();
        let options_value = fixture.input.get("options").cloned();
        let visitor_symbols = resolve_zig_visitor_call_symbols(call_config, &recipe, ffi_prefix);
        emit_visitor_test_body(
            out,
            &fixture.id,
            html,
            options_value.as_ref(),
            visitor_spec,
            module_name,
            &visitor_symbols,
            &fixture.assertions,
            expects_error,
            field_resolver,
            wrap_as_test,
            if for_docs { 0 } else { fixture.repeated_calls() },
        );
        if wrap_as_test {
            let _ = writeln!(out, "}}");
            let _ = writeln!(out);
        }
        return;
    }

    // Emit GPA allocator only when it will actually be used: setup lines that
    // need GPA allocation (mock_url), or a JSON-struct result path where the test
    // will call `std.json.parseFromSlice`. The binding is not needed for
    // error-only paths or tests with no field assertions.
    // Note: `bytes` arg setup uses c_allocator directly and does NOT require GPA.
    // For the streaming-virtual path, `allocator` is only needed if there are also
    // non-streaming assertions that require JSON parsing via parseFromSlice.
    let needs_gpa = (!for_docs && fixture.client_options.is_some())
        || setup_needs_gpa
        || streaming_path_has_non_streaming
        || (!uses_streaming_virtual_path && result_is_json_struct && !expects_error && any_happy_emits_code);
    if needs_gpa {
        let _ = writeln!(out, "    var gpa: std.heap.DebugAllocator(.{{}}) = .init;");
        let _ = writeln!(out, "    defer _ = gpa.deinit();");
        let _ = writeln!(out, "    const allocator = gpa.allocator();");
        let _ = writeln!(out);
    }

    for line in &setup_lines {
        let _ = writeln!(out, "    {line}");
    }

    // Client factory: when configured, instantiate a client object via the named
    // constructor function and call the method on the instance.
    // In test mode the client is pointed at MOCK_SERVER_URL/fixtures/<id> (mirrors
    // go.rs:981-1028). A documentation snippet is published verbatim to readers, so it
    // must never carry that harness wiring or a literal credential: it reads the real
    // credential from the environment and leaves `base_url` at the binding default,
    // matching what `java/snippet_body.jinja` and `csharp/snippet_body.jinja` emit. ~keep
    // When not configured, fall back to calling the top-level package function directly.
    let call_prefix = if let Some(factory) = client_factory {
        if let Some((options_factory, json)) = (!for_docs)
            .then(|| {
                crate::e2e::codegen::client_factory::client_options_json_call(fixture, e2e_config, call_config, lang)
            })
            .flatten()
        {
            let prefix = crate::e2e::codegen::client_factory::client_options_json_prefix(&json);
            let setup = crate::e2e::template_env::render(
                "zig/client_options.jinja",
                crate::alef_context! {
                    factory => options_factory, module => module_name, prefix => escape_zig(&prefix),
                    fixture_id => fixture.id, has_mock => fixture.needs_mock_server(),
                    host_root => fixture.has_host_root_route(),
                    env_key => format!("MOCK_SERVER_{}",fixture.id.to_ascii_uppercase().replace('-', "_")),
                    api_key_var => fixture.env.as_ref().and_then(|env|env.api_key_var.as_deref()),
                },
            );
            out.push_str(&setup);
        } else if let Some((from_json_factory, json)) = for_docs
            .then(|| crate::e2e::codegen::client_factory::client_config_call(fixture, e2e_config, call_config, lang))
            .flatten()
        {
            let _ = writeln!(
                out,
                "    var _client = try {module_name}.{from_json_factory}(\"{}\");",
                escape_zig(&json)
            );
        } else if for_docs {
            let api_key_var = crate::e2e::fixture::FixtureEnv::api_key_var_or_default(fixture.env.as_ref());
            let _ = writeln!(
                out,
                "    const _api_key = std.c.getenv(\"{api_key_var}\") orelse return error.MissingApiKey;"
            );
            // The factory's second positional slot is base_url (matches the mock-server
            // arm below, which passes `_mock_url` there). A docs fixture that names
            // `docs.client.base_url` fills the slot; otherwise it stays `null` so the
            // binding falls back to its own default endpoint. ~keep
            let base_url_arg = match crate::e2e::codegen::client_factory::docs_base_url(fixture.docs_client()) {
                Some(url) => format!("\"{}\"", escape_zig(url)),
                None => "null".to_string(),
            };
            let _ = writeln!(
                out,
                "    var _client = try {module_name}.{factory}(std.mem.span(_api_key), {base_url_arg}, null, null, null);"
            );
        } else {
            let fixture_id = &fixture.id;
            let _ = writeln!(
                out,
                "    const _mock_url = try std.fmt.allocPrintSentinel(std.heap.c_allocator, \"{{s}}/fixtures/{fixture_id}\", .{{if (std.c.getenv(\"MOCK_SERVER_URL\")) |v| std.mem.span(v) else return error.MissingMockServer}}, 0);"
            );
            let _ = writeln!(out, "    defer std.heap.c_allocator.free(_mock_url);");
            let _ = writeln!(
                out,
                "    var _client = try {module_name}.{factory}(\"test-key\", _mock_url, null, null, null);"
            );
        }
        let _ = writeln!(out, "    defer _client.free();");
        "_client".to_string()
    } else {
        module_name.to_string()
    };

    // The earlier calls of a `repeat`, each given the same arguments; only the last is asserted
    // on. A repeated call cannot stream or expect an error, which validation refuses. ~keep
    if !for_docs && !expects_error && fixture.repeated_calls() > 0 {
        let call = format!("{call_prefix}.{function_name}({args_str})");
        let returns_bytes = call_result_is_bytes && client_factory.is_some();
        for _ in 0..fixture.repeated_calls() {
            if result_is_json_struct || returns_bytes || call_returns_error_union {
                let _ = writeln!(out, "    {}", released_call(&call, true));
            } else if let Some(out_err_var) = register_out_err_var.as_deref() {
                let _ = writeln!(out, "    {{");
                emit_test_backend_register_call(out, &call_prefix, &function_name, &args_str, out_err_var);
                let _ = writeln!(out, "    }}");
            } else {
                let _ = writeln!(out, "    {}", released_call(&call, false));
            }
        }
    }

    if expects_error {
        // Error-path test: the call must fail. `if (expr) |_| {...} else |_| {...}`
        // captures both arms of the error union explicitly, so an unexpected success
        // fails the test via `return error.TestUnexpectedResult`. The previous shape —
        // `... catch { try testing.expect(true); return; }` — could never fail: on
        // success the catch block simply never ran and execution fell through, and
        // `expect(true)` inside the catch was a tautology on error. ~keep
        //
        // The success arm discards its capture (`|_|`) rather than binding `result`,
        // since a fixture asserting `error` has nothing meaningful to check once the
        // call has already failed the test by succeeding.
        if let Some(adapter) = streaming_adapter.as_ref() {
            stream_error::render(out, adapter, &args_str);
        } else {
            let _ = writeln!(out, "    if ({call_prefix}.{function_name}({args_str})) |_| {{");
        }
        let _ = writeln!(out, "        return error.TestUnexpectedResult;");
        // The wrapper returns the typed error and records its message, so a streaming fixture
        // reads both the way any other call does. Reading the variant from the C library here
        // would pass even when the wrapper returns `UnknownFfiError`. ~keep
        let message_expression = format!("{module_name}._last_error() orelse \"\"");
        let error_name_expression = "@errorName(_err)".to_string();
        let expressions = ErrorExpressions {
            name: error_name_expression,
            message: message_expression,
        };
        emit_declared_error_value_assertion(out, fixture, errors, &expressions, for_docs);
        if !for_docs {
            let reachable = crate::e2e::codegen::error_field_checks::reachable_errors(
                errors,
                crate::e2e::codegen::error_field_checks::STATUS_CODE,
            );
            // The wrapper copies the FFI error's introspection values next to its message, so the
            // status is read from the same capture the message check above uses. ~keep
            out.push_str(&crate::e2e::codegen::error_field_checks::render(
                fixture,
                &reachable,
                "    // ",
                "zig",
                |_, method, expected| {
                    format!("    try testing.expect({module_name}._last_error_details().{method} == {expected});\n")
                },
            ));
            crate::e2e::codegen::error_path_assertions::emit_runtime_with_errors(
                out, fixture, "    // ", "zig", &reachable,
            );
        }
    } else if (for_docs
        || fixture
            .assertions
            .iter()
            .all(|assertion| assertion.assertion_type == "not_error"))
        && let Some(adapter) = streaming_adapter.as_ref()
    {
        snippet_stream::render(out, adapter, module_name, ffi_prefix, &args_str);
    } else if fixture.assertions.is_empty() {
        // No assertions: emit a call to verify compilation.
        if result_is_json_struct {
            let _ = writeln!(
                out,
                "    const _result_json = try {call_prefix}.{function_name}({args_str});"
            );
            let _ = writeln!(out, "    defer std.heap.c_allocator.free(_result_json);");
        } else if call_returns_error_union {
            let _ = writeln!(out, "    _ = try {call_prefix}.{function_name}({args_str});");
        } else if let Some(out_err_var) = register_out_err_var.as_deref() {
            emit_test_backend_register_call(out, &call_prefix, &function_name, &args_str, out_err_var);
        } else {
            let _ = writeln!(out, "    _ = {call_prefix}.{function_name}({args_str});");
        }
    } else {
        // Happy path: call and assert. Detect whether any assertion actually
        // emits code that references `result` (some — like `not_error` — emit
        // nothing) so we don't leave an unused local, which Zig 0.16 rejects.
        let any_emits_code = fixture
            .assertions
            .iter()
            .any(|a| assertion_emits_code(a, field_resolver));
        if call_result_is_bytes && client_factory.is_some() {
            // Bytes path: the function returns raw `[]u8` (audio/file bytes), not
            // a JSON struct. Call, defer-free, then check len for not_empty/is_empty.
            let _ = writeln!(
                out,
                "    const _result_json = try {call_prefix}.{function_name}({args_str});"
            );
            let _ = writeln!(out, "    defer std.heap.c_allocator.free(_result_json);");
            // ~keep `mock.*` (alef issue #443) is a THIRD assertion-rendering site in this
            // backend, distinct from `render_json_assertion`/`render_assertion` -- this whole
            // bytes-result branch inline-matches `assertion_type` instead of delegating to
            // either, so it needs its own interception too, or a mock.* fixture on a
            // bytes-returning client-factory call falls through to the `_ =>` arm's
            // "not implemented for zig bytes" comment, silently dropping the check.
            let has_bytes_assertions = fixture.assertions.iter().any(|a| {
                matches!(a.assertion_type.as_str(), "not_empty" | "is_empty")
                    || a.field.as_deref().is_some_and(mock_assertions::is_mock_virtual_field)
            });
            if has_bytes_assertions {
                for assertion in &fixture.assertions {
                    if super::assertion_mock_capture::try_render_mock_capture_assertion(out, assertion) {
                        continue;
                    }
                    match assertion.assertion_type.as_str() {
                        "not_empty" => {
                            let _ = writeln!(out, "    try testing.expect(_result_json.len > 0);");
                        }
                        "is_empty" => {
                            let _ = writeln!(out, "    try testing.expectEqual(@as(usize, 0), _result_json.len);");
                        }
                        "not_error" | "error" => {}
                        _ => {
                            let atype = &assertion.assertion_type;
                            let _ = writeln!(
                                out,
                                "    // bytes result: assertion '{atype}' not implemented for zig bytes"
                            );
                        }
                    }
                }
            }
        } else if result_is_json_struct {
            // When streaming-virtual field assertions are present (pre-computed above),
            // emit raw FFI code to collect all chunks instead of calling
            // the high-level streaming wrapper (which only returns the last chunk's JSON).
            if uses_streaming_virtual_path {
                let Some(streaming_adapter) = streaming_adapter.as_ref() else {
                    let _ = writeln!(
                        out,
                        "    // skipped: streaming fixture requires matching [[crates.adapters]] metadata for zig e2e codegen"
                    );
                    let _ = writeln!(out, "    return error.SkipZigTest;");
                    let _ = writeln!(out, "}}");
                    let _ = writeln!(out);
                    return;
                };
                let owner_snake = streaming_adapter.owner_type.to_snake_case();
                let request_snake = streaming_adapter.request_type.to_snake_case();
                let request_from_json = format!("{ffi_prefix}_{request_snake}_from_json");
                let request_free = format!("{ffi_prefix}_{request_snake}_free");
                let stream_start = format!("{ffi_prefix}_{owner_snake}_{}_start", streaming_adapter.adapter_name);
                let stream_free = format!("{ffi_prefix}_{owner_snake}_{}_free", streaming_adapter.adapter_name);
                // Streaming-virtual path: inline FFI collect.
                // Build a sentinel-terminated request string.
                let _ = writeln!(
                    out,
                    "    const _req_z = try std.heap.c_allocator.dupeSentinel(u8, {args_str}, 0);"
                );
                let _ = writeln!(out, "    defer std.heap.c_allocator.free(_req_z);");
                let _ = writeln!(
                    out,
                    "    const _req_handle = {module_name}.c.{request_from_json}(_req_z.ptr);"
                );
                let _ = writeln!(out, "    defer {module_name}.c.{request_free}(_req_handle);");
                let _ = writeln!(
                    out,
                    "    const _stream_handle = {module_name}.c.{stream_start}(_client._handle, _req_handle);"
                );
                let _ = writeln!(out, "    if (_stream_handle == 0) return error.StreamStartFailed;");
                let _ = writeln!(out, "    defer {module_name}.c.{stream_free}(_stream_handle);");
                // Emit the collect snippet (already has 4-space indentation baked in).
                let snip = StreamingFieldResolver::collect_snippet_zig(
                    "_stream_handle",
                    "chunks",
                    module_name,
                    ffi_prefix,
                    &streaming_adapter.owner_type,
                    &streaming_adapter.adapter_name,
                    &streaming_adapter.item_type,
                );
                out.push_str("    ");
                out.push_str(&snip);
                out.push('\n');
                let _ = writeln!(
                    out,
                    "    if ({module_name}.c.{ffi_prefix}_last_error_code() != 0) return error.StreamReadFailed;"
                );
                // For non-streaming assertions (e.g. usage), we also need _result_json.
                // Re-serialize the last chunk in `chunks` to get the JSON.
                if streaming_path_has_non_streaming {
                    let _ = writeln!(
                        out,
                        "    const _result_json = if (chunks.items.len > 0) chunks.items[chunks.items.len - 1] else &[_]u8{{}};"
                    );
                    let _ = writeln!(
                        out,
                        "    var _parsed = try std.json.parseFromSlice(std.json.Value, allocator, _result_json, .{{}});"
                    );
                    let _ = writeln!(out, "    defer _parsed.deinit();");
                    let _ = writeln!(out, "    const {result_var} = &_parsed.value;");
                }
                let mut assertions_body = String::new();
                for assertion in &fixture.assertions {
                    render_json_assertion(&mut assertions_body, assertion, result_var, field_resolver, true);
                }
                append_assertions(out, &assertions_body, fixture);
            } else {
                // JSON struct path: parse result JSON and access fields dynamically.
                let _ = writeln!(
                    out,
                    "    const _result_json = try {call_prefix}.{function_name}({args_str});"
                );
                let _ = writeln!(out, "    defer std.heap.c_allocator.free(_result_json);");
                // `has_mock_assertions` alone must still reach the assertion loop: `mock.*` needs
                // no JSON parse (its helper call is self-contained), so only bind
                // `_parsed`/`result_var` when a REAL field assertion needs them -- binding them
                // for a mock-only fixture would leave both unused, a Zig compile error. ~keep
                if any_emits_code || has_mock_assertions || has_unavailable_fields(fixture, field_resolver) {
                    if any_emits_code {
                        let _ = writeln!(
                            out,
                            "    var _parsed = try std.json.parseFromSlice(std.json.Value, allocator, _result_json, .{{}});"
                        );
                        let _ = writeln!(out, "    defer _parsed.deinit();");
                        let _ = writeln!(out, "    const {result_var} = &_parsed.value;");
                    }
                    let mut assertions_body = String::new();
                    for assertion in &fixture.assertions {
                        render_json_assertion(&mut assertions_body, assertion, result_var, field_resolver, false);
                    }
                    append_assertions(out, &assertions_body, fixture);
                } else {
                    let _ = writeln!(out, "    std.debug.print(\"{{s}}\\n\", .{{_result_json}});");
                }
            }
        } else if any_emits_code || has_mock_assertions || has_unavailable_fields(fixture, field_resolver) {
            let try_kw = if call_returns_error_union { "try " } else { "" };
            // A mock-only fixture still needs the call made (the mock server logs the request
            // regardless of assertions), but must not bind `result_var` -- `mock.*`'s own
            // rendered comparison never references it, so binding it here would leave it unused. ~keep
            if any_emits_code {
                let _ = writeln!(
                    out,
                    "    const {result_var} = {try_kw}{call_prefix}.{function_name}({args_str});"
                );
            } else {
                let _ = writeln!(out, "    _ = {try_kw}{call_prefix}.{function_name}({args_str});");
            }
            let mut assertions_body = String::new();
            for assertion in &fixture.assertions {
                render_assertion(
                    &mut assertions_body,
                    assertion,
                    result_var,
                    field_resolver,
                    result_is_option,
                    result_is_simple,
                );
            }
            append_assertions(out, &assertions_body, fixture);
        } else if call_returns_error_union {
            let _ = writeln!(out, "    _ = try {call_prefix}.{function_name}({args_str});");
        } else if let Some(out_err_var) = register_out_err_var.as_deref() {
            emit_test_backend_register_call(out, &call_prefix, &function_name, &args_str, out_err_var);
        } else {
            let _ = writeln!(out, "    _ = {call_prefix}.{function_name}({args_str});");
        }
    }

    if wrap_as_test {
        let _ = writeln!(out, "}}");
    }
}

#[cfg(test)]
#[path = "snippet_tests.rs"]
mod snippet_tests;

#[cfg(test)]
#[path = "expects_error_fails_on_unexpected_success_tests.rs"]
mod expects_error_fails_on_unexpected_success_tests;

#[cfg(test)]
#[path = "error_value_and_error_field_tests.rs"]
mod error_value_and_error_field_tests;

/// The remainder of a statement that opens by discarding a CALL's return value, i.e.
/// `_ = <call>(...);`. Returns `None` for a discard that opens the statement but is not a call.
///
/// Anchored at the start of the trimmed statement on purpose: `defer _ = gpa.deinit();` and
/// `errdefer _ = ...` are discards too, and rebinding one produces `defer const x = ...`, which no
/// Zig grammar accepts. ~keep
///
/// A statement-opening discard is also not always a call: every generated visitor callback
/// unconditionally discards its unused `_ctx`, `_user_data`, and other typed parameters with
/// `_ = _ctx;` / `_ = out_custom;`, and those lines appear before any real call in a visitor
/// snippet's body. Rebinding the first one turns `_ = _ctx;` into `const result = _ctx;` — a
/// bound value that nothing reads, which Zig 0.16 rejects as an unused local constant. A call
/// discard is syntactically distinct from a bare-identifier discard: it always carries a
/// parenthesised argument list, so requiring `(...)` before the closing `;` tells the two apart.
/// ~keep
fn discarded_call_statement(line: &str) -> Option<&str> {
    let discarded = line.trim_start().strip_prefix("_ = ")?;
    let is_call = discarded.contains('(') && discarded.trim_end().ends_with(");");
    is_call.then_some(discarded)
}

#[cfg(test)]
#[path = "discard_rebinding_tests.rs"]
mod discard_rebinding_tests;

#[cfg(test)]
#[path = "register_call_check_tests.rs"]
mod register_call_check_tests;

#[cfg(test)]
#[path = "stream_lifecycle_tests.rs"]
mod stream_lifecycle_tests;

#[cfg(test)]
#[path = "mock_server_url_tests.rs"]
mod mock_server_url_tests;
