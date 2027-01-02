//! Regression tests for Zig e2e build.zig correctness on Zig 0.16+.
//!
//! Zig 0.16's `b.addTest(.{...})` defaults `use_llvm` to `null`, which lets
//! the compiler pick the self-hosted backend on aarch64-linux for Debug builds.
//! The self-hosted backend emits the test binary at a different cache path than
//! the `addRunArtifact` step computes via `getEmittedBin()`, so every run fails
//! with:
//!
//! ```text
//! error: failed to spawn and capture stdio from
//!     ./../e2e/zig/.zig-cache/o/<hash>/<test>_test: FileNotFound
//! ```
//!
//! even though the compile step reports success. The previous fix that pinned
//! a unique `.name = "<test>_test"` per test (see `zig_addtest_name.rs`) was
//! necessary to avoid cache collisions but not sufficient on aarch64-linux.
//!
//! Zig 0.16+ also stopped copying test binaries into `zig-out/bin/` even when
//! `addInstallArtifact` is invoked, so the earlier "install + run.dependOn
//! (install)" workaround that materialised an absolute spawn path is no longer
//! viable — every test now fails with `FileNotFound` against the would-be
//! `zig-out/bin/<name>` path. The current fix is to:
//!
//!   1. Pin every `addTest` to `.use_llvm = true` so the LLVM backend is used
//!      regardless of host arch (LLVM is already the default on x86_64).
//!   2. Run the binary via `addRunArtifact` (no `addInstallArtifact` — Zig
//!      0.16+ no longer copies test binaries to `zig-out/bin/`).
//!   3. Emit `setCwd(b.path("../../test_documents"))` ONLY when at least one
//!      fixture uses a `file_path` or `bytes` arg. Consumers whose fixtures are
//!      mock-server-only (e.g. demo_crawler) have no `test_documents/` directory;
//!      calling `setCwd` for them causes the OS `chdir(2)` to return ENOENT
//!      before the binary is even exec'd, surfacing as `FileNotFound` in the
//!      Zig build output even though the compile step succeeded.

use alef::core::config::NewAlefConfig;
use alef::e2e::codegen::E2eCodegen;
use alef::e2e::codegen::zig::ZigE2eCodegen;
use alef::e2e::fixture::{Assertion, Fixture, FixtureGroup, MockResponse};

/// Config for a mock-server-only consumer (no file_path / bytes args).
/// Represents demo_crawler-style: all fixtures reach a URL, no local files.
const CONFIG_TOML: &str = r#"
[workspace]
languages = ["zig"]

[[crates]]
name = "demo_crawler"
sources = ["src/lib.rs"]

[crates.e2e]
fixtures = "fixtures"
output = "e2e"

[crates.e2e.call]
function = "scrape"
module = "demo_crawler"
result_var = "result"
async = false
returns_result = true
args = [
  { name = "url", field = "url", type = "string" },
]
"#;

/// Config for a file-reading consumer (has file_path args).
/// Represents file-backed fixtures that read PDF/image files from test_documents/.
const CONFIG_TOML_FILE: &str = r#"
[workspace]
languages = ["zig"]

[[crates]]
name = "sample_crate"
sources = ["src/lib.rs"]

[crates.e2e]
fixtures = "fixtures"
output = "e2e"

[crates.e2e.call]
function = "extract"
module = "sample_crate"
result_var = "result"
async = false
returns_result = true
args = [
  { name = "path", field = "path", type = "file_path" },
]
"#;

fn fixture_for(category: &str, id: &str) -> Fixture {
    Fixture {
        follow_up: Vec::new(),
        repeat: None,
        docs: None,
        requirements: Vec::new(),
        id: id.to_string(),
        category: Some(category.to_string()),
        description: format!("{category} fixture {id}"),
        tags: Vec::new(),
        skip: None,
        env: None,
        setup: Vec::new(),
        call: None,
        input: serde_json::json!({ "url": "https://example.com" }),
        mock_response: Some(MockResponse {
            status: 200,
            body: Some(serde_json::Value::String("<html></html>".to_string())),
            stream_chunks: None,
            headers: std::collections::BTreeMap::new(),
            delay_ms: None,
            stream_chunk_delay_ms: None,
        }),
        visitor: None,
        args: Vec::new(),
        assertion_recipes: Vec::new(),
        assertions: vec![Assertion {
            skip: None,
            assertion_type: "not_error".to_string(),
            field: None,
            value: None,
            values: None,
            method: None,
            check: None,
            args: None,
            return_type: None,
        }],
        source: format!("{category}.json"),
        http: None,
        asyncapi: None,
        websocket: None,
        client_options: None,
        preserve_input_urls: false,
        config: None,
    }
}

fn fixture_for_file(category: &str, id: &str) -> Fixture {
    Fixture {
        follow_up: Vec::new(),
        repeat: None,
        docs: None,
        requirements: Vec::new(),
        id: id.to_string(),
        category: Some(category.to_string()),
        description: format!("{category} fixture {id}"),
        tags: Vec::new(),
        skip: None,
        env: None,
        setup: Vec::new(),
        call: None,
        input: serde_json::json!({ "path": "pdf/sample.pdf" }),
        mock_response: None,
        visitor: None,
        args: Vec::new(),
        assertion_recipes: Vec::new(),
        assertions: vec![Assertion {
            skip: None,
            assertion_type: "not_error".to_string(),
            field: None,
            value: None,
            values: None,
            method: None,
            check: None,
            args: None,
            return_type: None,
        }],
        source: format!("{category}.json"),
        http: None,
        asyncapi: None,
        websocket: None,
        client_options: None,
        preserve_input_urls: false,
        config: None,
    }
}

fn render_build_zig(groups: Vec<FixtureGroup>) -> String {
    let cfg: NewAlefConfig = toml::from_str(CONFIG_TOML).expect("config parses");
    let resolved = cfg.clone().resolve().expect("resolves").remove(0);
    let e2e = cfg.crates[0].e2e.clone().expect("e2e config");
    let files = ZigE2eCodegen
        .generate(&groups, &e2e, &resolved, &[], &[], &[], &[])
        .expect("generation succeeds");
    files
        .iter()
        .find(|f| f.path.file_name().is_some_and(|n| n == "build.zig"))
        .expect("build.zig generated")
        .content
        .clone()
}

fn render_build_zig_file(groups: Vec<FixtureGroup>) -> String {
    let cfg: NewAlefConfig = toml::from_str(CONFIG_TOML_FILE).expect("config parses");
    let resolved = cfg.clone().resolve().expect("resolves").remove(0);
    let e2e = cfg.crates[0].e2e.clone().expect("e2e config");
    let files = ZigE2eCodegen
        .generate(&groups, &e2e, &resolved, &[], &[], &[], &[])
        .expect("generation succeeds");
    files
        .iter()
        .find(|f| f.path.file_name().is_some_and(|n| n == "build.zig"))
        .expect("build.zig generated")
        .content
        .clone()
}

#[test]
fn every_add_test_block_sets_use_llvm_true() {
    let groups = vec![
        FixtureGroup {
            category: "redirect".to_string(),
            fixtures: vec![fixture_for("redirect", "follows_301")],
        },
        FixtureGroup {
            category: "cookies".to_string(),
            fixtures: vec![fixture_for("cookies", "per_domain")],
        },
        FixtureGroup {
            category: "robots".to_string(),
            fixtures: vec![fixture_for("robots", "disallow_path")],
        },
    ];
    let content = render_build_zig(groups);

    let add_test_count = content.matches("b.addTest(.{").count();
    assert!(
        add_test_count >= 3,
        "expected at least three addTest blocks for three fixture groups:\n{content}"
    );
    // Checked block by block: other artifacts (the mock-server launcher) set it too. ~keep
    for block in content.split("b.addTest(.{").skip(1) {
        let block = &block[..block.find("});").expect("addTest block is closed")];
        assert!(
            block.contains(".use_llvm = true,"),
            "every addTest block must set .use_llvm = true:\n{block}\nin:\n{content}"
        );
    }
}

#[test]
fn every_test_artifact_runs_via_addrunartifact_directly() {
    let groups = vec![
        FixtureGroup {
            category: "redirect".to_string(),
            fixtures: vec![fixture_for("redirect", "follows_301")],
        },
        FixtureGroup {
            category: "cookies".to_string(),
            fixtures: vec![fixture_for("cookies", "per_domain")],
        },
    ];
    let content = render_build_zig(groups);

    assert!(
        !content.contains("addInstallArtifact"),
        "build.zig must not call addInstallArtifact for test artifacts \
         (Zig 0.16+ does not copy test binaries to zig-out/bin/):\n{content}"
    );
    assert!(
        !content.contains("getInstallStep"),
        "build.zig must not register test artifacts under getInstallStep:\n{content}"
    );

    // The coverage helper sets the directory of `opt`, not of a test run. ~keep
    assert!(
        !content.contains(".setCwd(b.path("),
        "build.zig must NOT emit setCwd for mock-server-only consumers \
         that have no test_documents/ directory:\n{content}"
    );

    // These fixtures need the mock server, so the run step executes the launcher, which is handed
    // the test artifact itself rather than an installed copy. ~keep
    let run_step = "const redirect_run = b.addRunArtifact(mock_server_launcher);";
    let artifact_arg = "redirect_run.addArtifactArg(redirect_tests);";
    let depend = "test_step.dependOn(&redirect_run.step);";
    let position = |needle: &str| {
        content
            .find(needle)
            .unwrap_or_else(|| panic!("missing `{needle}` in:\n{content}"))
    };
    assert!(
        position("const redirect_tests = alefCovered(b, coverage, b.addTest(") < position(run_step)
            && position(run_step) < position(artifact_arg)
            && position(artifact_arg) < position(depend),
        "expected addTest -> addRunArtifact -> addArtifactArg -> test_step.dependOn(run) order:\n{content}"
    );
}

#[test]
fn set_cwd_emitted_only_for_file_fixture_consumers() {
    let groups_file = vec![FixtureGroup {
        category: "smoke".to_string(),
        fixtures: vec![fixture_for_file("smoke", "pdf_basic")],
    }];
    let content_file = render_build_zig_file(groups_file);
    assert!(
        content_file.contains(".setCwd(b.path(\"../../test_documents\"));"),
        "build.zig for file-fixture consumer must emit setCwd pointing at \
         test_documents/:\n{content_file}"
    );

    let groups_mock = vec![FixtureGroup {
        category: "scrape".to_string(),
        fixtures: vec![fixture_for("scrape", "basic_html")],
    }];
    let content_mock = render_build_zig(groups_mock);
    assert!(
        !content_mock.contains(".setCwd(b.path("),
        "build.zig for mock-server-only consumer must NOT emit setCwd \
         (no test_documents/ directory exists):\n{content_mock}"
    );
}
