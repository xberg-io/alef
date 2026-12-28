use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use super::{Inputs, generate};
use crate::core::backend::GeneratedFile;
use crate::core::ir::{ApiSurface, EnumDef, TypeDef};
use crate::test_support::toolchain;

const BINDING: &str = include_str!("fixtures/binding.go.fixture");
const BRIDGES: &str = include_str!("fixtures/trait_bridges.go.fixture");

fn api() -> ApiSurface {
    ApiSurface {
        types: vec![TypeDef {
            name: "Point".into(),
            ..TypeDef::default()
        }],
        enums: vec![EnumDef {
            name: "Color".into(),
            ..EnumDef::default()
        }],
        ..ApiSurface::default()
    }
}

fn sources() -> Vec<GeneratedFile> {
    [("binding.go", BINDING), ("trait_bridges.go", BRIDGES)]
        .into_iter()
        .map(|(name, content)| GeneratedFile {
            path: PathBuf::from(name),
            content: content.to_string(),
            generated_header: true,
        })
        .collect()
}

fn run_generator(skips: &[(&str, &str)]) -> anyhow::Result<Vec<GeneratedFile>> {
    let exports: BTreeSet<String> = ["from_json", "to_json", "free"]
        .iter()
        .map(|suffix| format!("demo_point_{suffix}"))
        .collect();
    let skips: BTreeMap<String, String> = skips.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    generate(
        &Inputs {
            api: &api(),
            exports: &exports,
            package: "demo",
            ffi_prefix: "demo",
            ffi_header: "lib.h",
            output_dir: "",
            skips: &skips,
        },
        &sources(),
    )
}

#[test]
fn registries_list_what_the_go_declares_and_name_what_they_leave_out() {
    let files = run_generator(&[("Point.Extra", "free-form")]).expect("generate");
    let registry = &files
        .iter()
        .find(|f| f.path == Path::new("alef_wrapper_registry_test.go"))
        .expect("registry")
        .content;
    for expected in [
        "reflect.TypeFor[Point](),",
        "{ColorRed, ColorBlue}",
        "ShapeDot{}, ShapeCircle{}",
        "\"SessionNew\": SessionNew,",
        "\"Color (native round trip)\"",
        "\"Opaque\"",
        "\"Point.Extra\": \"free-form\"",
    ] {
        assert!(registry.contains(expected), "missing {expected} in:\n{registry}");
    }
    for file in &files {
        assert!(
            file.content.starts_with("//go:build alef_wrapper_tests\n"),
            "{:?}",
            file.path
        );
    }
}

#[test]
fn a_skip_naming_nothing_fails_generation() {
    for key in ["Missing", "Point.Missing"] {
        let error = run_generator(&[(key, "reason")]).expect_err("an unknown skip must fail");
        assert!(error.to_string().contains(key), "{error}");
    }
}

fn go_test(go: &Path, directory: &Path, cflags: &str) -> (bool, String) {
    let output = Command::new(go)
        .args(["test", "-count=1", "-v", "-tags", "alef_wrapper_tests", "./..."])
        .current_dir(directory)
        .env("CGO_ENABLED", "1")
        .env("CGO_CFLAGS", cflags)
        .env("GOPROXY", "off")
        .env("GOSUMDB", "off")
        .env("GOTOOLCHAIN", "local")
        .env("GOWORK", "off")
        .output()
        .expect("execute the Go toolchain");
    let text = [output.stdout, output.stderr].concat();
    (output.status.success(), String::from_utf8_lossy(&text).into_owned())
}

/// The generated suite passes against a faithful native layer, and fails on one that loses a field.
#[test]
fn generated_go_tests_run_and_catch_a_field_the_native_layer_drops() {
    let Some(go) = toolchain::GO.open() else {
        return;
    };
    let directory = tempfile::tempdir().expect("temporary module");
    let directory = directory.path();
    let write = |name: &str, content: &str| std::fs::write(directory.join(name), content).expect("write fixture");
    write("go.mod", "module example.com/demo\n\ngo 1.24\n");
    write("lib.h", include_str!("fixtures/lib.h"));
    write("lib.c", include_str!("fixtures/lib.c"));
    write("binding.go", BINDING);
    write("trait_bridges.go", BRIDGES);
    for file in run_generator(&[]).expect("generate") {
        std::fs::write(directory.join(&file.path), &file.content).expect("write generated test");
    }

    let (passed, output) = go_test(&go, directory, "-O0");
    assert!(passed, "{output}");
    for case in [
        "--- PASS: TestAlefNativeRoundTrip/Point",
        "--- PASS: TestAlefStructCodec/Point",
        "--- PASS: TestAlefVariantCodec/demo.ShapeCircle",
        "--- PASS: TestAlefEnumConstants/Color",
        "--- PASS: TestAlefHandles/SessionNew",
        "--- PASS: TestAlefBridgeCallbacks/Scorer/Score",
        "--- PASS: TestAlefBridgeCallbacks/Scorer/Limit",
        "--- PASS: TestAlefBridgeCallbacks/Scorer/Tune",
        "--- PASS: TestAlefBridgeRegistration/Scorer",
        "--- SKIP: TestAlefSkippedByConfiguration/Opaque",
    ] {
        assert!(output.contains(case), "missing `{case}` in:\n{output}");
    }

    let (passed, output) = go_test(&go, directory, "-O0 -DDEMO_DROPS_A_FIELD");
    assert!(!passed, "a dropped field must fail the suite:\n{output}");
    assert!(output.contains("--- FAIL: TestAlefNativeRoundTrip/Point"), "{output}");
}
