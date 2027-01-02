//! Rust e2e test code generator.
//!
//! Generates `e2e/rust/Cargo.toml` and `tests/{category}_test.rs` files from
//! JSON fixtures, driven entirely by `E2eConfig` and `CallConfig`.

pub mod assertions;
pub mod cargo_config;
pub mod cargo_toml;
pub mod http;
pub mod mock_server;
pub mod test_file;
pub(in crate::e2e::codegen::rust) mod trait_stub;

mod args;
#[cfg(test)]
mod assertion_containment_tests;
mod assertion_helpers;
mod assertion_mock_capture;
mod assertion_streaming;
#[cfg(test)]
mod assertion_streaming_option_tests;
mod assertion_synthetic;
#[cfg(test)]
mod assertion_wildcard_element_tests;
mod assertion_wire;
#[cfg(test)]
mod collection_field_classification_tests;
#[cfg(test)]
mod common_module_generation_tests;
#[cfg(test)]
mod containment_enum_wire_tests;
mod fieldless_result;
#[cfg(test)]
mod fieldless_result_tests;
#[cfg(test)]
mod http_encoding_tests;
#[cfg(test)]
mod iterate_display_safety_tests;
#[cfg(test)]
mod manifest_dependency_tests;
#[cfg(test)]
mod renamed_enum_wire_assertion_tests;
#[cfg(test)]
mod snippet_result_binding_tests;
#[cfg(test)]
mod test_backend_tests;
#[cfg(test)]
mod tests;

pub use cargo_config::render_cargo_config;
pub use cargo_toml::{CargoTomlInputs, render_cargo_toml};
pub use mock_server::{render_common_module, render_mock_server_binary, render_mock_server_module};
pub use trait_stub::emit_test_backend;

use crate::core::backend::GeneratedFile;
use crate::core::config::ResolvedCrateConfig;
use anyhow::Result;
use std::path::PathBuf;

use crate::e2e::config::E2eConfig;
use crate::e2e::escape::sanitize_filename;
use crate::e2e::fixture::{Fixture, FixtureGroup};

use super::E2eCodegen;
use test_file::{is_skipped, render_test_file};

/// Whether the Rust suite leaves `fixture` out: its own `skip` names rust, or it declares
/// `client_options` the Rust client factory configuration cannot apply.
fn rust_skips(fixture: &Fixture, e2e_config: &E2eConfig) -> bool {
    is_skipped(fixture, "rust")
        || crate::e2e::codegen::client_factory::client_options_exclusion(fixture, e2e_config, "rust").is_some()
        || crate::e2e::codegen::follow_up::exclusion(fixture, "rust", e2e_config).is_some()
}

/// The JSON crate path an emitted Rust test body may name.
///
/// ~keep `needs_serde_json` is derived from the call's argument types, which is blind to what an
/// *assertion* emits: `assertions::containment_predicate` serializes each element through
/// `serde_json::to_value` for a `contains` over a collection field. A fixture with no
/// `json_object`/`handle` argument and no mock server therefore wrote the path into its test file
/// while the manifest declared nothing — the same disagreement `tokio-stream` had.
const RUST_JSON_CRATE_PATH: &str = "serde_json::";

/// Rust e2e test code generator.
pub struct RustE2eCodegen;

impl E2eCodegen for RustE2eCodegen {
    fn generate(
        &self,
        groups: &[FixtureGroup],
        e2e_config: &E2eConfig,
        config: &ResolvedCrateConfig,
        type_defs: &[crate::core::ir::TypeDef],
        enums: &[crate::core::ir::EnumDef],
        functions: &[crate::core::ir::FunctionDef],
        _errors: &[crate::core::ir::ErrorDef],
    ) -> Result<Vec<GeneratedFile>> {
        let mut files = Vec::new();
        let output_base = PathBuf::from(e2e_config.effective_output()).join("rust");

        // Resolve crate name and path from config.
        let crate_name = resolve_crate_name(e2e_config, config);
        let crate_path = resolve_crate_path(e2e_config, &crate_name);
        let dep_name = crate_name.replace('-', "_");

        // Cargo.toml
        // Check if any call config (default or named) uses json_object/handle args (needs serde_json dep).
        let all_call_configs = std::iter::once(&e2e_config.call).chain(e2e_config.calls.values());
        let needs_serde_json = all_call_configs
            .flat_map(|c| c.args.iter())
            .any(|a| a.arg_type == "json_object" || a.arg_type == "handle");

        // Check if any fixture in any group requires a mock HTTP server.
        // This includes both demo-client mock_response fixtures and sample_project http fixtures.
        let needs_mock_server = groups
            .iter()
            .flat_map(|g| g.fixtures.iter())
            .filter(|f| !rust_skips(f, e2e_config))
            .any(|f| crate::e2e::codegen::fixture_uses_mock_server(f, e2e_config));

        // Check if any fixture uses the http integration test pattern (sample_project http fixtures).
        let needs_http_tests = groups
            .iter()
            .flat_map(|g| g.fixtures.iter())
            .any(|f| !rust_skips(f, e2e_config) && f.http.is_some());

        // The standalone server loads every fixture on disk, including those `exclude_categories`
        // and the registry category filter leave out of `groups`, so both are consulted. ~keep
        let fixtures_dir = std::path::Path::new(&e2e_config.fixtures);
        let on_disk = if fixtures_dir.is_dir() {
            crate::e2e::fixture::load_fixtures(fixtures_dir)?
        } else {
            Vec::new()
        };
        let needs_mock_tls = crate::e2e::fixture::origin_tokens::any_uses_tls_origin(
            groups.iter().flat_map(|g| g.fixtures.iter()).chain(&on_disk),
            fixtures_dir,
        );

        // Check if any http fixture uses CORS or static-files middleware (needs tower-http).
        let needs_tower_http = groups
            .iter()
            .flat_map(|g| g.fixtures.iter())
            .filter(|f| !rust_skips(f, e2e_config))
            .filter_map(|f| f.http.as_ref())
            .filter_map(|h| h.handler.middleware.as_ref())
            .any(|m| m.cors.is_some() || m.static_files.is_some());

        // Tokio is needed when any test is async (mock server, http tests, or async call config).
        let any_async_call = std::iter::once(&e2e_config.call)
            .chain(e2e_config.calls.values())
            .any(|c| c.r#async);
        let needs_tokio = needs_mock_server || needs_http_tests || any_async_call;

        // anyhow is needed when any fixture uses a `test_backend` arg: the generated
        // Rust trait-bridge stubs reference `anyhow::Error` in their method signatures
        // because sample_core plugin traits declare `-> Result<T, anyhow::Error>`.
        // Without this direct dependency the stubs fail to compile with E0433.
        let all_call_args_for_anyhow = std::iter::once(&e2e_config.call)
            .chain(e2e_config.calls.values())
            .flat_map(|c| c.args.iter())
            .any(|a| a.arg_type == "test_backend");
        let any_fixture_test_backend = groups
            .iter()
            .flat_map(|g| g.fixtures.iter())
            .filter(|f| !rust_skips(f, e2e_config))
            .any(|f| f.args.iter().any(|a| a.arg_type == "test_backend"));
        let needs_anyhow = all_call_args_for_anyhow || any_fixture_test_backend;

        // Emit `.cargo/config.toml` with an `[env]` block when `[e2e.env]`
        // is non-empty. Cargo's `[env]` table propagates these variables to
        // every test-binary process before any binding constructor runs,
        // with `force = false` so a parent shell can still override at
        // spawn time (setdefault semantics).
        if let Some(content) = render_cargo_config(&e2e_config.env) {
            files.push(GeneratedFile {
                path: output_base.join(".cargo").join("config.toml"),
                content,
                generated_header: false,
            });
        }

        // Per-category test files. Rendered before the manifest because the manifest has to
        // declare the crates these bodies name: the streaming collect recipe writes
        // `tokio_stream::` into any streaming body whether or not a mock server is involved, so
        // asking the emitted text is the only derivation that cannot disagree with it. ~keep
        let mut test_files = Vec::new();
        for group in groups {
            let fixtures: Vec<&Fixture> = group.fixtures.iter().filter(|f| !rust_skips(f, e2e_config)).collect();

            if fixtures.is_empty() {
                continue;
            }

            let filename = format!("{}_test.rs", sanitize_filename(&group.category));
            let content = render_test_file(
                &group.category,
                &fixtures,
                e2e_config,
                config,
                type_defs,
                enums,
                functions,
                &dep_name,
                needs_mock_server,
                // The executable suite ignores every fixture's docs client: its own
                // client must reach the mock server. ~keep
                None,
                false,
            );

            test_files.push(GeneratedFile {
                path: output_base.join("tests").join(filename),
                content,
                generated_header: true,
            });
        }
        let body_names = |path: &str| test_files.iter().any(|file| file.content.contains(path));
        let needs_tokio_stream = body_names(crate::e2e::codegen::streaming_assertions::RUST_STREAM_CRATE_PATH);
        let needs_tokio = needs_tokio || body_names("common::runtime()");
        let needs_serde_json = needs_serde_json || body_names(RUST_JSON_CRATE_PATH);

        let crate_version = resolve_crate_version(e2e_config).or_else(|| config.resolved_version());
        files.push(GeneratedFile {
            path: output_base.join("Cargo.toml"),
            content: render_cargo_toml(&CargoTomlInputs {
                crate_name: &crate_name,
                dep_name: &dep_name,
                crate_path: &crate_path,
                needs_serde_json,
                needs_mock_server,
                needs_mock_tls,
                needs_http_tests,
                needs_tokio,
                needs_tokio_stream,
                needs_tower_http,
                needs_anyhow,
                dep_mode: e2e_config.dep_mode,
                version: crate_version.as_deref(),
                features: &config.features,
            }),
            generated_header: true,
        });

        // Generate mock_server.rs when at least one fixture uses mock_response.
        if needs_mock_server {
            files.push(GeneratedFile {
                path: output_base.join("tests").join("mock_server.rs"),
                content: mock_server::render_mock_server_module_with(needs_mock_tls),
                generated_header: true,
            });
        }
        // common.rs backs `common::runtime()`, the shared multi-thread Tokio runtime every
        // async test blocks on — not only tests that also spawn a mock server — so it must
        // exist whenever any test in the crate is async. ~keep
        if needs_tokio {
            files.push(GeneratedFile {
                path: output_base.join("tests").join("common.rs"),
                content: if needs_mock_server {
                    render_common_module()
                } else {
                    mock_server::render_runtime_module()
                },
                generated_header: true,
            });
        }
        // Always generate standalone mock-server binary for cross-language e2e suites
        // when any fixture has http data (serves fixture responses for non-Rust tests).
        if needs_mock_server || needs_http_tests {
            files.push(GeneratedFile {
                path: output_base.join("src").join("main.rs"),
                content: mock_server::render_mock_server_binary_with(needs_mock_tls),
                generated_header: true,
            });
        }

        files.extend(test_files);

        Ok(files)
    }

    fn render_snippet_body(
        &self,
        fixture: &Fixture,
        e2e_config: &E2eConfig,
        config: &ResolvedCrateConfig,
        type_defs: &[crate::core::ir::TypeDef],
        enums: &[crate::core::ir::EnumDef],
    ) -> Result<String> {
        let session = super::SnippetRenderSession::new(type_defs, enums, &[], &[]);
        render_docs_snippet(fixture, e2e_config, config, &session)
    }

    forward_snippet_rendering!(render_docs_snippet);

    fn renders_client_config(&self) -> bool {
        true
    }

    fn language_name(&self) -> &'static str {
        "rust"
    }
}

/// The docs-snippet body, with the free-function registry the trait's IR-less
/// [`E2eCodegen::render_snippet_body`] arm cannot supply.
///
/// The session's function registry reaches only the presentation resolver, which anchors field facts at
/// the call's declared result type. `render_test_file` below still receives `&[]` deliberately:
/// widening what IT sees would change enum classification and argument lowering for every Rust
/// snippet, which is a different change from this one. ~keep
fn render_docs_snippet(
    fixture: &Fixture,
    e2e_config: &E2eConfig,
    config: &ResolvedCrateConfig,
    session: &super::SnippetRenderSession<'_>,
) -> Result<String> {
    let type_defs = session.type_defs();
    let enums = session.enums();
    let dep_name = resolve_crate_name(e2e_config, config).replace('-', "_");
    let mut call_fixture = fixture.docs_call_fixture();
    // A snippet shows the call once; repeating it and following it up are test behaviour. ~keep
    call_fixture.repeat = None;
    call_fixture.follow_up.clear();
    let expects_error = fixture
        .assertions
        .iter()
        .any(|assertion| assertion.assertion_type == "error");
    // Resolved before `assertions` is cleared below: a fixture with no hand-authored
    // `docs.shows`/`docs.presentation` falls back to showing the fields its own
    // `assertions` already name (see `presentation::default_operations_from_assertions`),
    // and that fallback has nothing to read once this function empties the list. ~keep
    //
    // Materialized into the fixture's own `docs.shows` first, so `has_docs_presentation()`
    // — the one question `test_file::test_function` asks before deciding whether the call
    // binds a named `result` and whether a `Result` return is unwrapped — sees the derived
    // operations too, not just hand-authored ones. Without it the emitter bound `let _ =`
    // while this snippet printed `result.<field>`. ~keep
    session.apply_derived_shows(&mut call_fixture, e2e_config, "rust");
    let presentation = session.resolve(&call_fixture, e2e_config, "rust");
    let call = e2e_config.resolve_call_for_fixture(
        call_fixture.call.as_deref(),
        &call_fixture.id,
        &call_fixture.resolved_category(),
        &call_fixture.tags,
        &call_fixture.input,
    );
    call_fixture.assertions.clear();
    call_fixture.mock_response = None;
    // Asked of the same oracle, on the same fixture state, that `test_file::test_function` will
    // ask a moment from now — the clearing above is deliberately already done, because streaming
    // auto-detection reads `assertions` and `mock_response` and would otherwise answer one thing
    // here and another there. ~keep
    let is_streaming =
        crate::e2e::codegen::streaming_assertions::resolve_is_streaming(&call_fixture, call.streaming_enabled());
    // A streaming call binds `stream` and then the drained `chunks`; `result_var` is never bound
    // in that body at all. So every result-rooted tail has to go: the field accessors (which have
    // no member to resolve against a `Vec` of chunks anyway) and the `match` an error fixture
    // renders. What the snippet shows instead is the collection the reader actually gets. ~keep
    let presentation = if is_streaming { Vec::new() } else { presentation };
    let expects_error = expects_error && !is_streaming;
    let result_var = if is_streaming {
        test_file::STREAMING_COLLECTED_VAR
    } else {
        call.effective_result_var()
    };
    let test_file = {
        let _span = tracing::trace_span!("snippet_call_body").entered();
        render_test_file(
            &fixture.resolved_category(),
            &[&call_fixture],
            e2e_config,
            config,
            type_defs,
            enums,
            &[],
            &dep_name,
            call_fixture.needs_mock_server(),
            fixture.docs_client(),
            expects_error,
        )
    };
    let (imports, body, is_async) = extract_rust_snippet(&test_file)?;
    let api_key_var = crate::e2e::fixture::FixtureEnv::api_key_var_or_default(fixture.env.as_ref());
    let body = body
        .into_iter()
        .map(|line| {
            line.replace(
                "\"test-key\".to_string()",
                &format!("std::env::var(\"{api_key_var}\").expect(\"{api_key_var} must be set\")"),
            )
        })
        .collect::<Vec<_>>();
    // An error fixture renders the `Result` through the template's `match`, which both
    // reports the failure and consumes the value — a second unconditional `println!`
    // of `result_var` would then reference a moved binding. ~keep
    let display_result = !expects_error && presentation.is_empty() && !call.returns_void;
    let body = if display_result && is_streaming {
        let rebound = bind_streaming_snippet_collection(&body.join("\n"), result_var);
        rebound.split('\n').map(str::to_string).collect::<Vec<_>>()
    } else {
        body.into_iter()
            .map(|line| {
                if display_result {
                    line.replacen("let _ =", &format!("let {result_var} ="), 1)
                } else {
                    line
                }
            })
            .collect::<Vec<_>>()
    };
    Ok(crate::e2e::template_env::render(
        "rust/snippet_body.rs.jinja",
        crate::alef_context! {
            imports => imports, body => body, is_async => is_async, presentation => presentation,
            display_result => display_result, result_var => result_var,
            expects_error => expects_error, returns_void => call.returns_void,
        },
    ))
}

fn bind_streaming_snippet_collection(body: &str, result_var: &str) -> String {
    let mut offset = 0;
    for line in body.split_inclusive('\n') {
        // ~keep A complete token prefix excludes matching text inside multiline literals/comments.
        if line.trim_start().starts_with("let _: Vec<_> =")
            && body[..offset].parse::<proc_macro2::TokenStream>().is_ok()
        {
            let binding = offset + line.len() - line.trim_start().len() + "let ".len();
            let mut rebound = body.to_string();
            rebound.replace_range(binding..binding + "_".len(), result_var);
            return rebound;
        }
        offset += line.len();
    }
    body.to_string()
}

/// The line every generated async test emits right after its signature to block the shared
/// process-wide runtime, instead of being declared `async fn` itself.
const BLOCK_ON_OPEN_LINE: &str = "common::runtime().block_on(async {";

fn extract_rust_snippet(rendered: &str) -> Result<(Vec<&str>, Vec<&str>, bool)> {
    let lines = rendered.lines().collect::<Vec<_>>();
    let signature = lines
        .iter()
        .position(|line| line.starts_with("fn test_"))
        .ok_or_else(|| anyhow::anyhow!("generated Rust test did not contain a fixture function"))?;
    let imports = lines[..signature]
        .iter()
        .copied()
        .filter(|line| line.starts_with("use ") && !line.contains("common::"))
        .collect();
    let function_end = find_function_end(&lines, signature + 1)
        .ok_or_else(|| anyhow::anyhow!("generated Rust fixture function was not closed"))?;
    // Every generated test now blocks the shared runtime via `common::runtime().block_on(async
    // { ... });` rather than being declared `async fn` itself — a wrapper meaningless in a
    // standalone doc snippet, which has no `common` module to call into. Strip it here and
    // recover the `is_async` signal it replaced on the function signature. ~keep
    let is_async = lines
        .get(signature + 1)
        .is_some_and(|line| line.trim_start() == BLOCK_ON_OPEN_LINE);
    let (body_start, body_end) = if is_async {
        (signature + 2, function_end - 1)
    } else {
        (signature + 1, function_end)
    };
    let body = lines[body_start..body_end]
        .iter()
        .copied()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect();
    Ok((imports, body, is_async))
}

/// Locate the line index of the `}` that closes the function whose body begins at `start`
/// (the line after the signature line, which itself contributed one unmatched `{`).
///
/// Tracks brace depth across `"..."` strings (with backslash escapes) and `r"..."` /
/// `r#"..."#` / `r##"..."##` raw strings (any number of hashes), and skips `//` line
/// comments, so a `}` embedded in a fixture's raw-string body — including one sitting alone
/// on its own line — is never mistaken for the function's closing brace.
///
/// ~keep: does not model block comments (`/* */`) or char literals (`'x'`); this codegen
/// path never emits either, so a full lexer would be unjustified complexity here.
fn find_function_end(lines: &[&str], start: usize) -> Option<usize> {
    #[derive(Clone, Copy)]
    enum State {
        Code,
        Str,
        RawStr(usize),
    }

    let mut depth: i32 = 1;
    let mut state = State::Code;

    for (offset, line) in lines[start..].iter().enumerate() {
        let chars: Vec<char> = line.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            match state {
                State::Code => {
                    if chars[i] == '/' && chars.get(i + 1) == Some(&'/') {
                        break; // rest of the line is a line comment
                    } else if chars[i] == '"' {
                        state = State::Str;
                    } else if let Some(hashes) = raw_string_open(&chars, i) {
                        state = State::RawStr(hashes);
                        i += 1 + hashes; // skip `r` and the hashes; loop's `i += 1` covers the opening quote
                    } else if chars[i] == '{' {
                        depth += 1;
                    } else if chars[i] == '}' {
                        depth -= 1;
                        if depth == 0 {
                            return Some(start + offset);
                        }
                    }
                }
                State::Str => {
                    if chars[i] == '\\' {
                        i += 1; // skip the escaped character
                    } else if chars[i] == '"' {
                        state = State::Code;
                    }
                }
                State::RawStr(hashes) => {
                    if chars[i] == '"' && raw_string_close_matches(&chars, i + 1, hashes) {
                        i += hashes; // skip the closing hashes; loop's `i += 1` covers the closing quote
                        state = State::Code;
                    }
                }
            }
            i += 1;
        }
    }
    None
}

/// If `chars[i..]` opens a raw string (`r"`, `r#"`, `r##"`, ...), return its hash count.
fn raw_string_open(chars: &[char], i: usize) -> Option<usize> {
    if chars.get(i) != Some(&'r') {
        return None;
    }
    let mut hashes = 0;
    while chars.get(i + 1 + hashes) == Some(&'#') {
        hashes += 1;
    }
    if chars.get(i + 1 + hashes) == Some(&'"') {
        Some(hashes)
    } else {
        None
    }
}

/// True when `chars[from..]` has at least `hashes` consecutive `#` characters, i.e. a raw
/// string opened with `hashes` hashes closes at the `"` immediately preceding `from`.
fn raw_string_close_matches(chars: &[char], from: usize, hashes: usize) -> bool {
    (0..hashes).all(|offset| chars.get(from + offset) == Some(&'#'))
}

// ---------------------------------------------------------------------------
// Config resolution helpers
// ---------------------------------------------------------------------------

fn resolve_crate_name(_e2e_config: &E2eConfig, config: &ResolvedCrateConfig) -> String {
    // Always use the Cargo package name (with hyphens) from alef.toml [crate].
    // The `crate_name` override in [e2e.call.overrides.rust] is for the Rust
    // import identifier, not the Cargo package name.
    config.name.clone()
}

fn resolve_crate_path(e2e_config: &E2eConfig, crate_name: &str) -> String {
    e2e_config
        .resolve_package("rust")
        .and_then(|p| p.path.clone())
        .unwrap_or_else(|| format!("../../crates/{crate_name}"))
}

fn resolve_crate_version(e2e_config: &E2eConfig) -> Option<String> {
    e2e_config.resolve_package("rust").and_then(|p| p.version.clone())
}

/// Build a minimal `MethodDef` for use in unit tests.
#[cfg(test)]
fn make_fixture(id: &str, input: serde_json::Value) -> crate::e2e::fixture::Fixture {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "description": "test fixture",
        "input": input,
        "assertions": []
    }))
    .expect("minimal fixture JSON must parse")
}

#[cfg(test)]
fn test_method(
    name: &str,
    return_type: crate::core::ir::TypeRef,
    is_async: bool,
    error_type: Option<&str>,
) -> crate::core::ir::MethodDef {
    crate::core::ir::MethodDef {
        name: name.to_string(),
        params: Vec::new(),
        return_type,
        original_return_type: None,
        is_async,
        is_static: false,
        error_type: error_type.map(str::to_string),
        doc: String::new(),
        receiver: Some(crate::core::ir::ReceiverKind::Ref),
        cfg: None,
        sanitized: false,
        trait_source: None,
        returns_ref: false,
        returns_cow: false,
        return_newtype_wrapper: None,
        has_default_impl: false,
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    }
}
