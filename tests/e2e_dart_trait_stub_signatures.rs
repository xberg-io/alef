//! Generated Dart trait-bridge stubs must override the generated binding interface with the exact
//! types it declares (alef#1428).

use alef::backends::dart::DartBackend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;
use alef::e2e::codegen::E2eCodegen;
use alef::e2e::codegen::dart::DartE2eCodegen;
use alef::e2e::fixture::{Fixture, FixtureGroup};

const CORE: &str = r#"
use std::collections::HashMap;

pub trait SizeBackend: Send + Sync {
    fn dimensions(&self) -> usize;
    fn count_tokens(&self, text: String) -> u64;
    fn maximum(&self, limit: usize) -> Option<usize>;
    fn offsets(&self, ids: Vec<u64>) -> Vec<usize>;
    fn nested(&self, rows: Vec<Vec<usize>>) -> Vec<Option<u64>>;
    fn tallies(&self, seen: HashMap<String, usize>) -> HashMap<String, u64>;
    fn signed(&self, value: isize) -> i64;
    fn capped(&self, cap: Option<usize>, ids: Option<Vec<u64>>) -> bool;
}

pub fn register_size_backend(backend: Box<dyn SizeBackend>) {}
"#;

const TOML: &str = r#"
[workspace]
languages = ["dart"]

[[crates]]
name = "sample_crate"
sources = ["src/lib.rs"]

[crates.dart]
pubspec_name = "sample_crate"

[[crates.trait_bridges]]
trait_name = "SizeBackend"
register_fn = "register_size_backend"

[crates.e2e]
fixtures = "fixtures"
output = "e2e"

[crates.e2e.call]
function = "register_size_backend"
returns_void = true

[[crates.e2e.call.args]]
name = "backend"
field = "input.backend"
type = "test_backend"
trait = "SizeBackend"
"#;

struct Generated {
    traits: String,
    test_file: String,
}

fn generate() -> Generated {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("lib.rs");
    std::fs::write(&source, CORE).unwrap();
    let api = alef::extract::extractor::extract(&[&source], "sample_crate", "1.0.0", None).unwrap();
    let config: NewAlefConfig = toml::from_str(TOML).unwrap();
    let resolved = config.clone().resolve().unwrap().remove(0);
    let e2e = config.crates[0].e2e.clone().unwrap();
    let fixture: Fixture = serde_json::from_value(serde_json::json!({
        "id": "register_backend", "category": "plugin", "description": "register", "input": {}
    }))
    .unwrap();
    let groups = vec![FixtureGroup {
        category: "plugin".to_string(),
        fixtures: vec![fixture],
    }];
    let content = |files: Vec<alef::core::backend::GeneratedFile>, suffix: &str| {
        files
            .into_iter()
            .find(|file| file.path.ends_with(suffix))
            .unwrap_or_else(|| panic!("{suffix} is generated"))
            .content
    };
    Generated {
        traits: content(
            DartBackend.generate_bindings(&api, &resolved).unwrap(),
            "lib/src/traits.dart",
        ),
        test_file: content(
            DartE2eCodegen
                .generate(&groups, &e2e, &resolved, &api.types, &api.enums, &[], &[])
                .unwrap(),
            "plugin_test.dart",
        ),
    }
}

/// The member lines of `class`, as `Future<T> name(params)` without a terminator or body.
fn signatures(source: &str, class: &str) -> Vec<String> {
    let (_, body) = source
        .split_once(class)
        .unwrap_or_else(|| panic!("`{class}` is declared:\n{source}"));
    let (body, _) = body.split_once("\n}").expect("class is closed");
    body.lines()
        .map(str::trim)
        .filter(|line| line.starts_with("Future<"))
        .map(|line| {
            let line = line.split_once(" async").map_or(line, |(signature, _)| signature);
            line.trim_end_matches(';').to_string()
        })
        .collect()
}

#[test]
fn should_declare_stub_methods_with_the_binding_interface_types() {
    let generated = generate();

    let interface = signatures(&generated.traits, "abstract class SizeBackend {");
    let stub = signatures(&generated.test_file, "extends SizeBackend {");

    assert_eq!(interface.len(), 8, "{interface:#?}");
    assert_eq!(stub, interface);
}

#[test]
fn should_return_values_of_the_declared_types_from_stub_methods() {
    let test_file = generate().test_file;

    for member in [
        "Future<BigInt> dimensions() async => BigInt.parse('1');",
        "Future<BigInt> countTokens(String text) async => BigInt.parse('1');",
        "Future<BigInt?> maximum(BigInt limit) async => null;",
        "Future<Uint64List> offsets(Uint64List ids) async => Uint64List.fromList([]);",
        "Future<bool> capped(BigInt? cap, Uint64List? ids) async => false;",
        "async => [];",
        "async => {};",
        "Future<int> signed(int value) async => 1;",
    ] {
        assert!(test_file.contains(member), "missing `{member}`:\n{test_file}");
    }
    assert!(
        test_file.contains("import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';"),
        "`Uint64List` needs flutter_rust_bridge's list:\n{test_file}"
    );
}

#[test]
#[ignore = "requires Dart on PATH and fetches flutter_rust_bridge from pub"]
fn should_pass_dart_analyze_when_a_stub_extends_the_binding_interface() {
    let generated = generate();
    let (_, class) = generated.test_file.split_once("class TestStub").unwrap();
    let (class, _) = class.split_once("\n}").unwrap();
    let imports: String = generated
        .test_file
        .lines()
        .filter(|line| line.starts_with("import ") && !line.contains("package:test/") && !line.contains("sample_crate"))
        .map(|line| format!("{line}\n"))
        .collect();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    // The interface imports the FRB-generated bindings, which only codegen produces.
    std::fs::create_dir_all(root.join("lib/sample_crate_bridge_generated")).unwrap();
    for (name, content) in [
        (
            "pubspec.yaml",
            "name: stub_probe\nenvironment:\n  sdk: \">=3.11.0 <4.0.0\"\ndependencies:\n  flutter_rust_bridge: 2.13.0\n"
                .to_string(),
        ),
        ("lib/sample_crate_bridge_generated/lib.dart", String::new()),
        ("lib/traits.dart", generated.traits),
        (
            "lib/stub.dart",
            format!("{imports}import 'traits.dart';\n\nclass TestStub{class}\n}}\n"),
        ),
    ] {
        std::fs::write(root.join(name), content).unwrap();
    }

    for arguments in [
        &["pub", "get"][..],
        &["analyze", "--fatal-warnings", "lib/stub.dart"][..],
    ] {
        let output = std::process::Command::new("dart")
            .args(arguments)
            .current_dir(root)
            .output()
            .expect("run dart");
        assert!(
            output.status.success(),
            "dart {arguments:?}:\n{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
