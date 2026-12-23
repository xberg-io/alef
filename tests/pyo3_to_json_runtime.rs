use alef::backends::pyo3::Pyo3Backend;
use alef::core::backend::Backend;
use alef::core::config::{NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::ApiSurface;
use std::path::Path;
use std::process::Command;

#[path = "support/python_native.rs"]
mod python_native;

const CORE: &str = r#"
// The private and skipped fields model core state the binding never reads.
#![allow(dead_code)]
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Span {
    pub start: u32,
}

#[derive(Clone, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "plain-text")]
    Text,
    Table,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Document {
    pub mime_type: String,
    #[serde(rename = "type")]
    pub kind: Kind,
    pub spans: Vec<Span>,
    #[serde(skip)]
    pub cache: u32,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Guarded {
    pub value: u32,
    secret: u32,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Cached {
    pub content: String,
    #[cfg(not(any()))]
    pub gated: u32,
    #[serde(skip)]
    #[cfg_attr(alef, alef(skip))]
    internal_cache: Option<u64>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Envelope {
    pub results: Vec<Cached>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct SerializedSecret {
    pub value: u32,
    #[cfg_attr(alef, alef(skip))]
    secret: u32,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct OmittedSecret {
    pub value: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(alef, alef(skip))]
    secret: Option<u32>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct VisibleSecret {
    pub value: u32,
    #[serde(skip)]
    secret: u32,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct NoDefault {
    pub value: u32,
    #[serde(skip)]
    #[cfg_attr(alef, alef(skip))]
    secret: u32,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(into = "Span")]
pub struct Converted {
    pub start: u32,
    #[serde(skip)]
    #[cfg_attr(alef, alef(skip))]
    secret: u32,
}

impl From<Converted> for Span {
    fn from(value: Converted) -> Self {
        Self { start: value.start + value.secret }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct CarriedPublic {
    pub value: u32,
    #[cfg_attr(alef, alef(skip))]
    pub hidden: u32,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct DroppedPublic {
    pub value: u32,
    #[cfg(not(any()))]
    #[cfg_attr(alef, alef(skip))]
    pub hidden: u32,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct HoldsDropped {
    pub inner: DroppedPublic,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct SkippedPublic {
    pub value: u32,
    #[serde(skip)]
    #[cfg(not(any()))]
    #[cfg_attr(alef, alef(skip))]
    pub hidden: u32,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(into = "Span")]
pub struct ConvertedPublic {
    pub start: u32,
    #[serde(skip)]
    #[cfg(not(any()))]
    #[cfg_attr(alef, alef(skip))]
    pub secret: u32,
}

impl From<ConvertedPublic> for Span {
    fn from(value: ConvertedPublic) -> Self {
        Self { start: value.start + value.secret }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub enum Choice {
    Plain(Span),
    Secret(SerializedSecret),
}

#[derive(Clone, Serialize, Deserialize)]
pub enum Nested {
    Inner { choice: Option<Choice> },
}

#[derive(Clone, Serialize, Deserialize)]
pub enum Faithful {
    Span { span: Span },
    Count(u32),
}

#[derive(Clone, Serialize, Deserialize)]
pub struct HoldsChoice {
    pub choice: Choice,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct HoldsNested {
    pub items: Vec<Nested>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct HoldsFaithful {
    pub item: Faithful,
}

#[derive(Clone, Deserialize)]
pub struct Request {
    pub value: u32,
}
"#;

const PROBE: &str = r##"
#[cfg(test)]
mod probe {
    #[test]
    fn data_enum_payload_survives_to_json() {
        let payload = r#"{"choice":{"Secret":{"value":1,"secret":7}}}"#;
        let first = super::HoldsChoice::from_json(payload.to_string()).unwrap().to_json().unwrap();
        assert_eq!(first, payload);
    }

    #[test]
    fn to_json_round_trips_through_from_json() {
        let payload = r#"{"mimeType":"text/html","type":"plain-text","spans":[{"start":3}]}"#;
        let first = super::Document::from_json(payload.to_string()).unwrap().to_json().unwrap();
        assert_eq!(first, payload);
        let second = super::Document::from_json(first.clone()).unwrap().to_json().unwrap();
        assert_eq!(second, first);
    }

    #[test]
    fn skipped_private_state_does_not_change_the_round_trip() {
        let payload = r#"{"results":[{"content":"text","gated":7}]}"#;
        let first = super::Envelope::from_json(payload.to_string()).unwrap().to_json().unwrap();
        assert_eq!(first, payload);
    }

    #[test]
    fn excluded_public_value_is_carried_through_to_json() {
        let payload = r#"{"value":1,"hidden":9}"#;
        let first = super::CarriedPublic::from_json(payload.to_string()).unwrap().to_json().unwrap();
        assert_eq!(first, payload);
    }
}
"##;

fn surface(root: &Path) -> (ApiSurface, ResolvedCrateConfig) {
    write(
        root,
        "sample-core/Cargo.toml",
        "[package]\nname='sample-core'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nserde={version='1',features=['derive']}\n[lints.rust]\nunexpected_cfgs={level='warn',check-cfg=['cfg(alef)']}\n",
    );
    write(root, "sample-core/src/lib.rs", CORE);
    let source = root.join("sample-core/src/lib.rs");
    let api = alef::extract::extractor::extract(&[&source], "sample-core", "0.1.0", None).unwrap();
    // The backend reads the binding crate's manifest to decide whether serde is available.
    write(
        root,
        "sample-py/Cargo.toml",
        "[package]\nname='to-json-probe'\nversion='0.0.0'\nedition='2024'\n[dependencies]\nsample-core={path='../sample-core'}\npyo3={version='0.30',features=['auto-initialize']}\nserde={version='1',features=['derive']}\nserde_json='1'\n",
    );
    let mut config = toml::from_str::<NewAlefConfig>(
        "[workspace]\nlanguages=['python']\n[[crates]]\nname='sample-core'\nsources=[]\n[crates.python]\nmodule_name='_sample'\n[crates.python.stubs]\noutput='sample'\n",
    )
    .unwrap()
    .resolve()
    .unwrap()
    .remove(0);
    config.output_paths.insert("python".into(), root.join("sample-py/src"));
    (api, config)
}

#[test]
fn should_emit_to_json_only_where_the_value_serializes_faithfully() {
    let directory = tempfile::tempdir().unwrap();
    let (api, config) = surface(directory.path());
    let stubs = Pyo3Backend.generate_type_stubs(&api, &config).unwrap();
    assert_eq!(stubs.len(), 1);
    let class = |name: &str| {
        let stub = &stubs[0].content;
        let start = stub.find(&format!("class {name}:")).unwrap();
        let rest = &stub[start + 1..];
        rest[..rest.find("\nclass ").unwrap_or(rest.len())].to_string()
    };
    assert!(
        class("Document").contains("def to_json(self) -> str: ..."),
        "{}",
        stubs[0].content
    );
    assert!(class("Span").contains("def to_json(self) -> str: ..."));
    // Private state is not held by the binding, so serializing would invent it.
    assert!(!class("Guarded").contains("def to_json"));
    for name in [
        "Cached",
        "Envelope",
        "CarriedPublic",
        "SkippedPublic",
        "HoldsFaithful",
        "HoldsChoice",
        "HoldsNested",
    ] {
        assert!(class(name).contains("def to_json"), "{name}: {}", stubs[0].content);
    }
    for name in [
        "SerializedSecret",
        "OmittedSecret",
        "VisibleSecret",
        "NoDefault",
        "Converted",
        "DroppedPublic",
        "HoldsDropped",
        "ConvertedPublic",
    ] {
        assert!(!class(name).contains("def to_json"), "{name}");
    }
    // Deserialize without Serialize.
    assert!(!class("Request").contains("def to_json"));
}

#[test]
fn should_round_trip_to_json_through_from_json_in_the_generated_extension() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let (api, config) = surface(root);
    let generated = Pyo3Backend.generate_bindings(&api, &config).unwrap();
    assert_eq!(generated.len(), 1);
    write(
        root,
        "sample-py/src/lib.rs",
        &format!("{}\n{PROBE}", generated[0].content),
    );
    let mut command = Command::new("cargo");
    python_native::configure_python(&mut command);
    let tested = command
        .args(["test", "--quiet", "--lib"])
        .current_dir(root.join("sample-py"))
        .env(
            "CARGO_TARGET_DIR",
            Path::new(env!("CARGO_MANIFEST_DIR")).join("target/pyo3-to-json-probe"),
        )
        .env("RUSTC_WRAPPER", "")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&tested.stdout);
    assert!(
        tested.status.success(),
        "stdout={stdout} stderr={}",
        String::from_utf8_lossy(&tested.stderr)
    );
    assert!(stdout.contains("4 passed"), "{stdout}");
}

fn write(root: &Path, relative: &str, content: &str) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}
