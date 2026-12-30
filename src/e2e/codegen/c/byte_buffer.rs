//! The C shape of a call whose value is a byte buffer: an `int32_t` status, the buffer written
//! through an out-pointer triple, and `{prefix}_free_bytes` to release it. A free function and a
//! client method differ only in the arguments ahead of the triple.

use crate::codegen::c_consumer::free_bytes_symbol;
use crate::e2e::fixture::Fixture;
use std::fmt::Write as FmtWrite;

use super::test_function::{FreeCallArgs, emit_c_error_epilogue, emit_repeated_calls, render_typed_arg_cleanup};

/// Emit the body and closing brace of a test function for a free function returning bytes.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_free_function(
    out: &mut String,
    fixture: &Fixture,
    prefix: &str,
    function_name: &str,
    result_var: &str,
    args: &FreeCallArgs,
    expects_error: bool,
    errors: &[crate::core::ir::ErrorDef],
    documentation_snippet: bool,
) {
    for line in &args.setup {
        let _ = writeln!(out, "    {line}");
    }
    render_out_params(out);
    let leading: String = args.exprs.iter().map(|expr| format!("{expr}, ")).collect();
    let free_bytes = free_bytes_symbol(prefix);
    emit_repeated_calls(
        out,
        fixture,
        &[
            "uint8_t* _ptr = NULL;".to_string(),
            "uintptr_t _len = 0;".to_string(),
            "uintptr_t _cap = 0;".to_string(),
            format!("int32_t _repeated = {function_name}({leading}&_ptr, &_len, &_cap);"),
            "assert(_repeated == 0 && \"expected call to succeed\");".to_string(),
            format!("{free_bytes}(_ptr, _len, _cap);"),
        ],
    );
    let _ = writeln!(
        out,
        "    int32_t {result_var} = {function_name}({leading}&out_ptr, &out_len, &out_cap);"
    );
    for line in &args.cleanup {
        let _ = writeln!(out, "    {line}");
    }
    if expects_error {
        // ~keep The epilogue reads thread-local storage the next FFI call clears, so it runs
        // before any free.
        let _ = writeln!(out, "    assert({result_var} != 0 && \"expected call to fail\");");
        emit_c_error_epilogue(out, prefix, fixture, errors, documentation_snippet);
    } else {
        let _ = writeln!(out, "    assert({result_var} == 0 && \"expected call to succeed\");");
        render_assertions(out, fixture);
    }
    let _ = writeln!(out, "    {free_bytes}(out_ptr, out_len, out_cap);");
    render_typed_arg_cleanup(out, prefix, &args.handles);
    let _ = writeln!(out, "}}");
}

/// Declare the out-pointer triple the export writes the buffer through.
pub(super) fn render_out_params(out: &mut String) {
    let _ = writeln!(out, "    uint8_t* out_ptr = NULL;");
    let _ = writeln!(out, "    uintptr_t out_len = 0;");
    let _ = writeln!(out, "    uintptr_t out_cap = 0;");
}

/// Render the fixture's assertions against the buffer. Field names such as `audio` are
/// pseudo-fields naming the buffer itself, so only presence checks apply.
pub(super) fn render_assertions(out: &mut String, fixture: &Fixture) {
    let mut emitted_len_check = false;
    for assertion in &fixture.assertions {
        // `mock.*` (alef issue #443) reads the mock server's request log, not the buffer. ~keep
        if super::assertion_mock_capture::try_render_mock_capture_assertion(out, assertion) {
            continue;
        }
        match assertion.assertion_type.as_str() {
            // Covered by the status check.
            "not_error" => {}
            // Empty covers an absent value and a present one with no bytes; null only the former,
            // so on a result that is never absent it fails rather than being skipped. ~keep
            "is_empty" => {
                let _ = writeln!(out, "    assert(out_len == 0 && \"expected empty value\");");
            }
            "is_null" => {
                let _ = writeln!(out, "    assert(out_ptr == NULL && \"expected no value\");");
            }
            "not_empty" | "not_null" => {
                if !emitted_len_check {
                    let _ = writeln!(out, "    assert(out_len > 0 && \"expected non-empty value\");");
                    emitted_len_check = true;
                }
            }
            other => {
                let _ = writeln!(
                    out,
                    "    /* skipped: assertion '{other}' not meaningful on raw byte buffer */"
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::render_assertions;
    use crate::e2e::codegen::c::call_patterns::render_bytes_test_function;
    use crate::e2e::codegen::c::snippet_regressions::compile_snippet;
    use crate::e2e::fixture::Fixture;

    #[test]
    fn a_client_method_passes_a_byte_slice_as_pointer_and_length() {
        let fixture = Fixture {
            id: "transcode".into(),
            input: serde_json::json!({"data": [1, 2, 3]}),
            ..Fixture::default()
        };
        let args = [crate::e2e::config::ArgMapping {
            name: "data".into(),
            field: "input.data".into(),
            arg_type: "bytes".into(),
            optional: false,
            owned: false,
            element_type: None,
            go_type: None,
            vec_inner_is_ref: false,
            trait_name: None,
        }];
        let mut rendered = String::new();
        render_bytes_test_function(
            &mut rendered,
            &fixture,
            "sample",
            "transcode",
            "result",
            &args,
            "",
            "Transcode",
            "create_client",
            "Client",
            false,
            &[],
            false,
        );

        compile_snippet(
            &format!("#include <assert.h>\n#include \"sample.h\"\nvoid test_transcode(void) {{\n{rendered}"),
            "sample.h",
            concat!(
                "#include <stddef.h>\n#include <stdint.h>\n",
                "typedef uint64_t SampleHandle;\n",
                "SampleHandle sample_create_client(const char *, const char *, uint64_t, uint32_t, const char *);\n",
                "int32_t sample_default_client_transcode(SampleHandle, const uint8_t *, uintptr_t,\n",
                "    uint8_t **, uintptr_t *, uintptr_t *);\n",
                "void sample_free_bytes(uint8_t *, uintptr_t, uintptr_t);\n",
                "void sample_default_client_free(SampleHandle);\n",
            ),
        );
    }

    fn rendered_assertion(assertion_type: &str) -> String {
        let fixture: Fixture = serde_json::from_value(serde_json::json!({
            "id": "presence",
            "description": "Presence",
            "assertions": [{"type": assertion_type}],
        }))
        .expect("fixture");
        let mut rendered = String::new();
        render_assertions(&mut rendered, &fixture);
        rendered
    }

    /// Empty means absent or present with no bytes, so only the length is checked.
    #[test]
    fn an_expected_empty_buffer_checks_the_length() {
        assert_eq!(
            rendered_assertion("is_empty"),
            "    assert(out_len == 0 && \"expected empty value\");\n"
        );
    }

    #[test]
    fn an_expected_null_checks_the_pointer_even_when_the_result_is_not_optional() {
        assert_eq!(
            rendered_assertion("is_null"),
            "    assert(out_ptr == NULL && \"expected no value\");\n"
        );
    }
}
