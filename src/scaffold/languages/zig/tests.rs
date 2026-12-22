use super::*;
use crate::core::config::NewAlefConfig;
use crate::core::ir::{EnumDef, PrimitiveType, TypeDef};

fn resolve_config(toml_text: &str) -> ResolvedCrateConfig {
    let cfg: NewAlefConfig = toml::from_str(toml_text).expect("valid config");
    cfg.resolve().expect("resolve").remove(0)
}

fn minimal_config() -> ResolvedCrateConfig {
    resolve_config(
        r#"
[workspace]
languages = ["zig"]
[[crates]]
name = "my-lib"
sources = []
"#,
    )
}

fn trivial_function(name: &str) -> FunctionDef {
    FunctionDef {
        name: name.to_string(),
        return_type: TypeRef::Primitive(PrimitiveType::Bool),
        ..Default::default()
    }
}

#[test]
fn zig_seeded_test_sink_fires_with_a_contained_module_path() {
    let config = resolve_config(
        r#"
[workspace]
languages = ["zig"]
[[crates]]
name = "sample-core"
sources = []
[crates.zig]
module_name = "safe_module"
"#,
    );
    let api = ApiSurface {
        functions: vec![trivial_function("ping")],
        ..ApiSurface::default()
    };

    let files = scaffold_zig(&api, &config).expect("Zig scaffold renders");
    let seed = files
        .iter()
        .find(|file| file.path == std::path::Path::new("packages/zig/test/safe_module_test.zig"))
        .expect("the conditional seeded-test sink must fire");
    crate::core::config::output::validate_output_path(&seed.path).expect("seed path remains contained");
}

/// The strongest available check: a visible zero-arg, primitive-returning function is
/// actually called, not just checked for existence.
#[test]
fn calls_a_visible_trivial_function_end_to_end() {
    let api = ApiSurface {
        functions: vec![trivial_function("ping")],
        ..Default::default()
    };
    let out = scaffold_zig_test(&api, &minimal_config(), "my_lib").expect("a visible item must produce a seed");

    assert!(out.contains("const my_lib = @import(\"my_lib\");"), "got:\n{out}");
    assert!(out.contains("test \"my_lib.ping runs\""), "got:\n{out}");
    assert!(out.contains("const result = my_lib.ping();"), "got:\n{out}");
    assert!(
        !out.contains("try my_lib.ping()"),
        "non-fallible call must not use try, got:\n{out}"
    );
}

/// A fallible zero-arg primitive function must be called with `try` — Zig's `test` blocks
/// tolerate a returned error, so this compiles and surfaces a real runtime error as a
/// genuine test failure instead of a Rust-side type mismatch.
#[test]
fn calls_a_fallible_trivial_function_with_try() {
    let api = ApiSurface {
        functions: vec![FunctionDef {
            error_type: Some("MyError".to_string()),
            ..trivial_function("ping")
        }],
        ..Default::default()
    };
    let out = scaffold_zig_test(&api, &minimal_config(), "my_lib").expect("a visible item must produce a seed");

    assert!(out.contains("const result = try my_lib.ping();"), "got:\n{out}");
}

/// A function that isn't zero-arg-and-primitive-returning can't be called generically
/// (unknown allocator/ownership/JSON conversion needs), so it is *referenced* instead —
/// which still forces Zig to analyse the wrapper body and resolve its extern C symbol,
/// unlike the comptime `@hasDecl` tier below it. Pins the emitted line exactly.
#[test]
fn references_without_calling_a_function_that_fails_the_trivial_call_tier() {
    let api = ApiSurface {
        functions: vec![FunctionDef {
            name: "greet".to_string(),
            return_type: TypeRef::String,
            ..Default::default()
        }],
        ..Default::default()
    };
    let out = scaffold_zig_test(&api, &minimal_config(), "my_lib").expect("a visible item must produce a seed");

    assert!(out.contains("test \"my_lib.greet symbol resolves\" {"), "got:\n{out}");
    assert!(out.contains("\n    _ = &my_lib.greet;\n"), "got:\n{out}");
    assert!(
        !out.contains("my_lib.greet("),
        "the reference tier must never synthesize a call, got:\n{out}"
    );
    assert!(
        // `symbol_reference_test`'s own `~keep` comment legitimately discusses `@hasDecl`
        // in prose (contrasting this stronger tier against it), so a bare substring check
        // false-positives on that comment. `if (!@hasDecl(` is `hasdecl_test`'s actual
        // functional emission (see line ~586) and is what "fell through" means. ~keep
        !out.contains("if (!@hasDecl("),
        "a visible function must not fall through to the weaker comptime tier, got:\n{out}"
    );
}

/// The emitted comment must state the one thing this tier provably cannot catch. An
/// overclaiming comment is precisely how a green run gets misread as ABI verification,
/// so the honest limit is part of the contract, not decoration.
#[test]
fn reference_tier_documents_that_it_cannot_catch_an_abi_change() {
    let api = ApiSurface {
        functions: vec![FunctionDef {
            name: "greet".to_string(),
            return_type: TypeRef::String,
            ..Default::default()
        }],
        ..Default::default()
    };
    let out = scaffold_zig_test(&api, &minimal_config(), "my_lib").expect("a visible item must produce a seed");

    assert!(out.contains("It does NOT prove the symbol is CORRECT."), "got:\n{out}");
    assert!(
        out.contains("A C-level ABI change that"),
        "the limit must name the uncaught change class, got:\n{out}"
    );
    assert!(out.contains("~keep"), "got:\n{out}");
}

/// The T1 boundary is `matches!(return_type, TypeRef::Primitive(_))` — a *bare* primitive.
/// An optional-returning function is the real-world shape that falls through it (an
/// optional slice is what a fallible getter binding actually returns), and until now no
/// test pinned that boundary with anything but `TypeRef::String`. `Optional(Primitive)` is
/// the sharp case: it contains a primitive but is not one, so a `matches!` loosened to
/// look inside the `Box` would silently start synthesizing an uncallable call.
#[test]
fn an_optional_return_falls_through_the_trivial_call_tier() {
    for return_type in [
        TypeRef::Optional(Box::new(TypeRef::String)),
        TypeRef::Optional(Box::new(TypeRef::Primitive(PrimitiveType::Bool))),
    ] {
        let api = ApiSurface {
            functions: vec![FunctionDef {
                name: "maybe_name".to_string(),
                return_type: return_type.clone(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let out = scaffold_zig_test(&api, &minimal_config(), "my_lib").expect("a visible item must produce a seed");

        assert!(
            out.contains("\n    _ = &my_lib.maybe_name;\n"),
            "{return_type:?} must fall through to the reference tier, got:\n{out}"
        );
        assert!(
            !out.contains("my_lib.maybe_name()"),
            "{return_type:?} is not a bare primitive and must never be called, got:\n{out}"
        );
    }
}

/// The Zig binding generator emits `_last_error`, `_free_string` and `_error_with_message` directly
/// as text (`backends::zig::gen_bindings::helpers`) with no backing `FunctionDef`, so they
/// exist as public declarations in the generated module but not in `ApiSurface`. Exclusion
/// from the seed is therefore structural — every tier draws only from `api` — rather than a
/// name filter that could be dropped. Pinned anyway: an implementation that ever picked its
/// subject by inspecting the generated module's declarations would seed a test that asserts
/// only against alef's own boilerplate and links nothing of the real surface, which is the
/// vacuous-green failure this whole seed exists to prevent.
#[test]
fn never_seeds_against_the_synthetic_binding_helpers() {
    let api = ApiSurface {
        functions: vec![FunctionDef {
            name: "greet".to_string(),
            return_type: TypeRef::String,
            ..Default::default()
        }],
        ..Default::default()
    };
    let out = scaffold_zig_test(&api, &minimal_config(), "my_lib").expect("a visible item must produce a seed");
    for helper in ["_last_error", "_free_string", "_error_with_message"] {
        assert!(
            !out.contains(helper),
            "synthetic helper `{helper}` must never be the seed subject, got:\n{out}"
        );
    }
}

/// The `@hasDecl` tier's defining weakness, pinned so nobody mistakes it for a link check:
/// it emits no call and no reference, so it compiles no wrapper body and asks the linker to
/// resolve nothing. The subject name appears only as a comptime string argument — never as
/// a field access on the module. Catches a rename or a removal, nothing more.
#[test]
fn hasdecl_tier_neither_calls_nor_references_its_subject() {
    let api = ApiSurface {
        types: vec![TypeDef {
            name: "Widget".to_string(),
            is_opaque: true,
            ..Default::default()
        }],
        ..Default::default()
    };
    let out = scaffold_zig_test(&api, &minimal_config(), "my_lib").expect("a visible item must produce a seed");

    assert!(out.contains("if (!@hasDecl(my_lib, \"Widget\"))"), "got:\n{out}");
    assert!(out.contains("comptime {"), "got:\n{out}");
    assert!(
        !out.contains("my_lib.Widget"),
        "the comptime tier must not emit a field access, got:\n{out}"
    );
    assert!(
        !out.contains("_ = &"),
        "the comptime tier must not emit a symbol reference, got:\n{out}"
    );
    assert!(
        !out.contains("Widget()"),
        "the comptime tier must not emit a call, got:\n{out}"
    );
}

/// `binding_excluded` functions were never emitted into the generated `.zig` file, so the
/// seed must skip them rather than asserting against a declaration that doesn't exist.
#[test]
fn skips_binding_excluded_functions() {
    let api = ApiSurface {
        functions: vec![
            FunctionDef {
                binding_excluded: true,
                ..trivial_function("hidden")
            },
            trivial_function("visible"),
        ],
        ..Default::default()
    };
    let out = scaffold_zig_test(&api, &minimal_config(), "my_lib").expect("a visible item must produce a seed");

    assert!(out.contains("my_lib.visible"), "got:\n{out}");
    assert!(!out.contains("hidden"), "got:\n{out}");
}

/// `[crates.zig] exclude_functions` mirrors the real binding generator's own filter
/// (`ZigBackend::generate_bindings`), so a function excluded there must also be skipped
/// here — otherwise the seed asserts against a declaration the real generator never emits.
#[test]
fn skips_functions_excluded_via_zig_config() {
    let config = resolve_config(
        r#"
[workspace]
languages = ["zig"]
[[crates]]
name = "my-lib"
sources = []

[crates.zig]
exclude_functions = ["ping"]
"#,
    );
    let api = ApiSurface {
        functions: vec![trivial_function("ping")],
        ..Default::default()
    };
    assert!(
        scaffold_zig_test(&api, &config, "my_lib").is_none(),
        "the only function is excluded, leaving nothing visible to assert against — seeding \
             anything here would assert against a declaration the real generator never emits"
    );
}

/// With no visible function at all, a visible type is checked for existence instead.
#[test]
fn falls_back_to_hasdecl_for_a_type_when_no_functions_exist() {
    let api = ApiSurface {
        types: vec![TypeDef {
            name: "Widget".to_string(),
            is_opaque: true,
            ..Default::default()
        }],
        ..Default::default()
    };
    let out = scaffold_zig_test(&api, &minimal_config(), "my_lib").expect("a visible item must produce a seed");

    assert!(out.contains("if (!@hasDecl(my_lib, \"Widget\"))"), "got:\n{out}");
}

/// With no visible function or type, a visible enum is checked for existence instead.
#[test]
fn falls_back_to_hasdecl_for_an_enum_when_no_functions_or_types_exist() {
    let api = ApiSurface {
        enums: vec![EnumDef {
            name: "Color".to_string(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let out = scaffold_zig_test(&api, &minimal_config(), "my_lib").expect("a visible item must produce a seed");

    assert!(out.contains("if (!@hasDecl(my_lib, \"Color\"))"), "got:\n{out}");
}

/// A genuinely empty API surface (no Rust code written yet) has nothing to assert against,
/// so the seed itself must be absent — that `None` is the single condition `scaffold_zig`
/// branches on for both the seed file and `build.zig`'s `test` step.
#[test]
fn seeds_nothing_for_an_empty_api_surface() {
    assert!(scaffold_zig_test(&ApiSurface::default(), &minimal_config(), "my_lib").is_none());
}

/// Mirror of the empty-surface case for each visible kind: any one of a function, type, or
/// enum is enough to produce a seed.
#[test]
fn seeds_when_any_single_kind_is_visible() {
    let with_function = ApiSurface {
        functions: vec![trivial_function("ping")],
        ..Default::default()
    };
    let with_type = ApiSurface {
        types: vec![TypeDef {
            name: "Widget".to_string(),
            is_opaque: true,
            ..Default::default()
        }],
        ..Default::default()
    };
    let with_enum = ApiSurface {
        enums: vec![EnumDef {
            name: "Color".to_string(),
            ..Default::default()
        }],
        ..Default::default()
    };
    for api in [with_function, with_type, with_enum] {
        assert!(scaffold_zig_test(&api, &minimal_config(), "my_lib").is_some());
    }
}

/// Defect-1 fix, direction 1: with no real function/type/enum to seed a genuine assertion
/// against, `scaffold_zig` must not wire a `test` step into `build.zig` at all — a step that
/// always passes on nothing is indistinguishable from real coverage, the exact defect this
/// gate exists to close. Also asserts no `test/<module>_test.zig` file is produced, since a
/// seeded file with nothing truthful to say would just recreate the same problem one layer
/// down.
#[test]
fn build_zig_has_no_test_step_when_api_surface_is_empty() {
    let files = scaffold_zig(&ApiSurface::default(), &minimal_config()).expect("scaffold");

    let build_zig = &files
        .iter()
        .find(|f| f.path == std::path::Path::new("packages/zig/build.zig"))
        .expect("build.zig must be scaffolded")
        .content;
    assert!(!build_zig.contains("test_module"), "got:\n{build_zig}");
    assert!(!build_zig.contains("b.addTest"), "got:\n{build_zig}");
    assert!(!build_zig.contains("b.step(\"test\""), "got:\n{build_zig}");
    assert!(
        !files
            .iter()
            .any(|f| f.path == std::path::Path::new("packages/zig/test/my_lib_test.zig")),
        "no test file should be seeded when there is nothing to assert against, got: {:?}",
        files.iter().map(|f| &f.path).collect::<Vec<_>>()
    );
}

/// Defect-1 fix, direction 2: with a real, visible function to seed against, `scaffold_zig`
/// must still emit the `test` step, and it must point at the seeded
/// `test/<module>_test.zig`, not back at `src/<module>.zig` (the zero-`test`-block
/// generated bindings file the original defect ran tests against).
#[test]
fn build_zig_has_a_test_step_pointing_at_the_seed_when_api_surface_is_non_empty() {
    let api = ApiSurface {
        functions: vec![trivial_function("ping")],
        ..Default::default()
    };
    let files = scaffold_zig(&api, &minimal_config()).expect("scaffold");

    let build_zig = &files
        .iter()
        .find(|f| f.path == std::path::Path::new("packages/zig/build.zig"))
        .expect("build.zig must be scaffolded")
        .content;
    assert!(
        build_zig.contains(".root_source_file = b.path(\"test/my_lib_test.zig\"),"),
        "got:\n{build_zig}"
    );
    assert!(
        build_zig.contains("b.step(\"test\", \"Run unit tests\");"),
        "got:\n{build_zig}"
    );
    assert!(
            !build_zig.contains(".root_source_file = b.path(\"src/my_lib.zig\"),\n        .target = target,\n        .optimize = optimize,\n        .link_libc = true,\n    });\n    test_module"),
            "test target must never point at the generated bindings module, got:\n{build_zig}"
        );

    let test_file = files
        .iter()
        .find(|f| f.path == std::path::Path::new("packages/zig/test/my_lib_test.zig"))
        .expect("test/my_lib_test.zig must be seeded when the api surface is non-empty");
    assert!(
        test_file.content.contains("test \"my_lib.ping runs\""),
        "got:\n{}",
        test_file.content
    );
}

fn build_zig_of(config: &ResolvedCrateConfig) -> String {
    scaffold_zig(&ApiSurface::default(), config)
        .expect("scaffold")
        .into_iter()
        .find(|f| f.path == std::path::Path::new("packages/zig/build.zig"))
        .expect("build.zig must be scaffolded")
        .content
}

/// Regression for a real defect found in html-to-markdown: the `ffi_include_path` default
/// must come from `[crates.output] ffi`, never from a `{crate name}-ffi` template.
///
/// This template *was* the derivation — `scaffold_zig` used a local
/// `format!("{}-ffi", config.name)` until it was switched to `config.ffi_crate_path()`,
/// which consults `[crates.output] ffi` first. The two agree only when the alef crate name
/// happens to equal the FFI crate's directory stem, and in two of the three consumer repos
/// it does not: html-to-markdown's crate is named `html-to-markdown-rs` while its FFI crate
/// is `crates/html-to-markdown-ffi`, and tree-sitter-language-pack's crate is named
/// `tree-sitter-language-pack` while its FFI crate is `crates/ts-pack-core-ffi`. Both repos
/// carry a hand commit fixing the emitted default, and html-to-markdown additionally carries
/// a `crates/html-to-markdown-rs-ffi/` directory holding nothing but a README — the tombstone
/// the bad default pointed at. This pins the fix against the html-to-markdown shape verbatim,
/// because the failure is silent: the path is only a default, so a build that overrides
/// `-Dffi_include_path=` never notices it is wrong. ~keep
#[test]
fn ffi_include_default_follows_configured_output_path_not_the_crate_name() {
    let config = resolve_config(
        r#"
[workspace]
languages = ["zig"]
[[crates]]
name = "html-to-markdown-rs"
sources = []

[crates.output]
ffi = "crates/html-to-markdown-ffi/src/"
"#,
    );
    let build_zig = build_zig_of(&config);

    assert!(
        build_zig.contains(") orelse \"../../crates/html-to-markdown-ffi/include\";"),
        "got:\n{build_zig}"
    );
    assert!(
        !build_zig.contains("html-to-markdown-rs-ffi"),
        "the crate-name template must not leak back in, got:\n{build_zig}"
    );
}

/// With no `[crates.output] ffi` configured there is nothing better to go on, so the
/// `crates/{name}-ffi` convention is the honest fallback — pinned so the fix above is
/// understood as a precedence change, not as removing the convention.
#[test]
fn ffi_include_default_falls_back_to_the_crate_name_convention_when_unconfigured() {
    let build_zig = build_zig_of(&minimal_config());

    assert!(
        build_zig.contains(") orelse \"../../crates/my-lib-ffi/include\";"),
        "got:\n{build_zig}"
    );
}

/// Relative search paths must be owned by the package build, while absolute `-D` overrides
/// remain cwd-relative lazy paths. This works on both Zig 0.16 and 0.17; `Build.build_root`,
/// which the previous implementation used for rebasing, was removed in Zig 0.17. ~keep
#[test]
fn ffi_search_paths_resolve_against_the_packages_own_build_root() {
    let build_zig = build_zig_of(&minimal_config());

    assert!(
        build_zig.contains("if (std.fs.path.isAbsolute(ffi_path_option))"),
        "got:\n{build_zig}"
    );
    assert!(build_zig.contains("b.path(ffi_path_option);"), "got:\n{build_zig}");
    assert!(build_zig.contains("b.path(ffi_include_option);"), "got:\n{build_zig}");
}

#[test]
fn ffi_header_is_translated_by_the_build_system() {
    let build_zig = build_zig_of(&minimal_config());

    assert!(
        build_zig.contains("const translate_c = b.addTranslateC(.{"),
        "got:\n{build_zig}"
    );
    assert!(
        build_zig.contains("module.addImport(\"c\", translate_c.createModule());"),
        "got:\n{build_zig}"
    );
}

/// The values the `-D` overrides bind must stay directly readable as `orelse "<literal>"`:
/// `snippets::validators::zig::binding_default` reads them straight out of the emitted text to
/// reconstruct `-I` flags, and both migrations below locate the include default the same way. ~keep
#[test]
fn rebasing_keeps_both_option_defaults_readable_as_orelse_literals() {
    let build_zig = build_zig_of(&minimal_config());

    assert!(
            build_zig.contains("const ffi_path_option = b.option([]const u8, \"ffi_path\", \"Path to directory containing libmy_lib_ffi.{dylib,so,dll,a}\") orelse \"../../target/release\";"),
            "got:\n{build_zig}"
        );
    assert!(
            build_zig.contains("const ffi_include_option = b.option([]const u8, \"ffi_include_path\", \"Path to directory containing the FFI C header\") orelse \"../../crates/my-lib-ffi/include\";"),
            "got:\n{build_zig}"
        );
    assert!(
            build_zig.contains(
                "if (std.fs.path.isAbsolute(ffi_path_option))\n        .{ .cwd_relative = ffi_path_option }\n    else\n        b.path(ffi_path_option);"
            ),
            "the scaffold must already match zig fmt continuation indentation:\n{build_zig}"
        );
    assert!(
            build_zig.contains(
                ".root_source_file = if (std.fs.path.isAbsolute(ffi_header))\n            .{ .cwd_relative = ffi_header }\n        else\n            b.path(ffi_header),"
            ),
            "the nested conditional must already match zig fmt indentation:\n{build_zig}"
        );
}

/// Read the module name out of a scaffolded `build.zig` the way the snippet validator does
/// (`snippets::validators::zig`'s `zig_package_module` scans for the same `addModule("`
/// marker), so this test fails for the same reason a real `zig build` of a snippet would.
fn declared_module_name(build_zig: &str) -> &str {
    let marker = "addModule(\"";
    let start = build_zig.find(marker).expect("build.zig declares a module") + marker.len();
    let end = start + build_zig[start..].find('"').expect("module name is terminated");
    &build_zig[start..end]
}

// A documentation snippet's `@import` and the module `build.zig` declares are two producers
// of one name. When they disagree the snippet does not merely look wrong -- `zig build`
// fails outright with `no module named '<x>' available within module 'root'`, which is how
// every generated Zig snippet in a consumer repo failed at once.
//
// This test lives in the scaffold module because it is the only place that can see both
// producers: `scaffold::languages` is private to `scaffold`, while the e2e codegen is `pub`.
// Both names are read from generated output rather than written as literals, so the test
// cannot pin a matching pair of mistakes. `[crates.zig] module_name` is set here precisely
// because it is the discriminating case: without it both sides fall back to the crate name
// and would agree by accident. ~keep
#[test]
fn scaffolded_build_zig_declares_the_module_the_snippet_imports() {
    use crate::e2e::codegen::E2eCodegen as _;

    let config = resolve_config(
        r#"
[workspace]
languages = ["zig"]
[[crates]]
name = "my-lib"
sources = []

[crates.zig]
module_name = "my_lib_rs"
"#,
    );
    let api = ApiSurface {
        functions: vec![trivial_function("ping")],
        ..Default::default()
    };

    let files = scaffold_zig(&api, &config).expect("scaffold");
    let build_zig = &files
        .iter()
        .find(|file| file.path == std::path::Path::new("packages/zig/build.zig"))
        .expect("build.zig must be scaffolded")
        .content;
    let module = declared_module_name(build_zig);

    let mut e2e = crate::e2e::config::E2eConfig::default();
    e2e.call.function = "ping".into();
    let fixture = crate::e2e::fixture::Fixture {
        id: "ping".into(),
        description: "Ping".into(),
        ..Default::default()
    };
    let snippet = crate::e2e::codegen::zig::ZigE2eCodegen
        .render_snippet_body(&fixture, &e2e, &config, &[], &[])
        .expect("snippet renders");

    assert!(
        snippet.contains(&format!("@import(\"{module}\")")),
        "snippet must import the module build.zig declares (`{module}`):\n{snippet}"
    );
}
