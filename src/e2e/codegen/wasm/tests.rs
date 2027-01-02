use super::*;

#[test]
fn test_setup_ts_no_duplicate_imports() {
    // Test that setup.ts with file_setup does not emit duplicate imports.
    // Both createRequire and fileURLToPath should appear exactly once.
    let setup = render_setup(
        "fixtures",
        true,
        "@sample_core/wasm",
        &std::collections::BTreeMap::new(),
    );

    let create_require_count = setup.matches("import { createRequire }").count();
    let file_url_to_path_count = setup.matches("import { fileURLToPath }").count();
    let read_file_sync_count = setup.matches("readFileSync").count();
    let path_imports_count = setup.matches("import { dirname, join }").count();

    assert_eq!(create_require_count, 1, "createRequire should be imported exactly once");
    assert_eq!(
        file_url_to_path_count, 1,
        "fileURLToPath should be imported exactly once"
    );
    assert!(read_file_sync_count >= 2, "readFileSync should be imported and used"); // one import, multiple uses
    assert_eq!(path_imports_count, 1, "dirname, join should be imported exactly once");

    // Verify consolidated imports are at the top.
    let first_import = setup.find("import {").expect("should have imports");
    let first_patch_comment = setup.find("// Patch CommonJS").expect("should have patch comment");
    assert!(
        first_import < first_patch_comment,
        "all imports should come before the patch comment"
    );
}

#[test]
fn test_package_json_includes_node_options_memory_cap() {
    // NODE_OPTIONS=--max-old-space-size=4096 caps V8 heap to 4GB to prevent OOM
    // on WASM e2e tests when compiling large WASM modules.
    let pkg_json = render_package_json(
        "@test/wasm",
        "pkg",
        "0.1.0",
        crate::e2e::config::DependencyMode::Local,
        None,
    );

    assert!(
        pkg_json.contains("NODE_OPTIONS=--max-old-space-size=4096"),
        "package.json test script must include NODE_OPTIONS memory cap; got:\n{pkg_json}"
    );
    assert!(
        pkg_json.contains("\"test\": \"NODE_OPTIONS=--max-old-space-size=4096 vitest run\""),
        "NODE_OPTIONS must be part of the test script; got:\n{pkg_json}"
    );
    assert!(
        pkg_json.contains("\"node\": \">= 22\""),
        "package.json must require Node 22 or newer; got:\n{pkg_json}"
    );
}

#[test]
fn test_package_json_registry_release_uses_exact_pin() {
    let pkg_json = render_package_json(
        "@test/wasm",
        "pkg",
        "1.2.3",
        crate::e2e::config::DependencyMode::Registry,
        None,
    );
    assert!(
        pkg_json.contains("\"1.2.3\""),
        "registry release pin must be exact (no range operator); got:\n{pkg_json}"
    );
    assert!(
        !pkg_json.contains("\"^1.2.3\""),
        "must not add a caret range; got:\n{pkg_json}"
    );
}

#[test]
fn test_package_json_local_uses_wasm_pack_nodejs_output() {
    // wasm-pack build --target nodejs --out-dir pkg/nodejs writes the only
    // npm-consumable package (its own package.json with main/types); the
    // parent pkg/ dir has none, so the local dependency must point at
    // pkg/nodejs specifically. It uses `link:` rather than `file:` because that
    // directory is gitignored build output: `file:` makes pnpm read the target during
    // resolution, so `pnpm install --lockfile-only` failed in a clean checkout and the
    // wasm lock could never be refreshed. ~keep
    let rendered = render_package_json(
        "@example/sample-wasm",
        "crates/sample-wasm/pkg/nodejs",
        "1.2.3",
        crate::e2e::config::DependencyMode::Local,
        None,
    );

    assert!(
        rendered.contains("\"@example/sample-wasm\": \"link:crates/sample-wasm/pkg/nodejs\""),
        "local dependency must link wasm-pack's nodejs target output: {rendered}"
    );
}

#[test]
fn test_package_json_registry_prerelease_uses_exact_pin() {
    let pkg_json = render_package_json(
        "@test/wasm",
        "pkg",
        "3.6.0-rc.1",
        crate::e2e::config::DependencyMode::Registry,
        None,
    );
    assert!(
        pkg_json.contains("\"3.6.0-rc.1\""),
        "registry pre-release pin must be exact (no range operator); got:\n{pkg_json}"
    );
    assert!(
        !pkg_json.contains("\"^3.6.0-rc.1\""),
        "must not add a caret range; got:\n{pkg_json}"
    );
}

#[test]
fn test_package_json_registry_already_prefixed_passes_through() {
    // When alef.toml's [crates.e2e.registry.packages.wasm] version field already
    // includes a semver range operator (`^3.6.0-rc.1`), the codegen must use it
    // verbatim — prepending another `^` produces a double-prefix bug.
    let pkg_json = render_package_json(
        "@test/wasm",
        "pkg",
        "^3.6.0-rc.1",
        crate::e2e::config::DependencyMode::Registry,
        None,
    );
    assert!(
        pkg_json.contains("\"^3.6.0-rc.1\""),
        "already-prefixed input must pass through verbatim; got:\n{pkg_json}"
    );
    assert!(
        !pkg_json.contains("^^"),
        "must not double the `^` prefix; got:\n{pkg_json}"
    );
}

#[test]
fn render_setup_emits_e2e_env_assignments_alphabetically() {
    // Test that env vars are emitted as `process.env.KEY ??= "VALUE";`
    // assignments, sorted alphabetically by key.

    // Test with non-empty env map
    let mut env = std::collections::BTreeMap::new();
    env.insert("ZEBRA".to_string(), "last_alphabetically".to_string());
    env.insert("APPLE".to_string(), "first_alphabetically".to_string());
    env.insert("SAMPLE_ALLOW_PRIVATE_NETWORK".to_string(), "true".to_string());

    let setup = render_setup("fixtures", true, "@sample_core/wasm", &env);

    // Verify all env keys are present
    assert!(
        setup.contains("process.env.APPLE ??= \"first_alphabetically\";"),
        "APPLE env var should be emitted, got:\n{setup}"
    );
    assert!(
        setup.contains("process.env.SAMPLE_ALLOW_PRIVATE_NETWORK ??= \"true\";"),
        "SAMPLE_ALLOW_PRIVATE_NETWORK env var should be emitted, got:\n{setup}"
    );
    assert!(
        setup.contains("process.env.ZEBRA ??= \"last_alphabetically\";"),
        "ZEBRA env var should be emitted, got:\n{setup}"
    );

    // Verify alphabetical order: APPLE < SAMPLE < ZEBRA
    let apple_idx = setup.find("APPLE").expect("APPLE should be present");
    let sample_idx = setup.find("SAMPLE").expect("SAMPLE should be present");
    let zebra_idx = setup.find("ZEBRA").expect("ZEBRA should be present");
    assert!(
        apple_idx < sample_idx && sample_idx < zebra_idx,
        "env vars must be sorted alphabetically; got positions: APPLE={}, SAMPLE={}, ZEBRA={}",
        apple_idx,
        sample_idx,
        zebra_idx
    );

    // Verify env block appears after imports but before wasm init
    let imports_end = setup
        .find("import { dirname, join }")
        .expect("imports should be present");
    let env_block = setup.find("process.env.APPLE").expect("env block should be present");
    let wasm_init = setup
        .find("// Pre-initialize the wasm")
        .expect("wasm init should be present");
    assert!(
        imports_end < env_block && env_block < wasm_init,
        "env block must come after imports and before wasm init"
    );

    // Test with empty env map — should emit no env block
    let empty_setup = render_setup(
        "fixtures",
        true,
        "@sample_core/wasm",
        &std::collections::BTreeMap::new(),
    );
    assert!(
        !empty_setup.contains("process.env."),
        "empty env map should not emit any env assignments, got:\n{empty_setup}"
    );
}

#[test]
fn render_wasm_excluded_category_emits_named_skip_cases_with_reasons() {
    // When every fixture in a category is excluded for wasm (e.g. the whole
    // `visitor` category), the generator must not silently drop the category —
    // it emits a placeholder suite naming each excluded fixture and its reason.
    let reasons = vec![
        (
            "visitor_skip_heading".to_string(),
            "WASM visitor bridge not yet exposed via @xberg-io/html-to-markdown-wasm public API".to_string(),
        ),
        (
            "visitor_custom_output".to_string(),
            "excluded for wasm e2e generation".to_string(),
        ),
    ];
    let content = render_wasm_excluded_category("visitor", &reasons);

    assert!(
        content.contains("describe(\"visitor\""),
        "must name the category:\n{content}"
    );
    assert!(
        content.contains("it.skip(\"visitor_skip_heading\""),
        "must name each excluded fixture as a skipped case:\n{content}"
    );
    assert!(
        content.contains("it.skip(\"visitor_custom_output\""),
        "must name each excluded fixture as a skipped case:\n{content}"
    );
    assert!(
        content.contains("WASM visitor bridge not yet exposed"),
        "must surface the per-fixture skip reason:\n{content}"
    );
}

#[test]
fn real_generator_preserves_error_registry_for_variant_and_message_assertions() {
    let errors = vec![crate::core::ir::ErrorDef {
        exception_base: None,
        name: "ApiError".into(),
        rust_path: "lib::ApiError".into(),
        original_rust_path: String::new(),
        variants: vec![crate::core::ir::ErrorVariant {
            name: "Authentication".into(),
            error_code: Some(100),
            ..Default::default()
        }],
        doc: String::new(),
        methods: vec![],
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    }];
    let fixtures = [Some("Authentication"), Some("invalid (key)"), None]
        .into_iter()
        .enumerate()
        .map(|(index, value)| Fixture {
            id: format!("error_{index}"),
            category: Some("errors".into()),
            input: serde_json::json!({}),
            assertions: vec![crate::e2e::fixture::Assertion {
                assertion_type: "error".into(),
                value: value.map(|value| serde_json::json!(value)),
                ..Default::default()
            }],
            ..Default::default()
        })
        .collect();
    let mut config = E2eConfig::default();
    config.call.function = "doThing".into();
    let files = WasmCodegen
        .generate(
            &[FixtureGroup {
                category: "errors".into(),
                fixtures,
            }],
            &config,
            &ResolvedCrateConfig::default(),
            &[],
            &[],
            &[],
            &errors,
        )
        .expect("generate WASM suite");
    let output = &files
        .iter()
        .find(|file| file.path.ends_with("errors.test.ts"))
        .expect("error suite")
        .content;
    assert_eq!(output.matches("it(\"error_").count(), 3, "{output}");
    assert_eq!(output.matches("}).rejects.toThrow();").count(), 1, "{output}");
    assert_eq!(output.matches("toSatisfy").count(), 1, "{output}");
    assert!(
        output.contains("}).rejects.toEqual(expect.objectContaining({ kind: \"Authentication\" }));"),
        "{output}"
    );
    assert!(!output.contains("/Authentication/"), "{output}");
    assert!(output.contains(r"/invalid \(key\)/.test(_message)"), "{output}");
}

#[test]
fn render_setup_reports_init_skip_without_console() {
    let setup = render_setup(
        "fixtures",
        false,
        "@sample_core/wasm",
        &std::collections::BTreeMap::new(),
    );
    assert!(!setup.contains("console."), "setup must not call console: {setup}");
    assert!(
        setup.contains("process.stderr.write(`[alef wasm setup] init skipped:"),
        "{setup}"
    );
}

#[test]
fn node_globals_used_by_the_suite_are_declared_and_typed() {
    let package = render_package_json(
        "@sample_core/wasm",
        "../../pkg/nodejs",
        "0.1.0",
        crate::e2e::config::DependencyMode::Local,
        None,
    );
    let package: serde_json::Value = serde_json::from_str(&package).expect("package.json");
    assert_eq!(package["devDependencies"]["@types/node"], tv::npm::TYPES_NODE);

    let tsconfig: serde_json::Value = serde_json::from_str(&render_tsconfig()).expect("tsconfig.json");
    assert_eq!(tsconfig["compilerOptions"]["types"], serde_json::json!(["node"]));
}

/// `alef test --e2e --coverage` runs Vitest's V8 provider, which has to match Vitest's version.
#[test]
fn the_package_json_declares_the_coverage_provider_in_vitest_s_version() {
    let dev = |content: &str| {
        let parsed: serde_json::Value = serde_json::from_str(content).expect("package.json");
        let value = |name: &str| parsed["devDependencies"][name].as_str().map(str::to_string);
        (value("vitest"), value("@vitest/coverage-v8"))
    };
    let mode = crate::e2e::config::DependencyMode::Local;
    let rendered = super::render_package_json("pkg", "../pkg", "1.0.0", mode, None);

    let (vitest, coverage) = dev(&rendered);
    assert!(vitest.is_some());
    assert_eq!(coverage, vitest);

    let raised = rendered.replacen(
        &format!("\"vitest\": \"{}\"", vitest.expect("vitest")),
        "\"vitest\": \"^9.0.0\"",
        1,
    );
    assert_eq!(
        dev(&super::coverage_provider_follows_vitest(raised, None)).1.as_deref(),
        Some("^9.0.0")
    );
}
