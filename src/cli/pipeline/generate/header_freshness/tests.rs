use super::*;

const SOURCE: &str = r#"
#[unsafe(no_mangle)]
pub unsafe extern "C" fn my_lib_open(handle: AlefHandle) -> AlefHandle {
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn my_lib_close(handle: AlefHandle) {
}

// A helper that is deliberately not exported.
pub extern "C" fn my_lib_internal_helper() {
}
"#;

#[test]
fn should_collect_only_no_mangle_exports() {
    let exports = exported_symbols(SOURCE);
    assert_eq!(
        exports,
        BTreeSet::from(["my_lib_open".to_owned(), "my_lib_close".to_owned()]),
        "only #[no_mangle] functions are part of the C ABI"
    );
}

#[test]
fn should_collect_lifetime_bearing_exports() {
    let source = r#"
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sample_node_context_tag_name<'context>(
    context: &'context SampleNodeContext<'context>,
) -> *const std::ffi::c_char {
    std::ptr::null()
}
"#;

    assert_eq!(
        exported_symbols(source),
        BTreeSet::from(["sample_node_context_tag_name".to_owned()])
    );
}

/// A `.rs` file no `mod` or `include!` reaches is not compiled, so cbindgen never
/// declares its functions and the header is *correct* to omit them. Counting them
/// produced a drift report whose stated remedy -- run a cargo build so cbindgen
/// refreshes the header -- could not converge, because nothing was stale. ~keep
#[test]
fn should_ignore_exports_from_files_no_module_declaration_reaches() {
    let directory = tempfile::tempdir().expect("temporary FFI source root");
    std::fs::write(
        directory.path().join("lib.rs"),
        "pub mod service;\n#[unsafe(no_mangle)]\npub unsafe extern \"C\" fn sample_open() {}\n",
    )
    .expect("write root module");
    std::fs::write(
        directory.path().join("service.rs"),
        "#[unsafe(no_mangle)]\npub unsafe extern \"C\" fn sample_app_register() {}\n",
    )
    .expect("write service module");
    std::fs::write(
        directory.path().join("orphan_ffi.rs"),
        "#[unsafe(no_mangle)]\npub unsafe extern \"C\" fn sample_orphan() {}\n",
    )
    .expect("write orphaned module");

    assert_eq!(
        exported_symbols_in_dir(directory.path()).expect("collect module exports"),
        BTreeSet::from(["sample_app_register".to_owned(), "sample_open".to_owned()]),
        "an undeclared file contributes no C ABI symbols"
    );
}

/// `include!` inlines a file into the *including* file's namespace without a `mod`
/// declaration, so a walk that only followed `mod` would call an included file
/// orphaned and drop real exports -- the mirror-image false report. ~keep
#[test]
fn should_collect_exports_from_included_files() {
    let directory = tempfile::tempdir().expect("temporary FFI source root");
    std::fs::write(
        directory.path().join("lib.rs"),
        "pub mod service;\n#[unsafe(no_mangle)]\npub unsafe extern \"C\" fn sample_open() {}\n",
    )
    .expect("write root module");
    std::fs::write(
        directory.path().join("service.rs"),
        "include!(\"lifecycle_ffi.rs\");\n#[unsafe(no_mangle)]\npub unsafe extern \"C\" fn sample_app_register() {}\n",
    )
    .expect("write service module");
    std::fs::write(
        directory.path().join("lifecycle_ffi.rs"),
        "#[unsafe(no_mangle)]\npub unsafe extern \"C\" fn sample_app_on_error() {}\n",
    )
    .expect("write included file");

    assert_eq!(
        exported_symbols_in_dir(directory.path()).expect("collect module exports"),
        BTreeSet::from([
            "sample_app_on_error".to_owned(),
            "sample_app_register".to_owned(),
            "sample_open".to_owned()
        ]),
        "an `include!`d file is part of the compiled crate"
    );
}

#[test]
fn should_collect_exports_from_service_modules() {
    let directory = tempfile::tempdir().expect("temporary FFI source root");
    std::fs::write(
        directory.path().join("lib.rs"),
        "pub mod service;\n#[unsafe(no_mangle)]\npub unsafe extern \"C\" fn sample_open() {}\n",
    )
    .expect("write root module");
    std::fs::write(
        directory.path().join("service.rs"),
        "#[unsafe(no_mangle)]\npub unsafe extern \"C\" fn sample_app_register() {}\n",
    )
    .expect("write service module");

    assert_eq!(
        exported_symbols_in_dir(directory.path()).expect("collect module exports"),
        BTreeSet::from(["sample_app_register".to_owned(), "sample_open".to_owned()])
    );
}

#[test]
fn should_collect_cfg_gated_export_alongside_its_predicate() {
    let source = r#"
#[cfg(feature = "document-render")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sample_render() {}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sample_ping() {}
"#;
    let exports = scan_exported_symbols(source);
    assert_eq!(
        exports.get("sample_render"),
        Some(&Some(r#"feature = "document-render""#.to_owned()))
    );
    assert_eq!(exports.get("sample_ping"), Some(&None));
}

#[test]
fn should_collect_declared_functions_ignoring_types_and_prose() {
    let header = r#"
/* This file is auto-generated by cbindgen. DO NOT EDIT. */

typedef struct MyLibHandle MyLibHandle;

/**
 * Doc comment mentioning my_lib_removed(handle) in prose.
 */
AlefHandle my_lib_open(AlefHandle handle);

void my_lib_close(AlefHandle handle);
"#;
    let declared = header_declared_functions(header, "my_lib");
    assert_eq!(
        declared,
        BTreeSet::from(["my_lib_open".to_owned(), "my_lib_close".to_owned()]),
        "prose mentions and PascalCase type names must not count as declarations"
    );
}

#[test]
fn should_collect_exact_symbols_from_wrapped_declarations() {
    let header = r#"
/** sample_node_context_tag_name() and sample_options_default() are documented here. */
const char *sample_node_context_tag_name
(
    const struct SampleNodeContext *context
);

SampleAlefHandle sample_options_default (void);
SampleAlefHandle sample_options_default_value(void);
"#;

    assert_eq!(
        header_declared_functions(header, "sample"),
        BTreeSet::from([
            "sample_node_context_tag_name".to_owned(),
            "sample_options_default".to_owned(),
            "sample_options_default_value".to_owned(),
        ])
    );
}

#[test]
fn should_not_accept_partial_or_commented_symbol_matches() {
    let header = r#"
// void sample_options_default(void);
void prefix_sample_options_default(void);
void sample_options_default_suffix(void);
"#;

    let declared = header_declared_functions(header, "sample");
    assert!(!declared.contains("sample_options_default"));
    assert!(declared.contains("sample_options_default_suffix"));
}

#[test]
fn should_report_export_missing_from_stale_header() {
    let header = "AlefHandle my_lib_open(AlefHandle handle);\n";
    let exported = exported_symbols(SOURCE);
    let declared = header_declared_functions(header, "my_lib");
    let missing: Vec<&String> = exported.iter().filter(|name| !declared.contains(*name)).collect();
    let removed: Vec<&String> = declared.iter().filter(|name| !exported.contains(*name)).collect();

    assert_eq!(missing, vec![&"my_lib_close".to_owned()]);
    assert!(removed.is_empty());

    let message = drift_message(Path::new("include/my_lib.h"), &missing, &removed, &[], &[]);
    assert!(
        message.contains("my_lib_close"),
        "the failure must name the drifting symbol, got:\n{message}"
    );
    assert!(
        message.contains("cbindgen"),
        "the failure must explain that a build regenerates the header, got:\n{message}"
    );
}

#[test]
fn should_name_the_env_gated_build_command_in_the_drift_hint() {
    let missing = ["my_lib_close".to_owned()];
    let missing: Vec<&String> = missing.iter().collect();
    let message = drift_message(Path::new("include/my_lib.h"), &missing, &[], &[], &[]);
    assert!(
        message.contains("ALEF_EXPORT_GENERATED_HEADERS=1 cargo build -p"),
        "a plain cargo build does not refresh the header; the hint must name the env var, got:\n{message}"
    );
}

#[test]
fn should_list_the_canonical_header_and_the_go_copy_for_formatting() {
    let directory = tempfile::tempdir().expect("temporary project");
    let (mut config, crate_root) = sample_config(directory.path());
    assert_eq!(
        ffi_header_copies(&config, directory.path()),
        BTreeSet::from([crate_root.join("include/sample.h")]),
        "without a Go target only the canonical header exists"
    );

    config.languages.push(crate::core::config::Language::Go);
    config
        .output_paths
        .insert("go".to_owned(), PathBuf::from("packages/go"));
    assert_eq!(
        ffi_header_copies(&config, directory.path()),
        BTreeSet::from([
            crate_root.join("include/sample.h"),
            directory.path().join("packages/go/include/sample.h"),
        ]),
    );
}

#[test]
fn should_report_symbol_the_header_still_declares_after_removal() {
    let header = "AlefHandle my_lib_open(AlefHandle handle);\n\
                      void my_lib_close(AlefHandle handle);\n\
                      void my_lib_removed(AlefHandle handle);\n";
    let exported = exported_symbols(SOURCE);
    let declared = header_declared_functions(header, "my_lib");
    let removed: Vec<&String> = declared.iter().filter(|name| !exported.contains(*name)).collect();

    assert_eq!(removed, vec![&"my_lib_removed".to_owned()]);
}

#[test]
fn should_pass_when_header_matches_generated_exports() {
    let header = "AlefHandle my_lib_open(AlefHandle handle);\n\
                      void my_lib_close(AlefHandle handle);\n";
    let exported = exported_symbols(SOURCE);
    let declared = header_declared_functions(header, "my_lib");

    assert!(exported.iter().all(|name| declared.contains(name)));
    assert!(declared.iter().all(|name| exported.contains(name)));
}

#[test]
fn should_refresh_stale_header_before_validating_full_generation() {
    let directory = tempfile::tempdir().expect("temporary project");
    let config = ResolvedCrateConfig {
        name: "sample".to_owned(),
        ..ResolvedCrateConfig::default()
    };
    let crate_root = directory.path().join("crates/sample-ffi");
    std::fs::create_dir_all(crate_root.join("src")).expect("create FFI source directory");
    std::fs::create_dir_all(crate_root.join("include")).expect("create FFI include directory");
    std::fs::write(
        crate_root.join("src/lib.rs"),
        "#[unsafe(no_mangle)]\npub unsafe extern \"C\" fn sample_current() {}\n",
    )
    .expect("write generated FFI source");
    std::fs::write(crate_root.join("include/sample.h"), "void sample_previous(void);\n")
        .expect("write stale FFI header");

    let mut refreshed = false;
    ensure_ffi_header_freshness(&config, directory.path(), || {
        refreshed = true;
        std::fs::write(crate_root.join("include/sample.h"), "void sample_current(void);\n")?;
        Ok(())
    })
    .expect("full generation should refresh before validating");

    assert!(refreshed, "a stale header must trigger the build callback");
}

#[test]
fn should_refresh_header_after_generation_adds_an_export() {
    let directory = tempfile::tempdir().expect("temporary project");
    let config = ResolvedCrateConfig {
        name: "sample".to_owned(),
        ..ResolvedCrateConfig::default()
    };
    let crate_root = directory.path().join("crates/sample-ffi");
    std::fs::create_dir_all(crate_root.join("src")).expect("create FFI source directory");
    std::fs::create_dir_all(crate_root.join("include")).expect("create FFI include directory");
    std::fs::write(
        crate_root.join("src/lib.rs"),
        "#[unsafe(no_mangle)]\npub unsafe extern \"C\" fn sample_create() {}\n\
             #[unsafe(no_mangle)]\npub unsafe extern \"C\" fn sample_options_default() {}\n",
    )
    .expect("write regenerated FFI source");
    std::fs::write(crate_root.join("include/sample.h"), "void sample_create(void);\n")
        .expect("write header from the preceding generation");

    ensure_ffi_header_freshness(&config, directory.path(), || {
        std::fs::write(
            crate_root.join("include/sample.h"),
            "void sample_create(void);\nvoid sample_options_default(void);\n",
        )?;
        Ok(())
    })
    .expect("generation should refresh a header made stale by its new export");

    check_ffi_header_freshness(&config, directory.path()).expect("refreshed header must match generated source");
}

fn sample_config(directory: &Path) -> (ResolvedCrateConfig, PathBuf) {
    let config = ResolvedCrateConfig {
        name: "sample".to_owned(),
        ..ResolvedCrateConfig::default()
    };
    let crate_root = directory.join("crates/sample-ffi");
    std::fs::create_dir_all(crate_root.join("src")).expect("create FFI source directory");
    std::fs::create_dir_all(crate_root.join("include")).expect("create FFI include directory");
    (config, crate_root)
}

#[test]
fn should_fail_when_gated_export_is_declared_without_a_guard() {
    let directory = tempfile::tempdir().expect("temporary project");
    let (config, crate_root) = sample_config(directory.path());

    std::fs::write(
        crate_root.join("src/lib.rs"),
        "#[cfg(feature = \"document-render\")]\n\
             #[unsafe(no_mangle)]\n\
             pub unsafe extern \"C\" fn sample_render() {}\n",
    )
    .expect("write generated FFI source");
    // Reproduces the exact original defect: the symbol name matches, but
    // cbindgen's malformed `[defines]` key dropped the `#if` guard.
    std::fs::write(crate_root.join("include/sample.h"), "void sample_render(void);\n").expect("write unguarded header");

    let error = check_ffi_header_freshness(&config, directory.path())
        .expect_err("an unguarded declaration of a gated export must fail the gate");
    let message = error.to_string();
    assert!(
        message.contains("sample_render"),
        "message must name the drifting symbol, got:\n{message}"
    );
    assert!(
        message.contains("SAMPLE_FEATURE_DOCUMENT_RENDER"),
        "message must name the expected guard macro, got:\n{message}"
    );
}

#[test]
fn should_pass_when_gated_export_is_declared_inside_matching_guard() {
    let directory = tempfile::tempdir().expect("temporary project");
    let (config, crate_root) = sample_config(directory.path());

    std::fs::write(
        crate_root.join("src/lib.rs"),
        "#[cfg(feature = \"document-render\")]\n\
             #[unsafe(no_mangle)]\n\
             pub unsafe extern \"C\" fn sample_render() {}\n",
    )
    .expect("write generated FFI source");
    std::fs::write(
        crate_root.join("include/sample.h"),
        "#if defined(SAMPLE_FEATURE_DOCUMENT_RENDER)\nvoid sample_render(void);\n#endif\n",
    )
    .expect("write correctly guarded header");

    check_ffi_header_freshness(&config, directory.path()).expect("a correctly guarded export must pass");
}

#[test]
fn should_fail_when_ungated_export_is_declared_inside_a_stray_guard() {
    let directory = tempfile::tempdir().expect("temporary project");
    let (config, crate_root) = sample_config(directory.path());

    std::fs::write(
        crate_root.join("src/lib.rs"),
        "#[unsafe(no_mangle)]\npub unsafe extern \"C\" fn sample_ping() {}\n",
    )
    .expect("write generated FFI source");
    std::fs::write(
        crate_root.join("include/sample.h"),
        "#if defined(SAMPLE_FEATURE_DOCUMENT_RENDER)\nvoid sample_ping(void);\n#endif\n",
    )
    .expect("write header with a stray guard");

    let error = check_ffi_header_freshness(&config, directory.path())
        .expect_err("a stray guard around an ungated export must fail the gate");
    assert!(error.to_string().contains("sample_ping"));
}

#[test]
fn should_pass_when_header_differs_only_by_cbindgen_argument_formatting() {
    let directory = tempfile::tempdir().expect("temporary project");
    let (config, crate_root) = sample_config(directory.path());

    std::fs::write(
        crate_root.join("src/lib.rs"),
        "#[unsafe(no_mangle)]\npub unsafe extern \"C\" fn sample_configure(handle: AlefHandle, value: i32) {}\n",
    )
    .expect("write generated FFI source");
    // `[fn] args = "vertical"` reflow: one argument per line, nothing else changed.
    std::fs::write(
        crate_root.join("include/sample.h"),
        "void sample_configure(\n    uint64_t handle,\n    int32_t value\n);\n",
    )
    .expect("write vertically-reflowed header");

    check_ffi_header_freshness(&config, directory.path()).expect("argument reflow alone must not be treated as drift");
}

#[test]
fn should_fail_when_typedef_kind_flips_from_struct_to_scalar() {
    let directory = tempfile::tempdir().expect("temporary project");
    let (config, crate_root) = sample_config(directory.path());

    std::fs::write(
        crate_root.join("src/lib.rs"),
        "#[repr(C)]\npub struct Visitor {\n    pub field: u32,\n}\n\n\
             #[unsafe(no_mangle)]\npub unsafe extern \"C\" fn sample_ping() {}\n",
    )
    .expect("write generated FFI source with a value-type struct");
    // The pointer -> scalar-handle migration from the bug report, reproduced
    // in miniature: a value-type struct's typedef becomes a scalar handle.
    std::fs::write(
        crate_root.join("include/sample.h"),
        "typedef uint64_t SAMPLEVisitor;\nvoid sample_ping(void);\n",
    )
    .expect("write header with the migrated typedef kind");

    let error = check_ffi_header_freshness(&config, directory.path())
        .expect_err("a struct-to-scalar typedef kind flip must fail the gate");
    let message = error.to_string();
    assert!(
        message.contains("SAMPLEVisitor"),
        "message must name the drifting type, got:\n{message}"
    );
    assert!(
        message.contains("opaque struct"),
        "message must describe the expected kind, got:\n{message}"
    );
}

#[test]
fn should_fail_on_internal_typedef_kind_inconsistency_without_needing_a_source_hint() {
    let directory = tempfile::tempdir().expect("temporary project");
    let (config, crate_root) = sample_config(directory.path());

    std::fs::write(
        crate_root.join("src/lib.rs"),
        "#[unsafe(no_mangle)]\npub unsafe extern \"C\" fn sample_ping() {}\n",
    )
    .expect("write generated FFI source");
    std::fs::write(
        crate_root.join("include/sample.h"),
        "#if defined(SOME_OTHER_MACRO)\n\
             typedef struct SAMPLEThing SAMPLEThing;\n\
             #else\n\
             typedef uint64_t SAMPLEThing;\n\
             #endif\n\
             void sample_ping(void);\n",
    )
    .expect("write header with a self-contradicting typedef");

    let error = check_ffi_header_freshness(&config, directory.path())
        .expect_err("a typedef declared as two different kinds must fail the gate");
    assert!(error.to_string().contains("SAMPLEThing"));
}

#[test]
fn should_not_flag_legitimate_c23_dual_declared_typedef() {
    let header = "#if defined(__STDC_VERSION__) && __STDC_VERSION__ >= 202311L\n\
                       typedef struct SAMPLEFoo SAMPLEFoo;\n\
                       #else\n\
                       typedef struct SAMPLEFoo SAMPLEFoo;\n\
                       #endif\n";
    let code = strip_c_comments(header);

    let problems = typedef_kind_problems(&BTreeMap::new(), &code, "SAMPLE");
    assert!(
        problems.is_empty(),
        "a same-kind typedef repeated across a C23 __STDC_VERSION__ guard must not be flagged, got: {problems:?}"
    );
}

#[test]
fn required_feature_macros_covers_conjunctions_of_features() {
    let macros = required_feature_macros(r#"all(feature = "document-render", feature = "native")"#, "SAMPLE");
    assert_eq!(
        macros,
        BTreeSet::from([
            "SAMPLE_FEATURE_DOCUMENT_RENDER".to_owned(),
            "SAMPLE_FEATURE_NATIVE".to_owned()
        ])
    );
}

#[test]
fn required_feature_macros_ignores_non_feature_predicates() {
    assert!(required_feature_macros(r#"target_os = "windows""#, "SAMPLE").is_empty());
}

const WRAPPED_CFG_SOURCE: &str = r#"
#[cfg(any(
    all(feature = "native-http", not(target_os = "windows")),
    all(feature = "native-http", target_os = "windows")
))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sample_ensure_crypto_provider() {}
"#;

const NESTED_CFG_PREDICATE: &str = concat!(
    "any(all(feature = \"native-http\", not(target_os = \"windows\")), ",
    "all(feature = \"native-http\", target_os = \"windows\"))"
);

const SINGLE_LINE_CFG_SOURCE: &str = concat!(
    "#[cfg(any(all(feature = \"native-http\", not(target_os = \"windows\")), ",
    "all(feature = \"native-http\", target_os = \"windows\")))]\n",
    "#[unsafe(no_mangle)]\n",
    "pub unsafe extern \"C\" fn sample_ensure_crypto_provider() {}\n"
);

#[test]
fn should_read_a_single_line_nested_cfg_predicate_verbatim() {
    let exports = scan_exported_symbols(SINGLE_LINE_CFG_SOURCE);
    assert_eq!(
        exports.get("sample_ensure_crypto_provider"),
        Some(&Some(NESTED_CFG_PREDICATE.to_owned())),
        "a nested single-line predicate must survive normalisation unchanged"
    );
}

#[test]
fn should_parse_a_rustfmt_wrapped_cfg_like_its_single_line_equivalent() {
    let wrapped = scan_exported_symbols(WRAPPED_CFG_SOURCE);
    let single_line = scan_exported_symbols(SINGLE_LINE_CFG_SOURCE);
    assert_eq!(
        wrapped, single_line,
        "line wrapping is layout, not meaning: a wrapped predicate must normalise to its single-line form"
    );
    assert_eq!(
        wrapped.get("sample_ensure_crypto_provider"),
        Some(&Some(NESTED_CFG_PREDICATE.to_owned())),
        "the recorded predicate is quoted back in the failure message and must stay on one line"
    );
}

#[test]
fn should_not_leak_a_wrapped_cfg_onto_the_next_unconditional_export() {
    let source = format!(
        "{WRAPPED_CFG_SOURCE}\n\
             #[unsafe(no_mangle)]\n\
             pub unsafe extern \"C\" fn sample_ping() {{}}\n"
    );
    assert_eq!(
        scan_exported_symbols(&source).get("sample_ping"),
        Some(&None),
        "an export following a wrapped cfg is still unconditional"
    );
}

#[test]
fn should_not_read_an_undelimited_cfg_attribute_as_an_absent_cfg() {
    let source = "#[cfg(feature = \"document-render\")] // reformatted by hand\n\
                      #[unsafe(no_mangle)]\n\
                      pub unsafe extern \"C\" fn sample_render() {}\n";
    let cfg = scan_exported_symbols(source)
        .remove("sample_render")
        .expect("the export is still collected");
    let cfg = cfg.expect("an unparseable cfg must never collapse into 'no cfg' — that is the false-positive path");
    assert_eq!(
        required_feature_macros(&cfg, "SAMPLE"),
        BTreeSet::from(["SAMPLE_FEATURE_DOCUMENT_RENDER".to_owned()]),
        "the raw text must still yield its feature macros"
    );
}

#[test]
fn should_pass_when_a_wrapped_cfg_matches_the_headers_compound_guard() {
    let directory = tempfile::tempdir().expect("temporary project");
    let (config, crate_root) = sample_config(directory.path());

    std::fs::write(crate_root.join("src/lib.rs"), WRAPPED_CFG_SOURCE).expect("write generated FFI source");
    // The guard cbindgen actually emits for this predicate: both arms of the
    // `any(...)` expand, and the `target_os` half maps to a non-feature macro
    // the parity check must ignore rather than demand. ~keep
    std::fs::write(
        crate_root.join("include/sample.h"),
        "#if ((defined(SAMPLE_FEATURE_NATIVE_HTTP) && !defined(SKIF_WINDOWS)) || \
             (defined(SAMPLE_FEATURE_NATIVE_HTTP) && defined(SKIF_WINDOWS)))\n\
             void sample_ensure_crypto_provider(void);\n\
             #endif\n",
    )
    .expect("write correctly guarded header");

    check_ffi_header_freshness(&config, directory.path())
        .expect("a wrapped cfg matching its header guard must not be reported as drift");
}

#[test]
fn should_still_fail_when_a_wrapped_cfg_export_is_declared_without_its_guard() {
    let directory = tempfile::tempdir().expect("temporary project");
    let (config, crate_root) = sample_config(directory.path());

    std::fs::write(crate_root.join("src/lib.rs"), WRAPPED_CFG_SOURCE).expect("write generated FFI source");
    std::fs::write(
        crate_root.join("include/sample.h"),
        "void sample_ensure_crypto_provider(void);\n",
    )
    .expect("write unguarded header");

    let error = check_ffi_header_freshness(&config, directory.path())
        .expect_err("reading the wrapped cfg must strengthen the gate, not disable it");
    assert!(
        error.to_string().contains("SAMPLE_FEATURE_NATIVE_HTTP"),
        "message must name the guard macro the header is missing, got:\n{error}"
    );
}

/// Control for the wrapped-attribute cases below: the single-line shape the hint scanner
/// has always read correctly.
#[test]
fn should_hint_a_value_type_from_a_single_line_repr() {
    let source = "#[repr(C)]\n\
                      #[derive(Debug, Clone)]\n\
                      pub struct SampleOptions {\n\
                      pub depth: u32,\n\
                      }\n";
    assert_eq!(
        rust_type_kind_hints(source).get("SampleOptions"),
        Some(&TypedefKind::Struct),
        "a #[repr(...)] struct is alef's value-type strategy and must hint `struct`"
    );
}

/// `rust_type_kind_hints` carried the same line-at-a-time attribute read that made
/// `scan_exported_symbols` misread a rustfmt-wrapped `#[cfg(...)]`. Only the first line of a
/// wrapped `#[derive(...)]` starts with `#[`; its continuation lines used to fall through to
/// the `repr_seen = false` reset, so the `#[repr(C)]` recorded above them was dropped and the
/// value type produced no hint at all. Unlike the export scanner's false positive this is a
/// missed check, so it fails silently — the typedef-kind mismatch it exists to catch simply
/// stops being caught.
#[test]
fn should_hint_a_value_type_across_a_rustfmt_wrapped_derive() {
    let source = "#[repr(C)]\n\
                      #[derive(\n\
                      Debug,\n\
                      Clone,\n\
                      PartialEq,\n\
                      )]\n\
                      pub struct SampleOptions {\n\
                      pub depth: u32,\n\
                      }\n";
    assert_eq!(
        rust_type_kind_hints(source).get("SampleOptions"),
        Some(&TypedefKind::Struct),
        "line wrapping is layout, not meaning: a wrapped attribute must not drop the repr hint"
    );
}

/// The `#[repr(...)]` itself may be the wrapped attribute.
#[test]
fn should_hint_a_value_type_from_a_rustfmt_wrapped_repr() {
    let source = "#[repr(\n\
                      C,\n\
                      align(8)\n\
                      )]\n\
                      pub struct SampleOptions {\n\
                      pub depth: u32,\n\
                      }\n";
    assert_eq!(
        rust_type_kind_hints(source).get("SampleOptions"),
        Some(&TypedefKind::Struct),
        "the repr hint must be read from the whole attribute, not its first line"
    );
}

/// The accumulation must not turn the reset off: a struct with no `#[repr(...)]` anywhere
/// above it is the boxed-through-`AlefHandle` shape and must still produce no hint, or the
/// gate starts demanding `typedef struct` for opaque handles.
#[test]
fn should_not_hint_a_struct_whose_repr_belongs_to_an_earlier_item() {
    let source = "#[repr(C)]\n\
                      pub struct SampleOptions {\n\
                      pub depth: u32,\n\
                      }\n\
                      \n\
                      #[derive(\n\
                      Debug,\n\
                      )]\n\
                      pub struct SampleOpaque {\n\
                      pub inner: u64,\n\
                      }\n";
    let hints = rust_type_kind_hints(source);
    assert_eq!(hints.get("SampleOptions"), Some(&TypedefKind::Struct));
    assert_eq!(
        hints.get("SampleOpaque"),
        None,
        "a repr consumed by an earlier struct must not carry over to the next one"
    );
}

/// A scalar alias behind a wrapped attribute is the opaque-handle strategy and must still be
/// recognised — the accumulator must hand the alias line back to the caller, not swallow it.
#[test]
fn should_hint_a_scalar_alias_after_a_rustfmt_wrapped_attribute() {
    let source = "#[cfg(all(\n\
                      feature = \"native-http\",\n\
                      target_os = \"windows\"\n\
                      ))]\n\
                      pub type SampleHandle = u64;\n";
    assert_eq!(
        rust_type_kind_hints(source).get("SampleHandle"),
        Some(&TypedefKind::Scalar),
        "the line after a wrapped attribute is ordinary source and must still be scanned"
    );
}
