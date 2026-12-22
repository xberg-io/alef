use super::*;
use crate::core::extension::{Extension, ExtensionConfig};

#[test]
fn binding_projection_hides_all_rust_only_items_without_mutating_source_ir() {
    let hidden = crate::core::ir::FunctionDef {
        name: "internal_helper".to_string(),
        binding_excluded: true,
        ..Default::default()
    };
    let visible = crate::core::ir::FunctionDef {
        name: "public_api".to_string(),
        params: vec![crate::core::ir::ParamDef {
            name: "policy".to_string(),
            ty: crate::core::ir::TypeRef::Named("CaptionAltTextPolicy".to_string()),
            ..Default::default()
        }],
        ..Default::default()
    };
    let api = ApiSurface {
        functions: vec![hidden, visible],
        types: vec![crate::core::ir::TypeDef {
            name: "RustOnlyOptions".to_string(),
            binding_excluded: true,
            ..Default::default()
        }],
        enums: vec![crate::core::ir::EnumDef {
            name: "CaptionAltTextPolicy".to_string(),
            binding_excluded: true,
            ..Default::default()
        }],
        errors: vec![crate::core::ir::ErrorDef {
            exception_base: None,
            name: "RustOnlyError".to_string(),
            rust_path: "crate::RustOnlyError".to_string(),
            original_rust_path: String::new(),
            variants: Vec::new(),
            doc: String::new(),
            methods: Vec::new(),
            binding_excluded: true,
            binding_exclusion_reason: None,
            version: Default::default(),
        }],
        ..Default::default()
    };

    let projected = project_binding_api(&api, &ResolvedCrateConfig::default(), &[Language::Python])
        .expect("project binding surface");

    assert_eq!(
        projected
            .functions
            .iter()
            .map(|function| function.name.as_str())
            .collect::<Vec<_>>(),
        vec!["public_api"]
    );
    assert_eq!(
        api.functions.len(),
        2,
        "source IR must remain available to Rust consumers"
    );
    assert!(projected.types.is_empty() && projected.enums.is_empty() && projected.errors.is_empty());
    assert_eq!(projected.functions[0].params[0].ty, crate::core::ir::TypeRef::String);
    assert_eq!(
        projected.functions[0].params[0].original_type.as_deref(),
        Some("CaptionAltTextPolicy")
    );
    assert_eq!((api.types.len(), api.enums.len(), api.errors.len()), (1, 1, 1));
}

/// A `--lang`-filtered run must not be reported as a missing-FFI configuration.
#[test]
fn languages_missing_ffi_table() {
    let go_java_csharp = [Language::Go, Language::Java, Language::Csharp];
    struct Case {
        name: &'static str,
        configured: Vec<Language>,
        requested: Vec<Language>,
        expected: Vec<Language>,
    }
    let cases = [
        Case {
            name: "a single-language regen of a crate that configures ffi warns about nothing",
            configured: vec![Language::Ffi, Language::Csharp, Language::Go],
            requested: vec![Language::Csharp],
            expected: Vec::new(),
        },
        Case {
            name: "a crate that configures no ffi still warns for every ffi-dependent language",
            configured: go_java_csharp.to_vec(),
            requested: go_java_csharp.to_vec(),
            expected: go_java_csharp.to_vec(),
        },
        Case {
            name: "languages that do not bind through ffi are never reported",
            configured: vec![Language::Python, Language::Ruby],
            requested: vec![Language::Python, Language::Ruby],
            expected: Vec::new(),
        },
        Case {
            name: "a full regen of a crate that configures ffi warns about nothing",
            configured: vec![Language::Ffi, Language::Go],
            requested: vec![Language::Ffi, Language::Go],
            expected: Vec::new(),
        },
    ];

    for case in cases {
        assert_eq!(
            languages_missing_ffi(&case.configured, &case.requested),
            case.expected,
            "case `{}`",
            case.name
        );
    }
}

struct AdditionsExtension;
impl Extension for AdditionsExtension {
    fn name(&self) -> &str {
        "additions"
    }
    fn public_api_additions(
        &self,
        _api: &ApiSurface,
        _cfg: &ExtensionConfig,
        _language: Language,
    ) -> anyhow::Result<Vec<String>> {
        Ok(vec![
            "from ._extra import thing".to_string(),
            "__all__ = [*__all__, \"thing\"]".to_string(),
        ])
    }
}

fn init_files(content: &str) -> Vec<GeneratedFile> {
    vec![GeneratedFile {
        path: std::path::PathBuf::from("packages/python/pkg/__init__.py"),
        content: content.to_string(),
        generated_header: true,
    }]
}

fn test_cfg() -> ResolvedCrateConfig {
    ResolvedCrateConfig {
        name: "pkg".to_string(),
        ..Default::default()
    }
}

#[test]
fn public_api_additions_appended_and_idempotent() {
    let ext = AdditionsExtension;
    let api = ApiSurface::default();
    let cfg = ExtensionConfig::empty();
    let additions = ext.public_api_additions(&api, &cfg, Language::Python).unwrap();

    let mut files = init_files("__all__ = [\"Existing\"]\n");
    append_public_api_additions(&mut files, Language::Python, &test_cfg(), &additions);
    let content = &files[0].content;
    assert!(content.contains("from ._extra import thing"));
    assert!(content.contains("__all__ = [*__all__, \"thing\"]"));
    assert!(content.contains("__all__ = [\"Existing\"]"));

    append_public_api_additions(&mut files, Language::Python, &test_cfg(), &additions);
    let content = &files[0].content;
    assert_eq!(content.matches("from ._extra import thing").count(), 1);
    assert_eq!(content.matches("__all__ = [*__all__, \"thing\"]").count(), 1);
}

#[test]
fn public_api_additions_noop_without_init_convention() {
    let additions = vec!["some line".to_string()];
    let mut files = vec![GeneratedFile {
        path: std::path::PathBuf::from("packages/go/pkg.go"),
        content: "package pkg\n".to_string(),
        generated_header: true,
    }];
    append_public_api_additions(&mut files, Language::Go, &test_cfg(), &additions);
    assert_eq!(files[0].content, "package pkg\n");
}

#[test]
fn public_api_additions_ruby_gem_entry_appended_and_idempotent() {
    let additions = vec!["require_relative 'pkg/app'".to_string()];
    let mut files = vec![
        GeneratedFile {
            path: std::path::PathBuf::from("packages/ruby/lib/pkg.rb"),
            content: "# frozen_string_literal: true\nrequire_relative 'pkg/native'\n".to_string(),
            generated_header: true,
        },
        GeneratedFile {
            path: std::path::PathBuf::from("packages/ruby/lib/pkg/native.rb"),
            content: "# native\n".to_string(),
            generated_header: true,
        },
    ];

    append_public_api_additions(&mut files, Language::Ruby, &test_cfg(), &additions);
    assert!(files[0].content.contains("require_relative 'pkg/app'"));
    assert_eq!(files[1].content, "# native\n");

    append_public_api_additions(&mut files, Language::Ruby, &test_cfg(), &additions);
    assert_eq!(files[0].content.matches("require_relative 'pkg/app'").count(), 1);
}

#[test]
fn public_api_additions_ruby_normalizes_dashed_name_to_snake_entry() {
    let config = ResolvedCrateConfig {
        name: "my-gem".to_string(),
        ..Default::default()
    };
    let additions = vec!["require_relative 'my_gem/app'".to_string()];
    let mut files = vec![GeneratedFile {
        path: std::path::PathBuf::from("packages/ruby/lib/my_gem.rb"),
        content: "# frozen_string_literal: true\n".to_string(),
        generated_header: true,
    }];

    append_public_api_additions(&mut files, Language::Ruby, &config, &additions);
    assert!(files[0].content.contains("require_relative 'my_gem/app'"));
}

#[test]
fn public_api_additions_php_facade_entry_appended_and_idempotent() {
    let additions = vec!["require_once __DIR__ . '/Extra.php';".to_string()];
    let mut files = vec![
        GeneratedFile {
            path: std::path::PathBuf::from("packages/php/src/Pkg.php"),
            content: "<?php\n\nnamespace Pkg;\n\nclass Pkg\n{\n}\n".to_string(),
            generated_header: false,
        },
        GeneratedFile {
            path: std::path::PathBuf::from("packages/php/src/SomeType.php"),
            content: "<?php\n// opaque\n".to_string(),
            generated_header: false,
        },
    ];

    append_public_api_additions(&mut files, Language::Php, &test_cfg(), &additions);
    assert!(files[0].content.contains("require_once __DIR__ . '/Extra.php';"));
    assert_eq!(files[1].content, "<?php\n// opaque\n");

    append_public_api_additions(&mut files, Language::Php, &test_cfg(), &additions);
    assert_eq!(
        files[0].content.matches("require_once __DIR__ . '/Extra.php';").count(),
        1
    );
}

#[test]
fn public_api_additions_php_noop_when_facade_absent() {
    let additions = vec!["require_once 'x';".to_string()];
    let mut files = vec![GeneratedFile {
        path: std::path::PathBuf::from("packages/php/src/SomeType.php"),
        content: "<?php\n// opaque\n".to_string(),
        generated_header: false,
    }];
    append_public_api_additions(&mut files, Language::Php, &test_cfg(), &additions);
    assert_eq!(files[0].content, "<?php\n// opaque\n");
}

#[test]
fn public_api_additions_php_resolves_dashed_name_to_pascal_facade() {
    let config = ResolvedCrateConfig {
        name: "my-ext".to_string(),
        ..Default::default()
    };
    let additions = vec!["require_once 'x';".to_string()];
    let mut files = vec![GeneratedFile {
        path: std::path::PathBuf::from("packages/php/src/MyExt.php"),
        content: "<?php\n".to_string(),
        generated_header: false,
    }];
    append_public_api_additions(&mut files, Language::Php, &config, &additions);
    assert!(files[0].content.contains("require_once 'x';"));
}

#[test]
fn public_api_additions_noop_when_no_matching_file() {
    let additions = vec!["some line".to_string()];
    let mut files = vec![GeneratedFile {
        path: std::path::PathBuf::from("packages/python/pkg/options.py"),
        content: "X = 1\n".to_string(),
        generated_header: true,
    }];
    append_public_api_additions(&mut files, Language::Python, &test_cfg(), &additions);
    assert_eq!(files[0].content, "X = 1\n");
}

#[test]
fn default_public_api_additions_is_empty() {
    struct Noop;
    impl Extension for Noop {
        fn name(&self) -> &str {
            "noop"
        }
    }
    let api = ApiSurface::default();
    let cfg = ExtensionConfig::empty();
    let out = Noop.public_api_additions(&api, &cfg, Language::Python).unwrap();
    assert!(out.is_empty());
}

// Regression test mirroring `c_language_is_skipped_gracefully_instead_of_panicking`
// in the build pipeline: `registry::get_backend` panics for `C` (it has no binding
// backend — it's an e2e/consumer-only target). `generate()`'s `to_generate` filter
// used to call `get_backend` unconditionally for every language reaching the second
// pass, so a `[workspace] languages` list including "c" (a documented, valid e2e
// target) would crash generation instead of skipping C gracefully. ~keep
#[test]
fn c_language_is_skipped_gracefully_instead_of_panicking() {
    let api = ApiSurface::default();
    let config = test_cfg();
    let config_path = std::path::Path::new("does-not-exist-alef.toml");

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        generate(&api, &config, &[Language::C], true, config_path, true)
    }));

    match result {
        Ok(generate_result) => match generate_result {
            Ok(files) => assert!(
                files.is_empty(),
                "C has no binding backend and must be skipped cleanly: {files:?}"
            ),
            Err(e) => panic!("generating for an unsupported binding target must not error: {e}"),
        },
        Err(_) => panic!("generating for an unsupported binding target must not panic"),
    }
}

/// Regression for making `alef verify` read-only again: its missing-file
/// check regenerates bindings in memory only to look for absent files, and
/// must not leave `.alef/<crate>/hashes/<lang>.{hash,manifest}` behind —
/// acquiring a cache-write side effect under a command named `verify` was
/// the bug. `write_cache = true` (what `alef generate`/`alef all`/`alef init`
/// pass) must still record the cache normally. ~keep
#[test]
fn write_cache_flag_gates_the_lang_hash_cache_write() {
    let dir = tempfile::tempdir().expect("tempdir");
    let _cwd = crate::test_support::CwdGuard::enter(dir.path());

    let api = ApiSurface::default();
    let config = ResolvedCrateConfig {
        name: "cache-write-test".to_string(),
        ..Default::default()
    };
    let config_path = std::path::Path::new("does-not-exist-alef.toml");
    let hash_path = dir.path().join(".alef/cache-write-test/hashes/ffi.hash");

    let read_only_result = generate(&api, &config, &[Language::Ffi], true, config_path, false);
    let existed_after_read_only = hash_path.exists();

    let writing_result = generate(&api, &config, &[Language::Ffi], true, config_path, true);
    let existed_after_write = hash_path.exists();

    read_only_result.expect("write_cache=false must not turn a successful generate into an error");
    writing_result.expect("write_cache=true must not turn a successful generate into an error");
    assert!(
        !existed_after_read_only,
        "write_cache=false must not create the language hash cache file"
    );
    assert!(
        existed_after_write,
        "write_cache=true must create the language hash cache file"
    );
}

/// Reproduces the self-erasing baseline reported against `alef all`'s
/// binding-orphan sweep. `write_lang_hash` (called right here, at
/// `generate`'s `write_cache` branch above, on every cache-miss
/// regeneration) and `cache::read_lang_manifest` (the source of
/// `previous_paths` at the `alef all` binding-orphan-sweep call site in
/// `src/bin_cli/all_commands.rs`) both resolve to the identical on-disk
/// file: `.alef/<crate>/hashes/<lang>.manifest`. That call site always runs
/// after `generate()` in the same command invocation, so the "previous run"
/// baseline it reads back is not the previous run's output -- it is this
/// run's output, written moments earlier by the very call under test here.
/// A path this run stopped emitting (e.g. a type folded into a capsule
/// type) was never part of that write, so it can never appear in the read,
/// and is therefore invisible to `sweep_manifest_orphans` as a candidate --
/// not because the sweep's own matching logic is wrong (see
/// `orphans.rs`'s `manifest_sweep_*` tests, which prove it is correct given
/// a correct baseline), but because the baseline itself was clobbered
/// before the sweep ever read it. This is why the sweep measured zero
/// orphans in production regardless of whether any genuinely existed. ~keep
#[test]
fn lang_manifest_baseline_self_erases_before_the_orphan_sweep_ever_reads_it() {
    let dir = tempfile::tempdir().expect("tempdir");
    let _cwd = crate::test_support::CwdGuard::enter(dir.path());

    let result = (|| -> anyhow::Result<()> {
        let package_dir = dir.path().join("packages/python");
        std::fs::create_dir_all(&package_dir)?;
        let dropped_type_file = package_dir.join("dropped_type.py");
        let header = crate::core::hash::header(crate::core::hash::CommentStyle::Hash);
        let hashed = crate::core::hash::inject_hash_line(&header, &"0".repeat(64));
        std::fs::write(&dropped_type_file, &hashed)?;

        // Run N-1: the type still existed, so generation wrote both the file
        // above (not simulated here -- assumed already on disk from that
        // run) and recorded it in the language manifest via the exact
        // `write_lang_hash` call `generate`'s `write_cache` branch makes. ~keep
        cache::write_lang_hash(
            "sample",
            "python",
            &cache::compute_lang_hash("", "hash-n-minus-1", ""),
            std::slice::from_ref(&dropped_type_file),
        )?;

        // Run N: the type folded into a capsule type, so this run's
        // generated file list no longer includes it. `generate` calls
        // `write_lang_hash` again, unconditionally, with the smaller list --
        // before `all_commands.rs` ever reads the manifest as
        // `previous_paths` for the orphan sweep. ~keep
        cache::write_lang_hash("sample", "python", &cache::compute_lang_hash("", "hash-n", ""), &[])?;

        // Mirrors exactly what the `alef all` binding-orphan sweep does:
        // read the language manifest as the previous-run baseline. ~keep
        let previous_paths = cache::read_lang_manifest("sample", "python");
        assert!(
            !previous_paths.contains(&dropped_type_file),
            "the write above already erased the dropped path from the baseline before this \
                 read -- reproducing the self-erasure"
        );

        let keep = std::collections::HashSet::new();
        let removed = crate::cli::pipeline::sweep_manifest_orphans(&previous_paths, &keep, &[package_dir], &[])?;

        assert_eq!(
            removed, 0,
            "the sweep finds nothing to remove not because the file isn't an orphan, but \
                 because its baseline was clobbered before the sweep ever ran"
        );
        assert!(
            dropped_type_file.exists(),
            "the dropped type's file survives on disk with its now-stale marker, invisible to \
                 the sweep, ready to be re-stamped by finalize_hashes_sweeping"
        );
        Ok(())
    })();

    result.expect("reproduction body");
}

/// A minimal but fully resolved Python crate config, mirroring
/// `backends::pyo3::gen_bindings::tests::python_config` so the tests below exercise the
/// real, already-proven-working config-resolution path rather than a hand-built
/// `ResolvedCrateConfig::default()` whose defaults pyo3 codegen does not otherwise see
/// exercised. ~keep
fn python_fixture() -> (ApiSurface, ResolvedCrateConfig) {
    let cfg: crate::core::config::new_config::NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["python"]

[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]

[crates.python]
module_name = "test_lib"
"#,
    )
    .expect("parse fixture alef.toml");
    (
        ApiSurface::default(),
        cfg.resolve().expect("resolve fixture config").remove(0),
    )
}

/// Reproduces alef#158 for `pyo3`/Python: on a real consumer tree, `python.manifest` held
/// exactly one path (its native-extension `lib.rs`) against six alef-marked files actually
/// on disk. `generate()` above writes `<lang>.manifest` unconditionally via
/// `write_lang_hash`, from `generate_bindings_checked`'s own return value alone --
/// `bin_cli/all_commands.rs`'s `alef all` generate step runs `generate_public_api`
/// afterward (to emit the `.py` package: `options.py`, `api.py`, `exceptions.py`,
/// `__init__.py`) but never reconciles that output back into the manifest, unlike
/// `bin_cli/core_commands.rs`'s `alef generate`, which accumulates every phase's
/// alef-marked paths and calls `cache::write_lang_manifest` once at the end. This test runs
/// the exact `alef all` sequence -- `generate()` then `generate_public_api()`, nothing in
/// between -- and pins that the manifest is left holding only the binding crate's own
/// path. ~keep
#[test]
fn python_manifest_holds_only_the_binding_crate_when_public_api_is_never_reconciled() {
    let dir = tempfile::tempdir().expect("tempdir");
    let _cwd = crate::test_support::CwdGuard::enter(dir.path());

    let (api, config) = python_fixture();
    let config_path = std::path::Path::new("does-not-exist-alef.toml");
    let base_dir = std::env::current_dir().unwrap_or_default();

    generate(&api, &config, &[Language::Python], true, config_path, true).expect("generate bindings");
    let public_api_files =
        generate_public_api(&api, &config, &[Language::Python], config_path).expect("generate public api");

    let public_api_paths: Vec<std::path::PathBuf> = public_api_files
        .iter()
        .flat_map(|(_, files)| files.iter())
        .map(|file| file.path.clone())
        .collect();
    assert_eq!(
        public_api_paths,
        vec![
            std::path::PathBuf::from("packages/python/test_lib/options.py"),
            std::path::PathBuf::from("packages/python/test_lib/api.py"),
            std::path::PathBuf::from("packages/python/test_lib/exceptions.py"),
            std::path::PathBuf::from("packages/python/test_lib/__init__.py"),
        ],
        "generate_public_api must still be the one emitting the python package tree"
    );

    // The binding crate's own source resolves under `crates/test-lib-py/src` for this
    // fixture. The exact location is incidental; the property under test is that the
    // manifest holds exactly ONE path -- the generate_bindings output -- while the four
    // public-api files above are unrecorded. ~keep
    let manifest = cache::read_lang_manifest("test-lib", "python");
    assert_eq!(
        manifest,
        vec![base_dir.join("crates/test-lib-py/src/lib.rs")],
        "on the unfixed `alef all` sequence, `<lang>.manifest` must hold only \
             generate_bindings' own path -- the four public-api files above are unrecorded"
    );
}

/// The remedy already implemented for `alef generate`
/// (`bin_cli/core_commands.rs::Commands::Generate`): once a caller unions every phase's
/// alef-marked output and writes it back through [`cache::write_lang_manifest`], the
/// manifest holds the exact full set. Proves the gap pinned above is a missing call at the
/// `alef all` call site, not a defect in `write_lang_manifest`/`read_lang_manifest`
/// themselves. ~keep
#[test]
fn write_lang_manifest_records_the_full_union_once_every_phase_is_reconciled() {
    let dir = tempfile::tempdir().expect("tempdir");
    let _cwd = crate::test_support::CwdGuard::enter(dir.path());

    let (api, config) = python_fixture();
    let config_path = std::path::Path::new("does-not-exist-alef.toml");
    let base_dir = std::env::current_dir().unwrap_or_default();

    let bindings = generate(&api, &config, &[Language::Python], true, config_path, true).expect("generate bindings");
    let public_api_files =
        generate_public_api(&api, &config, &[Language::Python], config_path).expect("generate public api");

    let mut full_set: Vec<std::path::PathBuf> = bindings
        .iter()
        .flat_map(|(_, files)| files.iter())
        .filter(|file| file.carries_alef_marker())
        .map(|file| base_dir.join(&file.path))
        .collect();
    full_set.extend(
        public_api_files
            .iter()
            .flat_map(|(_, files)| files.iter())
            .filter(|file| file.carries_alef_marker())
            .map(|file| base_dir.join(&file.path)),
    );

    cache::write_lang_manifest("test-lib", "python", &full_set).expect("write reconciled manifest");

    let mut manifest = cache::read_lang_manifest("test-lib", "python");
    manifest.sort();
    let mut expected = vec![
        base_dir.join("crates/test-lib-py/src/lib.rs"),
        base_dir.join("packages/python/test_lib/options.py"),
        base_dir.join("packages/python/test_lib/api.py"),
        base_dir.join("packages/python/test_lib/exceptions.py"),
        base_dir.join("packages/python/test_lib/__init__.py"),
    ];
    expected.sort();
    assert_eq!(
        manifest, expected,
        "write_lang_manifest, once called with every phase's contribution, already \
             records the exact full set -- the fix is wiring the call, not this function"
    );
}

/// A host library whose `spec` contract trait is implemented by the `openapi` component, with
/// an unrelated `App` type alongside.
fn component_contract_fixture() -> (ApiSurface, ResolvedCrateConfig) {
    use crate::core::config::{ComponentConfig, ComponentContractConfig, ComponentProvidesConfig};
    use crate::core::ir::{ErrorDef, MethodDef, TypeDef};

    let api = ApiSurface {
        types: vec![
            TypeDef {
                name: "SpecCompiler".to_string(),
                rust_path: "hostlib::components::SpecCompiler".to_string(),
                is_trait: true,
                methods: vec![MethodDef {
                    name: "compile".to_string(),
                    error_type: Some("ComponentError".to_string()),
                    ..Default::default()
                }],
                ..Default::default()
            },
            TypeDef {
                name: "OpenApiCompiler".to_string(),
                rust_path: "hostlib::components::OpenApiCompiler".to_string(),
                ..Default::default()
            },
            TypeDef {
                name: "App".to_string(),
                rust_path: "hostlib::App".to_string(),
                ..Default::default()
            },
        ],
        errors: vec![ErrorDef {
            exception_base: None,
            name: "ComponentError".to_string(),
            rust_path: "hostlib::ComponentError".to_string(),
            original_rust_path: String::new(),
            variants: Vec::new(),
            doc: String::new(),
            methods: Vec::new(),
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        }],
        ..Default::default()
    };
    let config = ResolvedCrateConfig {
        name: "hostlib".to_string(),
        component_contracts: vec![ComponentContractConfig {
            name: "spec".to_string(),
            trait_path: "hostlib::SpecCompiler".to_string(),
            interface_version: 1,
        }],
        components: vec![ComponentConfig {
            producer_language: Default::default(),
            executable: None,
            name: "openapi".to_string(),
            provides: vec![ComponentProvidesConfig {
                contract: "spec".to_string(),
                implementation: "hostlib::OpenApiCompiler".to_string(),
            }],
            features: vec!["codegen-openapi".to_string()],
            default_features: false,
            targets: None,
            bundled_on: Vec::new(),
            source_manifest: None,
            producer_dir: None,
            extra_dependencies: Default::default(),
        }],
        ..Default::default()
    };
    (api, config)
}

/// A downloadable component's implementation type and contract error type reach the
/// extracted API but are compiled into the downloaded cdylib / only a wire shape; a host
/// binding must never emit them. Left in, napi bridges the impl's methods
/// (`JsOpenApiCompiler`/`compile_c_callback`) and a binding that overrides the core crate
/// remaps the contract error type into that crate where it does not exist. The contract
/// *trait* must stay, because the proxy generator reads it. Reproduces a downstream
/// node/wasm binding failure.
#[test]
fn component_implementation_and_error_types_are_excluded_from_bindings() {
    let (mut api, config) = component_contract_fixture();

    exclude_component_contract_types(&mut api, &config);

    let type_excluded = |name: &str| {
        api.types
            .iter()
            .find(|typ| typ.name == name)
            .expect("type present")
            .binding_excluded
    };
    assert!(
        type_excluded("OpenApiCompiler"),
        "the implementation type must be excluded from bindings"
    );
    assert!(
        !type_excluded("App"),
        "an unrelated type must stay in the binding surface"
    );
    assert!(
        !type_excluded("SpecCompiler"),
        "the contract trait must stay for the proxy generator"
    );
    assert!(
        api.errors
            .iter()
            .find(|error| error.name == "ComponentError")
            .expect("error present")
            .binding_excluded,
        "the contract error type must be excluded from bindings"
    );
}
