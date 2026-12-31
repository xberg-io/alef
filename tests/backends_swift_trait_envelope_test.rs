//! Compiles the adapter generated for a Swift trait bridge and calls it, comparing each fallible
//! method's envelope with the JSON the Rust side decodes `{"ok": T}` from. A missing toolchain
//! skips the run unless `ALEF_REQUIRE_SWIFT` is set.

use std::process::Command;

use alef::backends::swift::SwiftBackend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;
use alef::core::ir::{ApiSurface, MethodDef, PrimitiveType, TypeDef, TypeRef};
use serde_json::{Value, json};

const STUB: &str = r#"import Foundation

final class Stub: SwiftBackendBridge {
    var name: String { "stub" }
    func version() -> String { "1" }
    func initialize() throws {}
    func shutdown() throws {}
    func document() throws -> String { "{\"content\":\"a\"}" }
    func documents() throws -> [String] { ["{\"content\":\"a\"}", "{\"content\":\"b\"}"] }
    func maybeDocuments() throws -> String? { nil }
    func counts() throws -> [UInt32] { [1, 2] }
    func labels() throws -> String { "{\"k\":\"v\"}" }
    func bytes() throws -> Data { Data([1, 2]) }
    func maybeCount() throws -> UInt32? { nil }
    func text() throws -> String { "plain" }
}

let adapter = SwiftBackendAdapter(bridge: Stub())
for envelope in [
    try adapter.documentCall(), try adapter.documentsCall(), try adapter.maybeDocumentsCall(), try adapter.countsCall(),
    try adapter.labelsCall(), try adapter.bytesCall(), try adapter.maybeCountCall(), try adapter.textCall(),
] {
    print(envelope)
}
"#;

fn api() -> ApiSurface {
    let method = |name: &str, return_type: TypeRef| MethodDef {
        name: name.to_string(),
        return_type,
        error_type: Some("Error".to_string()),
        ..MethodDef::default()
    };
    let document = || TypeRef::Named("Document".to_string());
    let list = |inner: TypeRef| TypeRef::Vec(Box::new(inner));
    let optional = |inner: TypeRef| TypeRef::Optional(Box::new(inner));
    let count = || TypeRef::Primitive(PrimitiveType::U32);
    ApiSurface {
        crate_name: "sample".to_string(),
        types: vec![
            TypeDef {
                name: "Backend".to_string(),
                rust_path: "sample::Backend".to_string(),
                is_trait: true,
                methods: vec![
                    method("document", document()),
                    method("documents", list(document())),
                    method("maybe_documents", optional(list(document()))),
                    method("counts", list(count())),
                    method(
                        "labels",
                        TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
                    ),
                    method("bytes", TypeRef::Bytes),
                    method("maybe_count", optional(count())),
                    method("text", TypeRef::String),
                ],
                ..TypeDef::default()
            },
            TypeDef {
                name: "Document".to_string(),
                rust_path: "sample::Document".to_string(),
                has_serde: true,
                ..TypeDef::default()
            },
        ],
        ..ApiSurface::default()
    }
}

#[test]
fn fallible_trait_methods_return_the_json_rust_decodes() {
    let config: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["ffi", "swift"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[[crates.trait_bridges]]
trait_name = "Backend"
super_trait = "Plugin"
register_fn = "register_backend"
"#,
    )
    .expect("config");
    let config = config.resolve().expect("resolves").remove(0);
    let files = SwiftBackend.generate_bindings(&api(), &config).expect("bindings");
    let generated = |name: &str| {
        files
            .iter()
            .find(|file| file.path.ends_with(name))
            .unwrap_or_else(|| panic!("no {name}"))
            .content
            .clone()
    };
    // Apple's `swiftc` matches the installed SDK; a toolchain manager's may not.
    let (program, prefix): (&str, &[&str]) = if cfg!(target_os = "macos") {
        ("xcrun", &["swiftc"])
    } else {
        ("swiftc", &[])
    };
    let found = Command::new(program)
        .args(prefix)
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success());
    if cfg!(windows) || !found {
        assert!(
            std::env::var_os("ALEF_REQUIRE_SWIFT").is_none(),
            "ALEF_REQUIRE_SWIFT is set but swiftc is unavailable"
        );
        return;
    }
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    let adapter = generated("SwiftBackendBridge.swift").replace("import RustBridge\n", "");
    let plugin = generated("SwiftPluginBridge.swift").replace("import RustBridge\n", "");
    std::fs::write(root.join("Adapter.swift"), &adapter).expect("adapter");
    std::fs::write(root.join("Plugin.swift"), plugin).expect("plugin protocol");
    std::fs::write(root.join("main.swift"), STUB).expect("stub");
    let compiled = Command::new(program)
        .args(prefix)
        .args(["Adapter.swift", "Plugin.swift", "main.swift", "-o", "probe"])
        .current_dir(root)
        .output()
        .expect("runs swiftc");
    assert!(
        compiled.status.success(),
        "{}\n{adapter}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    let output = Command::new(root.join("probe")).output().expect("runs the probe");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let envelopes: Vec<Value> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap_or_else(|error| panic!("{error}: {line}")))
        .collect();
    assert_eq!(
        envelopes,
        [
            json!({"ok": {"content": "a"}}),
            json!({"ok": [{"content": "a"}, {"content": "b"}]}),
            json!({"ok": null}),
            json!({"ok": [1, 2]}),
            json!({"ok": {"k": "v"}}),
            json!({"ok": [1, 2]}),
            json!({"ok": null}),
            json!({"ok": "plain"}),
        ],
        "{adapter}"
    );
}
