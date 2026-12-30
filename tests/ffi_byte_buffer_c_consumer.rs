//! A free function that borrows a byte buffer and returns an owned one is lowered to a status
//! return, a length parameter and an out-pointer triple. The C reference page and the fixture
//! renderer must both spell that shape, so both are compiled against the header cbindgen wrote.
#![cfg(unix)]

use alef::backends::ffi::FfiBackend;
use alef::core::config::Language;
use alef::e2e::codegen::E2eCodegen;
use alef::e2e::codegen::c::CCodegen;
use alef::e2e::fixture::{Fixture as E2eFixture, FixtureGroup};

#[path = "support/ffi_fixture.rs"]
mod ffi_fixture;

const CORE: &str = r#"
/// Reverse the bytes.
pub fn reverse(data: &[u8]) -> Vec<u8> {
    data.iter().rev().copied().collect()
}

/// Reverse the bytes, refusing an empty buffer.
pub fn try_reverse(data: &[u8]) -> Result<Vec<u8>, String> {
    if data.is_empty() {
        return Err("empty input".to_string());
    }
    Ok(reverse(data))
}

/// Reverse the bytes, if there are any.
pub fn maybe_reverse(data: &[u8]) -> Option<Vec<u8>> {
    (!data.is_empty()).then(|| reverse(data))
}

/// The bytes without their zeros, so a present value can be empty.
pub fn strip_zeros(data: &[u8]) -> Option<Vec<u8>> {
    (!data.is_empty()).then(|| data.iter().copied().filter(|byte| *byte != 0).collect())
}

/// Reverses on behalf of a handle, so the method shape is checked too.
pub struct DefaultClient;

/// The factory shape the fixture renderer constructs a client with.
pub fn create_client(
    api_key: String,
    base_url: Option<String>,
    timeout: Option<u64>,
    max_retries: Option<u32>,
    model_hint: Option<String>,
) -> DefaultClient {
    let _ = (api_key, base_url, timeout, max_retries, model_hint);
    DefaultClient
}

impl DefaultClient {
    pub fn encode(&self, data: &[u8]) -> Vec<u8> {
        reverse(data)
    }
}
"#;

const ALEF_TOML: &str = r#"
[workspace]
languages = ["ffi"]

[[crates]]
name = "sample-core"
sources = ["crates/sample-core/src/lib.rs"]

[crates.ffi]
prefix = "sample"
lib_name = "sample_core_ffi"

[crates.e2e]
fixtures = "fixtures"

[crates.e2e.call]
function = "reverse"
result_var = "result"
args = [{ name = "data", field = "input.data", type = "bytes" }]
"#;

const FUNCTIONS: [&str; 3] = ["reverse", "try_reverse", "maybe_reverse"];

/// The `n`th fenced C block under the `#### sample_<function>()` heading of the reference page.
fn reference_block(page: &str, function: &str, n: usize) -> String {
    let heading = format!("sample_{function}()");
    let start = page
        .find(&heading)
        .unwrap_or_else(|| panic!("no `{heading}` section in:\n{page}"));
    page[start..]
        .split("```c\n")
        .nth(n + 1)
        .and_then(|block| block.split("```").next())
        .unwrap_or_else(|| panic!("no C block {n} for `{heading}` in:\n{page}"))
        .to_string()
}

fn byte_fixture(function: &str) -> E2eFixture {
    serde_json::from_value(serde_json::json!({
        "id": format!("{function}_bytes"),
        "description": "Reverse three bytes",
        "input": {"data": [1, 2, 3]},
        "assertions": [{"type": "not_error"}, {"type": "not_empty"}],
    }))
    .expect("fixture")
}

#[test]
fn reference_and_fixture_recipes_match_the_byte_buffer_header() {
    let directory = tempfile::tempdir().expect("tempdir");
    let fixture = ffi_fixture::Fixture::new(directory.path(), CORE, "", ALEF_TOML);
    fixture.generate(Language::Ffi, &FfiBackend);
    let library_dir = fixture.build_ffi("ffi-byte-buffer-probe");
    let header = fixture
        .header_path()
        .file_name()
        .expect("header name")
        .to_string_lossy()
        .into_owned();

    let docs = alef::docs::generate_docs(&fixture.api, &fixture.config, &[Language::Ffi], "docs/reference")
        .expect("docs generate");
    let page = &docs
        .iter()
        .find(|file| file.path.ends_with("api-c.md"))
        .expect("C reference page")
        .content;

    for function in FUNCTIONS {
        // C rejects a redeclaration whose types differ from the header's, so this compiles only
        // while the documented signature is the real one.
        let signature = reference_block(page, function, 0);
        let example = reference_block(page, function, 1);
        let program = format!(
            "#include <stddef.h>\n#include \"{header}\"\n\n{signature}\nint main(void) {{\n{example}\n\
             return (int)sample_last_error_code();\n}}\n"
        );
        ffi_fixture::run_c_consumer(&fixture, &library_dir, "sample_core_ffi", &program);

        let mut e2e = fixture.config.e2e.clone().expect("e2e configuration");
        e2e.call.function = function.to_string();
        let snippet = CCodegen
            .render_snippet_body_with_functions(
                &byte_fixture(function),
                &e2e,
                &fixture.config,
                &fixture.api.types,
                &fixture.api.enums,
                &fixture.api.functions,
                &fixture.api.errors,
            )
            .expect("snippet renders");
        assert!(snippet.contains("sample_free_bytes("), "{snippet}");
        ffi_fixture::run_c_consumer(&fixture, &library_dir, "sample_core_ffi", &snippet);

        // The test files call the configured symbol as written; only snippets add the prefix.
        e2e.call.overrides.entry("c".to_string()).or_default().function = Some(format!("sample_{function}"));
        let groups = [FixtureGroup {
            category: "bytes".to_string(),
            fixtures: vec![byte_fixture(function)],
        }];
        let suite = CCodegen
            .generate(
                &groups,
                &e2e,
                &fixture.config,
                &fixture.api.types,
                &fixture.api.enums,
                &fixture.api.functions,
                &fixture.api.errors,
            )
            .expect("suite renders");
        run_suite(&fixture, &library_dir, &suite, function).expect("suite passes");
    }

    let signature = reference_block(page, "default_client_encode", 0);
    let example = reference_block(page, "default_client_encode", 1);
    // The example names its receiver `instance`; the page leaves constructing it to the reader.
    let program = format!(
        "#include <stddef.h>\n#include \"{header}\"\n\n{signature}\nint main(void) {{\n\
         SampleHandle instance = sample_create_client(\"key\", NULL, (uint64_t)-1, (uint32_t)-1, NULL);\n{example}\n\
         return (int)sample_last_error_code();\n}}\n"
    );
    ffi_fixture::run_c_consumer(&fixture, &library_dir, "sample_core_ffi", &program);

    // Absent and present-but-empty both count as empty; only an absent value is null.
    for (id, input, assertion) in [
        ("absent_is_empty", serde_json::json!([]), "is_empty"),
        ("absent_is_null", serde_json::json!([]), "is_null"),
        ("present_empty_is_empty", serde_json::json!([0]), "is_empty"),
    ] {
        let suite = strip_zeros_suite(&fixture, id, input, assertion);
        run_suite(&fixture, &library_dir, &suite, id).unwrap_or_else(|failure| panic!("{id}: {failure}"));
    }
    let suite = strip_zeros_suite(&fixture, "present_empty_is_null", serde_json::json!([0]), "is_null");
    let failure =
        run_suite(&fixture, &library_dir, &suite, "present_empty_is_null").expect_err("a present value is not null");
    assert!(failure.contains("expected no value"), "{failure}");

    // The client recipe, with a byte argument, against the real client exports.
    let mut e2e = fixture.config.e2e.clone().expect("e2e configuration");
    e2e.call.function = "encode".to_string();
    e2e.call.overrides.entry("c".to_string()).or_default().client_factory = Some("create_client".to_string());
    let suite = suite_for(&fixture, &e2e, byte_fixture("encode"));
    assert!(
        suite
            .iter()
            .any(|file| file.content.contains("sample_default_client_encode(client, data_bytes")),
        "the client recipe must call the client export"
    );
    run_suite(&fixture, &library_dir, &suite, "client").expect("client suite passes");

    // An expected failure inverts the snippet's status guard: it must exit successfully only
    // because the call failed.
    let mut e2e = fixture.config.e2e.clone().expect("e2e configuration");
    e2e.call.function = "try_reverse".to_string();
    let failing: E2eFixture = serde_json::from_value(serde_json::json!({
        "id": "try_reverse_empty",
        "description": "Refuse an empty buffer",
        "input": {"data": []},
        "assertions": [{"type": "error"}],
    }))
    .expect("fixture");
    let snippet = CCodegen
        .render_snippet_body_with_functions(
            &failing,
            &e2e,
            &fixture.config,
            &fixture.api.types,
            &fixture.api.enums,
            &fixture.api.functions,
            &fixture.api.errors,
        )
        .expect("snippet renders");
    assert!(snippet.contains("if (result == 0)"), "{snippet}");
    ffi_fixture::run_c_consumer(&fixture, &library_dir, "sample_core_ffi", &snippet);
}

fn suite_for(
    fixture: &ffi_fixture::Fixture,
    e2e: &alef::e2e::config::E2eConfig,
    case: E2eFixture,
) -> Vec<alef::core::backend::GeneratedFile> {
    let groups = [FixtureGroup {
        category: "bytes".to_string(),
        fixtures: vec![case],
    }];
    CCodegen
        .generate(
            &groups,
            e2e,
            &fixture.config,
            &fixture.api.types,
            &fixture.api.enums,
            &fixture.api.functions,
            &fixture.api.errors,
        )
        .expect("suite renders")
}

fn strip_zeros_suite(
    fixture: &ffi_fixture::Fixture,
    id: &str,
    input: serde_json::Value,
    assertion: &str,
) -> Vec<alef::core::backend::GeneratedFile> {
    let mut e2e = fixture.config.e2e.clone().expect("e2e configuration");
    e2e.call.function = "strip_zeros".to_string();
    e2e.call.overrides.entry("c".to_string()).or_default().function = Some("sample_strip_zeros".to_string());
    let case = serde_json::from_value(serde_json::json!({
        "id": id,
        "description": "Strip zeros",
        "input": {"data": input},
        "assertions": [{"type": assertion}],
    }))
    .expect("fixture");
    suite_for(fixture, &e2e, case)
}

/// Build the generated suite of the one category against the real library and run it.
fn run_suite(
    fixture: &ffi_fixture::Fixture,
    library_dir: &std::path::Path,
    suite: &[alef::core::backend::GeneratedFile],
    name: &str,
) -> Result<(), String> {
    let directory = fixture.root.join("suite").join(name);
    for file in suite {
        let file_name = file.path.file_name().expect("file name");
        ffi_fixture::write(&directory.join(file_name), &file.content);
    }
    let executable = directory.join("probe");
    ffi_fixture::run(
        std::process::Command::new("cc")
            .args(["-std=c11", "-Wall", "-Werror", "-I"])
            .arg(fixture.ffi_crate_dir().join("include"))
            .arg("-I")
            .arg(&directory)
            .arg(directory.join("test_bytes.c"))
            .arg(directory.join("main.c"))
            .arg("-L")
            .arg(library_dir)
            .arg("-lsample_core_ffi")
            .arg(format!("-Wl,-rpath,{}", library_dir.display()))
            .arg("-o")
            .arg(&executable),
    );
    let output = ffi_fixture::output(
        std::process::Command::new(&executable)
            .env("DYLD_LIBRARY_PATH", library_dir)
            .env("LD_LIBRARY_PATH", library_dir),
    );
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).into_owned())
    }
}
