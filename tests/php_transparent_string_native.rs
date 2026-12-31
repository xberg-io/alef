//! Free functions that take or return a transparent string: the generated PHP binding crate compiles.

use alef::backends::php::PhpBackend;
use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig};
use std::path::Path;
use std::process::Command;

const CORE: &str = r#"#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[cfg_attr(alef, alef(transparent_string(from = "from_plain", into = "into_plain")))]
pub struct SecretString(String);

impl SecretString {
    pub fn from_plain(value: String) -> Self {
        Self(value)
    }
    pub fn into_plain(self) -> String {
        self.0
    }
}

#[derive(Debug)]
pub struct Failure;

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("failure")
    }
}

impl std::error::Error for Failure {}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[non_exhaustive]
pub enum KeySource {
    Secret { secret: String },
    Anonymous,
}

pub fn source(source: KeySource) -> KeySource {
    source
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Text {
    pub content: String,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(tag = "role", rename_all = "snake_case")]
pub enum Message {
    System(Text),
    User(Text),
    Silent,
}

pub fn message(message: Message) -> Message {
    message
}

pub fn accept(_secret: SecretString) {}

pub fn produce() -> SecretString {
    SecretString::from_plain("x".to_owned())
}

pub fn borrow(_secret: &SecretString, _fallback: Option<&SecretString>) {}

pub fn maybe(secret: Option<SecretString>) -> Option<SecretString> {
    secret
}

pub fn many(secrets: Vec<SecretString>) -> Vec<SecretString> {
    secrets
}

pub fn checked(secret: SecretString) -> Result<SecretString, Failure> {
    Ok(secret)
}

pub async fn later(secret: SecretString) -> SecretString {
    secret
}

pub async fn later_checked(secret: SecretString) -> Result<SecretString, Failure> {
    Ok(secret)
}
"#;

fn write(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("fixture directories");
    std::fs::write(path, content).expect("fixture file");
}

#[test]
#[ignore = "requires Cargo ext-php-rs dependencies and php-config"]
fn should_compile_the_php_binding_when_functions_use_a_transparent_string() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let source = root.join("crates/sample/src/lib.rs");
    write(&source, CORE);
    write(
        &root.join("crates/sample/Cargo.toml"),
        "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
         [dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\n\
         [lints.rust]\nunexpected_cfgs = { level = \"warn\", check-cfg = [\"cfg(alef)\"] }\n",
    );
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample", "0.1.0", None).expect("extracts");
    let raw: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"php\"]\n\
         [[crates]]\nname = \"sample\"\nsources = [\"crates/sample/src/lib.rs\"]\n\
         [crates.package_metadata]\nauthors = [\"Sample Author\"]\nlicense = \"MIT\"\n",
    )
    .expect("configuration");
    let mut config = raw.resolve().expect("resolves").remove(0);
    config.workspace_root = Some(root.to_path_buf());
    let scaffold = alef::scaffold::scaffold(&api, &config, &[Language::Php]).expect("scaffolds");
    let bindings = PhpBackend.generate_bindings(&api, &config).expect("generates");
    let mut manifests = Vec::new();
    for file in scaffold.into_iter().chain(bindings) {
        let path = root.join(&file.path);
        write(&path, &file.content);
        if path.ends_with("Cargo.toml") && file.content.contains("[lib]") {
            manifests.push(path);
        }
    }
    assert_eq!(manifests.len(), 1, "{manifests:?}");
    let manifest = manifests.remove(0);
    let content = std::fs::read_to_string(&manifest).expect("manifest");
    if !content.contains("\n[workspace]") {
        write(&manifest, &format!("{content}\n[workspace]\n"));
    }
    let target = std::env::var_os("ALEF_TRANSPARENT_STRING_TARGET_DIR")
        .map_or_else(|| root.join("target"), std::path::PathBuf::from);
    let result = Command::new("cargo")
        .args(["check", "--quiet", "--manifest-path"])
        .arg(&manifest)
        .current_dir(manifest.parent().expect("crate directory"))
        .env("CARGO_TARGET_DIR", target.join("php"))
        .env("CARGO_INCREMENTAL", "0")
        .env("RUSTC_WRAPPER", "")
        .output()
        .expect("spawns cargo");
    assert!(
        result.status.success(),
        "PHP binding does not compile:\n{}",
        String::from_utf8_lossy(&result.stderr)
    );
}
