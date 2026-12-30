//! `alef verify` must not stay green when a formatter-dependent generated file loses a public
//! member (alef#989).
//!
//! The Swift bridge is the clearest repro: `MaterializeSwiftBridge` writes the bridge straight
//! from swift-bridge's build output, so `alef verify` could never byte-compare it and reported it
//! only as "NOT CHECKED". This fixture generates a real (fake-build-output) bridge, then removes
//! one public function from the committed copy and asserts verification names it.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const BINDING_CRATE_NAME: &str = "structural-fixture-swift";

fn alef() -> Command {
    Command::new(env!("CARGO_BIN_EXE_alef"))
}

fn fixture() -> tempfile::TempDir {
    let directory = tempfile::tempdir().expect("temporary project");
    let root = directory.path();
    std::fs::create_dir_all(root.join("src")).expect("create src");
    std::fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"structural-fixture\"\nversion = \"0.1.0\"\nedition = \"2024\"\nlicense = \"MIT\"\n",
    )
    .expect("write Cargo.toml");
    std::fs::write(root.join("Cargo.lock"), "").expect("write Cargo.lock");
    std::fs::write(
        root.join("src/lib.rs"),
        "pub struct AssistantMessage;\n\nimpl AssistantMessage {\n    pub fn thought_signatures(&self) -> String {\n        String::new()\n    }\n}\n",
    )
    .expect("write source");
    std::fs::write(
        root.join("alef.toml"),
        "[workspace]\nlanguages = [\"swift\"]\n\n[workspace.scaffold]\nrepository = \"https://example.invalid/structural/fixture\"\nlicense = \"MIT\"\nauthors = [\"Sample Author <sample@example.invalid>\"]\ndescription = \"Structural verification fixture\"\n\n[workspace.package_metadata]\nlicense = \"MIT\"\n\n[[crates]]\nname = \"structural-fixture\"\nsources = [\"src/lib.rs\"]\nversion_from = \"Cargo.toml\"\n",
    )
    .expect("write alef.toml");
    std::fs::write(root.join("LICENSE"), "license text\n").expect("write LICENSE");
    // `emit_swift_bridge_files` resolves `package_root` through `Sources/`; create the real tree
    // up front so it does not take its repo-root fallback (the fixture in
    // `post_build_format_order_tests` documents that separate defect).
    std::fs::create_dir_all(root.join("packages/swift/Sources")).expect("create package Sources");
    seed_fake_swift_bridge_output(root);
    directory
}

fn seed_fake_swift_bridge_output(root: &Path) {
    let out = root
        .join("target/release/build")
        .join(format!("{BINDING_CRATE_NAME}-fakehash/out"));
    std::fs::create_dir_all(out.join(BINDING_CRATE_NAME)).expect("create fake swift-bridge output");
    std::fs::write(
        out.join("SwiftBridgeCore.swift"),
        "import Foundation\n\npublic struct RustString {\n    public let ptr: UnsafeRawPointer\n}\n",
    )
    .expect("write core swift");
    std::fs::write(
        out.join("SwiftBridgeCore.h"),
        "typedef struct RustStr {\n  uint8_t *const start;\n  uintptr_t len;\n} RustStr;\n",
    )
    .expect("write core header");
    std::fs::write(
        out.join(BINDING_CRATE_NAME)
            .join(format!("{BINDING_CRATE_NAME}.swift")),
        "import Foundation\n\nextension AssistantMessageRef {\n    public func thoughtSignatures() -> RustString {\n        RustString(ptr: __swift_bridge__$AssistantMessage$thought_signatures(ptr))\n    }\n\n    public func text() -> RustString {\n        RustString(ptr: __swift_bridge__$AssistantMessage$text(ptr))\n    }\n}\n",
    )
    .expect("write crate swift");
    std::fs::write(
        out.join(BINDING_CRATE_NAME).join(format!("{BINDING_CRATE_NAME}.h")),
        "typedef struct DemoOpaque {\n  void *const ptr;\n} DemoOpaque;\n",
    )
    .expect("write crate header");
}

fn bridge_path(root: &Path) -> PathBuf {
    root.join("packages/swift/Sources/RustBridge")
        .join(format!("{BINDING_CRATE_NAME}.swift"))
}

fn run(command: &mut Command, root: &Path) -> Output {
    command
        .current_dir(root)
        .env("ALEF_SKIP_COMMANDS", "cargo")
        .env("CARGO_TARGET_DIR", root.join("target"))
        .output()
        .expect("run alef")
}

fn generate(root: &Path) -> Output {
    // `alef all`, not `alef generate`: only the full pipeline writes the scaffold, README and
    // docs the freshness checks expect, so the fixture is otherwise a tree with missing managed
    // files and verification could not isolate the bridge finding.
    let output = run(alef().args(["all", "--skip-frb", "--skip-snippet-validation"]), root);
    assert!(
        output.status.success(),
        "alef all failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn verify(root: &Path) -> Output {
    run(alef().args(["verify"]), root)
}

fn remove_function(content: &str, name: &str) -> String {
    let lines: Vec<&str> = content.lines().collect();
    let start = lines
        .iter()
        .position(|line| line.contains(name))
        .unwrap_or_else(|| panic!("fixture bridge is missing `{name}`:\n{content}"));
    let mut end = start;
    let mut depth = 0i32;
    let mut opened = false;
    while end < lines.len() {
        for character in lines[end].chars() {
            match character {
                '{' => {
                    depth += 1;
                    opened = true;
                }
                '}' => depth -= 1,
                _ => {}
            }
        }
        end += 1;
        if opened && depth == 0 {
            break;
        }
    }
    let mut edited = lines[..start].to_vec();
    edited.extend_from_slice(&lines[end..]);
    edited.join("\n") + "\n"
}

/// THE alef#989 REPRO: delete one public accessor from the committed Swift bridge. Verification
/// must fail and must name the member, not merely report that the file is "NOT CHECKED".
#[test]
fn verify_fails_and_names_a_member_removed_from_the_swift_bridge() {
    let directory = fixture();
    let root = directory.path();
    generate(root);

    let bridge = bridge_path(root);
    let committed = std::fs::read_to_string(&bridge).expect("generated Swift bridge");
    assert!(
        committed.contains("thoughtSignatures"),
        "sanity: the fixture bridge must contain the member before it is removed:\n{committed}"
    );
    std::fs::write(&bridge, remove_function(&committed, "thoughtSignatures")).expect("edit bridge");

    let output = verify(root);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(
        output.status.code(),
        Some(1),
        "verification stayed green after a public bridge member was deleted:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(
        stdout.contains("thoughtSignatures"),
        "the finding must name the deleted member:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(
        stdout.contains("Generated files drifted from a fresh render detected"),
        "the deletion must be reported under the drift heading:\nstdout:\n{stdout}"
    );
}

/// The control: a formatting-only edit keeps every declaration, so the same file must pass and
/// the report must say the structural surface was checked rather than byte-compared.
#[test]
fn verify_passes_when_the_swift_bridge_is_only_reformatted() {
    let directory = fixture();
    let root = directory.path();
    generate(root);

    let bridge = bridge_path(root);
    let committed = std::fs::read_to_string(&bridge).expect("generated Swift bridge");
    let reformatted = committed
        .replace("    public func", "  public func")
        .replace(" -> ", "->");
    assert_ne!(reformatted, committed, "the fixture edit must change formatting");
    std::fs::write(&bridge, reformatted).expect("reformat bridge");

    let output = verify(root);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(
        output.status.code(),
        Some(0),
        "a formatting-only bridge edit must still verify clean:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(
        stdout.contains("structural surface verified:"),
        "the report must distinguish a structural pass from a byte comparison:\nstdout:\n{stdout}"
    );
    // The report renders repo-relative paths with forward slashes on every platform; a Windows
    // `Path::display()` uses backslashes, so normalize both sides before comparing. ~keep
    let bridge_relative = bridge
        .strip_prefix(root)
        .expect("the bridge lives under the fixture root")
        .to_string_lossy()
        .replace('\\', "/");
    assert!(
        stdout.replace('\\', "/").contains(&bridge_relative),
        "the structural pass must name the bridge file:\nstdout:\n{stdout}"
    );
    assert!(
        stdout.contains("verified by structural surface, not bytes"),
        "the closing sign-off must not read like a fully byte-compared run:\nstdout:\n{stdout}"
    );
}
