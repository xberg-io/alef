//! End-to-end regression coverage for alef #536/#538: a cfg-gated enum variant (host-owned and
//! foreign-owned) run through the REAL `WasmBackend::generate_bindings` path, not a direct
//! `enums::gen_enum` / `conversions::gen_enum_from_*_cfg` call.
//!
//! Split out of `tests.rs` (which crossed the 1,000-line cap) rather than folded into it, since
//! this is a self-contained concept -- the production wiring of `configured_features` -- with its
//! own fixtures, distinct from the rest of that file's `Cargo.toml`/struct/method coverage.

use super::WasmBackend;
use crate::core::backend::Backend;
use crate::core::config::{NewAlefConfig, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, EnumDef, EnumVariant, FunctionDef, ParamDef, TypeRef};

/// alef #536/#538: production once passed `None` for `configured_features` at this exact call
/// site, so `enums::gen_enum`'s declaration was always unconditional while its conversion arm
/// stayed `#[cfg(...)]`-gated -- a mismatch a unit test calling `gen_enum` directly cannot catch,
/// since it supplies `configured_features` by hand. Only `WasmBackend::generate_bindings` itself
/// proves `expand_configured_features`'s result actually reaches the enum declaration. Shared by
/// every test in this file -- the config shape (one optional configured feature) is identical
/// whether the enum under test is host-owned or foreign-owned. ~keep
fn wasm_config_with_feature(configured_feature: Option<&str>) -> ResolvedCrateConfig {
    let features_line = configured_feature
        .map(|f| format!("features = [\"{f}\"]\n"))
        .unwrap_or_default();
    let toml_src = format!(
        "[workspace]\nlanguages = [\"wasm\"]\n[[crates]]\nname = \"test-lib\"\nsources = [\"src/lib.rs\"]\n\
         [crates.wasm]\n{features_line}"
    );
    let cfg: NewAlefConfig = toml::from_str(&toml_src).unwrap();
    cfg.resolve().unwrap().remove(0)
}

fn host_cfg_enum_api() -> ApiSurface {
    ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        enums: vec![EnumDef {
            name: "RenderMode".to_string(),
            rust_path: "test_lib::RenderMode".to_string(),
            variants: vec![
                EnumVariant {
                    name: "Fast".to_string(),
                    ..Default::default()
                },
                EnumVariant {
                    name: "Extended".to_string(),
                    cfg: Some(r#"feature = "extended-mode""#.to_string()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn lib_rs_content(files: &[crate::core::backend::GeneratedFile]) -> &str {
    &files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .expect("generate_bindings must emit lib.rs")
        .content
}

/// Slice out just the `#[wasm_bindgen] pub enum WasmRenderMode { ... }` declaration -- the ONLY
/// place a `#[cfg(...)]` attribute is actually invalid (rustwasm/wasm-bindgen#2058). A plain
/// `impl From<test_lib::RenderMode> for WasmRenderMode` conversion arm legitimately keeps its own
/// `#[cfg(...)]` guard elsewhere in the same file (it is an ordinary, non-macro-annotated `impl`
/// block matching the REAL core type, unaffected by the macro limitation), so asserting over the
/// whole file would fail on that correct, unrelated cfg and prove nothing about the declaration
/// this test exists to check. ~keep
fn wasm_render_mode_declaration(lib_rs: &str) -> &str {
    let start = lib_rs
        .find("pub enum WasmRenderMode {")
        .expect("generated crate must declare the WasmRenderMode enum");
    let end = lib_rs[start..]
        .find('}')
        .map(|i| start + i + 1)
        .expect("enum declaration must close");
    &lib_rs[start..end]
}

#[test]
fn generate_bindings_declares_host_cfg_variant_when_feature_configured_end_to_end() {
    let api = host_cfg_enum_api();
    let config = wasm_config_with_feature(Some("extended-mode"));
    let files = WasmBackend.generate_bindings(&api, &config).unwrap();
    let lib_rs = lib_rs_content(&files);
    let declaration = wasm_render_mode_declaration(lib_rs);

    assert!(
        !declaration.contains("#[cfg("),
        "no wasm_bindgen enum variant may ever carry a #[cfg(...)] attribute \
         (rustwasm/wasm-bindgen#2058), got:\n{declaration}"
    );
    assert!(
        lib_rs.contains("$($variants)*     Extended = 1,"),
        "the configured variant must reach the generated crate through the real \
         WasmBackend::generate_bindings path, got:\n{lib_rs}"
    );
}

#[test]
fn generate_bindings_declares_forwarded_host_cfg_variant_when_feature_not_configured_end_to_end() {
    let api = host_cfg_enum_api();
    let config = wasm_config_with_feature(None);
    let files = WasmBackend.generate_bindings(&api, &config).unwrap();
    let lib_rs = lib_rs_content(&files);
    let declaration = wasm_render_mode_declaration(lib_rs);

    assert!(
        !declaration.contains("#[cfg("),
        "no wasm_bindgen enum variant may ever carry a #[cfg(...)] attribute \
         (rustwasm/wasm-bindgen#2058), got:\n{declaration}"
    );
    assert!(
        lib_rs.contains("$($variants)*     Extended = 1,"),
        "the wrapper forwards the feature, so its `--features` build needs the variant, got:\n{lib_rs}"
    );
}

/// alef #538: a FOREIGN (dependency-owned) cfg-gated enum variant. `configured_features_set`
/// (`mod.rs`) was already threaded into the enum DECLARATION path (`gen_enum`, tested above), but
/// the CONVERSION path's `ConversionConfig` was built without `configured_features` set, so
/// `codegen::conversions::enums::has_unresolved_foreign_cfg_variants` always saw `None` and had to
/// assume the foreign variant might still exist -- emitting a trailing `_ => Default::default()`
/// catch-all that is unreachable (and therefore a `cargo clippy -- -D warnings` failure) once the
/// binding's own feature set actually proves the foreign variant can never appear. Only driving
/// the real `WasmBackend::generate_bindings` path (not a direct `conversions::gen_enum_from_*_cfg`
/// call, which takes `ConversionConfig` by hand) proves the fix is actually wired into
/// production. ~keep
fn foreign_cfg_enum_api() -> ApiSurface {
    ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        enums: vec![EnumDef {
            name: "RoutingStrategy".to_string(),
            // A different first path segment than the crate's own `core_import` ("test_lib") is
            // what `is_host_owned_rust_path` reads to classify this enum -- and every one of its
            // cfg-gated variants -- as FOREIGN. ~keep
            rust_path: "dep_crate::RoutingStrategy".to_string(),
            variants: vec![
                EnumVariant {
                    name: "Primary".to_string(),
                    ..Default::default()
                },
                EnumVariant {
                    name: "Extra".to_string(),
                    cfg: Some(r#"feature = "extra-tier""#.to_string()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        }],
        ..Default::default()
    }
}

/// Like `foreign_cfg_enum_api`, but also declares a function taking the enum as a PARAMETER
/// (not just a return type) -- `impl From<BindingEnum> for CoreType` is only generated for
/// types `input_type_names` finds among parameter types, so the plain `foreign_cfg_enum_api`
/// fixture (return-type-only) never exercises the binding->core direction at all. ~keep
fn foreign_cfg_enum_api_with_param_function() -> ApiSurface {
    let mut api = foreign_cfg_enum_api();
    api.functions.push(FunctionDef {
        name: "set_routing_strategy".to_string(),
        rust_path: "test_lib::set_routing_strategy".to_string(),
        params: vec![ParamDef {
            name: "strategy".to_string(),
            ty: TypeRef::Named("RoutingStrategy".to_string()),
            ..Default::default()
        }],
        return_type: TypeRef::Unit,
        ..Default::default()
    });
    api
}

/// Slice out the `impl From<dep_crate::RoutingStrategy> for WasmRoutingStrategy { ... }`
/// core-to-binding conversion -- the arm this task's fix touches (`gen_enum_from_core_to_binding_cfg`
/// is what wasm's `ConversionConfig.configured_features` now reaches). ~keep
fn core_to_binding_conversion(lib_rs: &str) -> &str {
    let start = lib_rs
        .find("impl From<dep_crate::RoutingStrategy> for WasmRoutingStrategy {")
        .expect("generated crate must convert the foreign enum from core to the binding type");
    let end = lib_rs[start..]
        .find("\n}")
        .map(|i| start + i + 2)
        .expect("conversion impl must close");
    &lib_rs[start..end]
}

/// Slice out the `impl From<WasmRoutingStrategy> for dep_crate::RoutingStrategy { ... }`
/// binding-to-core conversion -- unlike `core_to_binding_conversion` above, this direction
/// matches over the WASM wrapper enum itself, which `enums::gen_enum`'s foreign-variant branch
/// (`enum_variant_declaration_without_cfg_attribute`, `None` for foreign) keeps unconditionally
/// regardless of `configured_features`. ~keep
fn binding_to_core_conversion(lib_rs: &str) -> &str {
    let start = lib_rs
        .find("impl From<WasmRoutingStrategy> for dep_crate::RoutingStrategy {")
        .expect("generated crate must convert the binding enum back to the foreign core type");
    let end = lib_rs[start..]
        .find("\n}")
        .map(|i| start + i + 2)
        .expect("conversion impl must close");
    &lib_rs[start..end]
}

#[test]
fn generate_bindings_omits_unreachable_catch_all_for_foreign_variant_proven_unreachable_end_to_end() {
    let api = foreign_cfg_enum_api();
    // The binding does NOT enable "extra-tier", so the foreign `Extra` variant is provably
    // unreachable for this build: the dependency itself never compiles that variant in.
    let config = wasm_config_with_feature(None);
    let files = WasmBackend.generate_bindings(&api, &config).unwrap();
    let lib_rs = lib_rs_content(&files);
    let conversion = core_to_binding_conversion(lib_rs);

    assert!(
        !conversion.contains("_ => Default::default(),"),
        "a foreign cfg-gated variant proven unreachable by this binding's own configured feature \
         set must not leave behind an unreachable catch-all (a cargo clippy -D warnings failure), \
         got:\n{conversion}"
    );
}

/// Positive control for the test above: when the gating feature IS configured (so the foreign
/// variant is NOT proven unreachable), the catch-all must still be emitted -- otherwise the fix
/// would have overcorrected into "never emit a catch-all," which trades one build failure
/// (unreachable pattern) for another (non-exhaustive match, since the arm itself is still always
/// dropped for a foreign variant -- see `emit_cfg_gated_arm`). ~keep
#[test]
fn generate_bindings_keeps_catch_all_for_foreign_variant_not_proven_unreachable_end_to_end() {
    let api = foreign_cfg_enum_api();
    let config = wasm_config_with_feature(Some("extra-tier"));
    let files = WasmBackend.generate_bindings(&api, &config).unwrap();
    let lib_rs = lib_rs_content(&files);
    let conversion = core_to_binding_conversion(lib_rs);

    assert!(
        conversion.contains("_ => Default::default(),"),
        "a foreign cfg-gated variant that is NOT proven unreachable must keep the catch-all so the \
         match stays exhaustive, got:\n{conversion}"
    );
}

/// THE E0004 REGRESSION this task fixes, reproduced end to end: the WASM wrapper enum's
/// foreign-variant declaration branch keeps `Extra` unconditionally regardless of
/// `configured_features` (see `binding_to_core_conversion`'s doc comment), so
/// `impl From<WasmRoutingStrategy> for dep_crate::RoutingStrategy` still needs its catch-all even
/// though this binding's own configured feature set proves the CORE dependency's own `Extra`
/// variant unreachable. Before this task's fix, `has_unresolved_foreign_cfg_variants` resolved
/// both conversion directions from the same core-side proof and this test failed with the
/// catch-all missing (`error[E0004]: non-exhaustive patterns`). ~keep
#[test]
fn generate_bindings_keeps_binding_to_core_catch_all_for_foreign_variant_proven_unreachable_end_to_end() {
    let api = foreign_cfg_enum_api_with_param_function();
    let config = wasm_config_with_feature(None);
    let files = WasmBackend.generate_bindings(&api, &config).unwrap();
    let lib_rs = lib_rs_content(&files);
    let conversion = binding_to_core_conversion(lib_rs);

    assert!(
        conversion.contains("_ => Default::default(),"),
        "the WASM wrapper enum keeps a foreign cfg-gated variant unconditionally regardless of \
         configured_features, so the binding->core match must keep its catch-all even when the \
         core dependency's own variant is proven unreachable -- omitting it is \
         error[E0004]: non-exhaustive patterns, got:\n{conversion}"
    );
}
