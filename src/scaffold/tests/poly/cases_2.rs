use super::*;

#[test]
fn poly_toml_uncomment_table_emitted_with_snake_case_keys() {
    let config = test_config_with_workspace_toml(
        r#"[workspace.poly.uncomment]
enabled = true
remove-todos = true
remove-fixme = false
remove-docs = true
use-default-ignores = false
preserve-patterns = ["SAFETY:", "allow("]
"#,
    );
    let api = test_api();
    let files = scaffold(&api, &config, &[Language::Python]).unwrap();
    let c = &poly_toml(&files).content;

    assert!(c.contains("[engines.uncomment]\n"), "uncomment table must be emitted");
    assert!(c.contains("enabled = true\n"), "enabled key must render");
    assert!(c.contains("remove_todos = true\n"), "remove_todos snake_case key");
    assert!(c.contains("remove_fixme = false\n"), "remove_fixme snake_case key");
    assert!(c.contains("remove_docs = true\n"), "remove_docs snake_case key");
    assert!(
        c.contains("use_default_ignores = false\n"),
        "use_default_ignores snake_case key"
    );
    assert!(c.contains("\"SAFETY:\","), "preserve_patterns entries must render");
    assert!(c.contains("\"allow(\","), "second preserve_patterns entry must render");

    assert!(!c.contains("remove-todos"), "must not leak kebab-case keys");
    assert!(!c.contains("use-default-ignores"), "must not leak kebab-case keys");

    let uncomment_pos = c.find("[engines.uncomment]").expect("uncomment present");
    let per_file_pos = c.find("[per_file_ignores]").expect("per-file-ignores present");
    assert!(
        uncomment_pos < per_file_pos,
        "[engines.uncomment] must precede [per_file_ignores]"
    );
}

#[test]
fn poly_toml_uncomment_empty_table_fills_poly_defaults() {
    let config = test_config_with_workspace_toml("[workspace.poly.uncomment]\n");
    let api = test_api();
    let files = scaffold(&api, &config, &[Language::Python]).unwrap();
    let c = &poly_toml(&files).content;

    assert!(
        c.contains("[engines.uncomment]\n"),
        "empty table still emits [engines.uncomment]"
    );
    assert!(c.contains("enabled = true\n"), "enabled defaults true");
    assert!(
        c.contains("use_default_ignores = true\n"),
        "use_default_ignores defaults true"
    );
    assert!(c.contains("remove_todos = false\n"), "remove_todos defaults false");
    assert!(c.contains("preserve_patterns = []\n"), "empty preserve_patterns -> []");
}

#[test]
fn poly_toml_omits_shell_formatter_table_by_default() {
    let config = test_config();
    let api = test_api();
    let files = scaffold(&api, &config, &[Language::Python]).unwrap();
    let c = &poly_toml(&files).content;

    assert!(
        !c.contains("[engines.shfmt.format]"),
        "no [engines.shfmt.format] table when [workspace.poly.shell-formatter] is absent; got:\n{c}"
    );
}

#[test]
fn poly_toml_shell_formatter_table_emitted_when_configured() {
    let config = test_config_with_workspace_toml(
        r#"[workspace.poly.shell-formatter]
enabled = true
indent-width = 2
"#,
    );
    let api = test_api();
    let files = scaffold(&api, &config, &[Language::Python]).unwrap();
    let c = &poly_toml(&files).content;

    assert!(
        c.contains("[engines.shfmt.format]\nenabled = true\nindent_width = 2\n"),
        "shell formatter table must be emitted with the configured indent_width; got:\n{c}"
    );
}

#[test]
fn poly_toml_file_safety_exclude_defaults_to_shared_excludes() {
    let config = test_config();
    let api = test_api();
    let files = scaffold(&api, &config, &[Language::Python]).unwrap();
    let c = &poly_toml(&files).content;

    let array_body = |key: &str| -> String {
        let start = c.find(key).unwrap_or_else(|| panic!("{key} present"));
        let rel_end = c[start..].find("] }").expect("builtin array close");
        c[start + key.len()..start + rel_end + 3].to_string()
    };
    assert_eq!(
        array_body("lint = { exclude ="),
        array_body("file_safety = { exclude ="),
        "file_safety exclude must match lint's when no file-safety-exclude is set"
    );
}

#[test]
fn poly_toml_file_safety_exclude_only_appends_to_file_safety() {
    let config = test_config_with_poly(r#"file-safety-exclude = ["crates/*/src/lib.rs", "**/inner.rs"]"#);
    let api = test_api();
    let files = scaffold(&api, &config, &[Language::Python]).unwrap();
    let c = &poly_toml(&files).content;

    let builtin_region = |key: &str| -> &str {
        let start = c.find(key).unwrap_or_else(|| panic!("{key} present"));
        let rel_end = c[start..].find("] }").expect("builtin array close");
        &c[start..start + rel_end + 3]
    };

    let fs_region = builtin_region("file_safety = { exclude =");
    assert!(
        fs_region.contains("\"crates/*/src/lib.rs\","),
        "file-safety-exclude glob must appear in file_safety builtin"
    );
    assert!(
        fs_region.contains("\"**/inner.rs\","),
        "second file-safety-exclude glob must appear in file_safety builtin"
    );
    assert!(
        fs_region.contains("\"**/target/**\","),
        "default file_safety excludes preserved"
    );

    let discovery_pos = c.find("[discovery]").expect("discovery present");
    let hooks_pos = c.find("[hooks]").expect("hooks present");
    let discovery_region = &c[discovery_pos..hooks_pos];
    assert!(
        !discovery_region.contains("crates/*/src/lib.rs"),
        "file-safety-exclude glob must NOT appear in [discovery]"
    );

    let lint_region = builtin_region("lint = { exclude =");
    assert!(
        !lint_region.contains("crates/*/src/lib.rs"),
        "file-safety-exclude glob must NOT be in lint builtin"
    );
    let fmt_region = builtin_region("fmt = { exclude =");
    assert!(
        !fmt_region.contains("crates/*/src/lib.rs"),
        "file-safety-exclude glob must NOT be in fmt builtin"
    );
}

#[test]
fn poly_toml_typos_entries_are_alphabetically_ordered() {
    let config = test_config_with_workspace_toml(
        r#"[workspace.poly.typos.extend-words]
zensical = "zensical"
arange = "arange"
flate = "flate"
"#,
    );
    let api = test_api();
    let files = scaffold(&api, &config, &[Language::Python]).unwrap();
    let c = &poly_toml(&files).content;

    let arange_pos = c.find("arange =").expect("arange entry present");
    let flate_pos = c.find("flate =").expect("flate entry present");
    let zensical_pos = c.find("zensical =").expect("zensical entry present");
    assert!(arange_pos < flate_pos, "arange must come before flate (alphabetical)");
    assert!(
        flate_pos < zensical_pos,
        "flate must come before zensical (alphabetical)"
    );
}

#[test]
fn poly_toml_enables_clang_format_and_ships_config_for_ffi() {
    let config = test_config();
    let files = scaffold_poly_config(&config, &[Language::Ffi]);
    let poly = files
        .iter()
        .find(|f| f.path.to_str() == Some("poly.toml"))
        .expect("poly.toml emitted");
    assert!(
        poly.content.contains("[tools.clang-format]") && poly.content.contains("enabled = true"),
        "an FFI target must enable poly's clang-format catalog tool so cbindgen headers format; got:\n{}",
        poly.content
    );
    // The whole document, with the tools table, must still be valid TOML.
    toml::from_str::<toml::Value>(&poly.content).expect("poly.toml with [tools.clang-format] must parse");

    let clang = files
        .iter()
        .find(|f| f.path.to_str() == Some(".clang-format"))
        .expect("an FFI target must ship a canonical .clang-format");
    assert!(
        clang.generated_header,
        ".clang-format must be alef-managed (overwritten every run to keep the C style uniform)"
    );
    assert!(
        clang.content.contains("BasedOnStyle: LLVM") && clang.content.contains("IndentWidth: 4"),
        "shipped .clang-format must carry the canonical LLVM/4-space style; got:\n{}",
        clang.content
    );
}

#[test]
fn poly_toml_omits_clang_format_without_ffi() {
    let config = test_config();
    let files = scaffold_poly_config(&config, &[Language::Python, Language::Node]);
    let poly = files
        .iter()
        .find(|f| f.path.to_str() == Some("poly.toml"))
        .expect("poly.toml emitted");
    assert!(
        !poly.content.contains("[tools.clang-format]"),
        "no clang-format tool table without an FFI/C-header target; got:\n{}",
        poly.content
    );
    assert!(
        !files.iter().any(|f| f.path.to_str() == Some(".clang-format")),
        "no .clang-format must be shipped without an FFI target"
    );
}

/// Repos whose CI installs only a subset of toolchains need `poly lint` to skip its
/// whole-project phase. Without a knob in `alef.toml`, that setting can only be hand-written into
/// the generated `poly.toml`, where the next scaffold run silently drops it again.
#[test]
fn emits_workspace_run_never_when_lint_workspace_is_false() {
    let config = test_config_with_poly("lint-workspace = false");
    let api = test_api();
    let files = scaffold(&api, &config, &[Language::Python]).unwrap();

    let content = &poly_toml(&files).content;
    assert!(
        content.contains("[workspace]\nrun = \"never\"\n"),
        "poly.toml must carry the configured [workspace] run setting, got:\n{content}"
    );
    assert!(!content.contains("[lint]"), "no v1 [lint] table, got:\n{content}");
    let parsed: toml::Value = toml::from_str(content).expect("emitted poly.toml must be valid TOML");
    assert_eq!(parsed["workspace"]["run"].as_str(), Some("never"));
}

/// The default leaves poly's own whole-project default in force: no `[workspace]` table at all.
#[test]
fn omits_workspace_table_when_not_configured() {
    let config = test_config();
    let api = test_api();
    let files = scaffold(&api, &config, &[Language::Python]).unwrap();

    let content = &poly_toml(&files).content;
    assert!(
        !content.contains("[workspace]"),
        "poly.toml must not emit a [workspace] table by default, got:\n{content}"
    );
}

#[test]
fn poly_toml_file_safety_jobs_keep_unset_and_empty_keys_apart() {
    let config = test_config_with_poly(
        r#"
[[workspace.poly.file-safety-jobs]]
name = "file-safety"

[[workspace.poly.file-safety-jobs]]
name = "file-safety-generated"
checks = ["merge_conflict", "private_key"]
files = ["pkg/index.d.ts"]
exclude = []
"#,
    );
    let files = scaffold(&test_api(), &config, &[Language::Python]).unwrap();
    let parsed: toml::Value = toml::from_str(&poly_toml(&files).content).expect("poly.toml parses");

    let jobs = parsed["hooks"]["builtin"]["file_safety"]["jobs"]
        .as_array()
        .expect("jobs");
    assert_eq!(
        jobs,
        &toml::from_str::<toml::Value>(
            r#"jobs = [
  { name = "file-safety" },
  { name = "file-safety-generated", checks = ["merge_conflict", "private_key"], files = ["pkg/index.d.ts"], exclude = [] },
]"#
        )
        .unwrap()["jobs"]
            .as_array()
            .unwrap()
            .clone()
    );
}
