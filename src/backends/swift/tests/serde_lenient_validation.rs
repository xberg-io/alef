//! Issue #1497: a `lenient_serde_types` type stays a Swift struct, and its `*FromJson` helper
//! still rejects what the strict Rust type rejects.

use crate::backends::swift::SwiftBackend;
use crate::core::backend::Backend;
use crate::core::config::NewAlefConfig;

const SOURCE: &str = r#"
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServerConfig {
    pub port: u32,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Deployment {
    pub servers: Vec<ServerConfig>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Fleet {
    pub primary: Option<Deployment>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Label {
    pub text: String,
}
"#;

/// The body of each `*FromJson` helper in the facade generated for `lenient`.
fn helper(lenient: &str, name: &str) -> String {
    let directory = tempfile::tempdir().expect("create source directory");
    let path = directory.path().join("lib.rs");
    std::fs::write(&path, SOURCE).expect("write Rust source");
    let api = crate::extract::extractor::extract(&[path.as_path()], "sample", "0.1.0", None).expect("extract source");
    let config: NewAlefConfig = toml::from_str(&format!(
        "[workspace]\nlanguages = [\"swift\"]\n[[crates]]\nname = \"sample\"\nsources = [\"src/lib.rs\"]\n\
         [crates.swift]\nlenient_serde_types = [{lenient}]\n"
    ))
    .expect("parse fixture configuration");
    let config = config.resolve().expect("resolve configuration").remove(0);
    let files = SwiftBackend.generate_bindings(&api, &config).expect("generate");
    let facade = files
        .iter()
        .find(|file| file.path.ends_with("Sample.swift"))
        .expect("the Swift facade");
    let start = facade
        .content
        .find(&format!("public func {name}(_ json: String)"))
        .unwrap_or_else(|| panic!("{name} is missing:\n{}", facade.content));
    let end = start + facade.content[start..].find("\n}").expect("closing brace");
    facade.content[start..end].to_owned()
}

#[test]
fn should_validate_with_rust_before_decoding_a_lenient_struct() {
    let body = helper("\"ServerConfig\"", "serverConfigFromJson");
    assert_eq!(
        body,
        "public func serverConfigFromJson(_ json: String) throws -> ServerConfig {\n    \
         _ = try alefBridgedCall { try RustBridge.serverConfigFromJson(json) }\n    \
         let data = json.data(using: .utf8) ?? Data()\n    \
         return try JSONDecoder().decode(ServerConfig.self, from: data)"
    );
}

#[test]
fn should_validate_every_helper_whose_document_can_hold_a_lenient_type() {
    for (name, function) in [("Deployment", "deploymentFromJson"), ("Fleet", "fleetFromJson")] {
        let body = helper("\"ServerConfig\"", function);
        assert!(
            body.contains(&format!("try RustBridge.{function}(json)")),
            "{name}: {body}"
        );
    }
    let unrelated = helper("\"ServerConfig\"", "labelFromJson");
    assert!(!unrelated.contains("RustBridge"), "{unrelated}");
}
