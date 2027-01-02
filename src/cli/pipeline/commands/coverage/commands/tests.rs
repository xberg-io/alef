//! The built commands run against a minimal binding package and suite with the real toolchains. Each
//! package has one function the suite calls and one it does not.

use std::path::Path;

use super::*;
use crate::cli::pipeline::commands::coverage::{collect, default_e2e_coverage};

fn write(root: &Path, path: &str, content: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
    std::fs::write(path, content).expect("source");
}

fn config(language: &str) -> ResolvedCrateConfig {
    let parsed: crate::core::config::NewAlefConfig = toml::from_str(&format!(
        r#"
[workspace]
languages = ["{language}"]
[[crates]]
name = "lib"
sources = ["src/lib.rs"]
[crates.e2e]
fixtures = "fixtures"
output = "e2e"
[crates.e2e.call]
function = "run"
"#
    ))
    .expect("config parses");
    parsed.resolve().expect("config resolves").remove(0)
}

/// Covered and total lines after running the built commands in `root`.
fn measure(root: &Path, language: Language) -> (usize, usize) {
    let config = config(&language.to_string());
    let commands = default_e2e_coverage(&config, language).expect("instrumented");
    for command in &commands {
        let status = std::process::Command::new("sh")
            .args(["-c", command])
            .current_dir(root)
            .status()
            .expect("run sh");
        assert!(status.success(), "{command}");
    }
    let rows = collect(&config, root, &[language]).expect("collect");
    (rows[0].covered, rows[0].total)
}

#[test]
#[ignore = "requires the Dart SDK and pub.dev"]
fn dart_commands_measure_the_binding_package() {
    let dir = tempfile::tempdir().expect("workspace");
    let root = dir.path();
    let sdk = "environment:\n  sdk: ^3.5.0\n";
    write(root, "packages/dart/pubspec.yaml", &format!("name: lib\n{sdk}"));
    write(
        root,
        "packages/dart/lib/lib.dart",
        "int used() {\n  return 1;\n}\n\nint unused() {\n  return 2;\n}\n",
    );
    write(
        root,
        "e2e/dart/pubspec.yaml",
        &format!(
            "name: suite\n{sdk}dependencies:\n  lib:\n    path: ../../packages/dart\ndev_dependencies:\n  test: any\n"
        ),
    );
    write(
        root,
        "e2e/dart/test/lib_test.dart",
        "import 'package:lib/lib.dart';\nimport 'package:test/test.dart';\n\n\
         void main() {\n  test('used', () => expect(used(), 1));\n}\n",
    );

    // Dart counts the two executable lines, one per function.
    assert_eq!(measure(root, Language::Dart), (1, 2));
}

#[test]
#[ignore = "requires a Swift toolchain"]
fn swift_commands_measure_the_binding_package() {
    let dir = tempfile::tempdir().expect("workspace");
    let root = dir.path();
    let manifest = |name: &str, body: &str| {
        format!(
            "// swift-tools-version: 5.9\nimport PackageDescription\nlet package = Package(name: \"{name}\", {body})\n"
        )
    };
    write(
        root,
        "packages/swift/Package.swift",
        &manifest(
            "Lib",
            "products: [.library(name: \"Lib\", targets: [\"Lib\"])], targets: [.target(name: \"Lib\")]",
        ),
    );
    write(
        root,
        "packages/swift/Sources/Lib/Lib.swift",
        "public func used() -> Int {\n    return 1\n}\n\npublic func unused() -> Int {\n    return 2\n}\n",
    );
    write(
        root,
        "e2e/swift_e2e/Package.swift",
        &manifest(
            "Suite",
            "dependencies: [.package(path: \"../../packages/swift\")], targets: [.testTarget(name: \"SuiteTests\", \
             dependencies: [.product(name: \"Lib\", package: \"swift\")])]",
        ),
    );
    write(
        root,
        "e2e/swift_e2e/Tests/SuiteTests/SuiteTests.swift",
        // Swift Testing ships with the command line tools too, unlike XCTest.
        "import Lib\nimport Testing\n\n@Test func usedReturnsOne() {\n    #expect(used() == 1)\n}\n",
    );

    assert_eq!(measure(root, Language::Swift), (3, 6));
}
