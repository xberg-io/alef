use alef::backends::ffi::FfiBackend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;
use std::path::Path;
use std::process::Command;

const CORE: &str = r#"
use serde::{Deserialize, Serialize, Serializer};

fn serialize_bytes<S: Serializer>(value: &Option<bytes::Bytes>, serializer: S) -> Result<S::Ok, S::Error> {
    value.as_deref().map(<[u8]>::len).serialize(serializer)
}

mod plain_bytes {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(value: &Option<Vec<u8>>, serializer: S) -> Result<S::Ok, S::Error> {
        value.serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Vec<u8>>, D::Error> {
        Option::deserialize(deserializer)
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Input {
    #[serde(serialize_with = "serialize_bytes", skip_serializing_if = "Option::is_none")]
    pub bytes: Option<bytes::Bytes>,
    pub name: Option<String>,
}

impl Input {
    pub fn from_bytes(bytes: Vec<u8>, name: Option<String>) -> Self {
        Self { bytes: Some(bytes.into()), name }
    }

    pub fn from_json_with_bytes(bytes: Vec<u8>, metadata_json: String) -> Result<Self, serde_json::Error> {
        let mut value: Self = serde_json::from_str(&metadata_json)?;
        value.bytes = Some(bytes.into());
        Ok(value)
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Upload {
    #[serde(with = "plain_bytes")]
    pub data: Option<Vec<u8>>,
}

impl Upload {
    pub fn from_bytes(data: Vec<u8>) -> Self {
        Self { data: Some(data) }
    }

    pub fn from_json_with_bytes(data: Vec<u8>, metadata_json: String) -> Result<Self, serde_json::Error> {
        let mut value: Self = serde_json::from_str(&metadata_json)?;
        value.data = Some(data);
        Ok(value)
    }
}
"#;

const PROBE: &str = r##"
#[cfg(test)]
mod probe {
    use super::*;

    #[test]
    fn factory_bytes_are_moved_out_of_the_metadata() {
        let mut handle = insert_handle(sample_core::Input::from_bytes(vec![1, 2, 3], Some("a".into())))
        .unwrap();
        let (mut bytes, mut len) = (std::ptr::null_mut(), 0);
        // SAFETY: every slot is a distinct, writable local.
        let metadata = unsafe { sample_input_alef_take_factory_bytes(&mut handle, &mut bytes, &mut len) };
        assert_eq!(handle, 0);
        // SAFETY: the helper returned an owned C string and an owned buffer of `len` bytes.
        unsafe {
            assert_eq!(std::ffi::CStr::from_ptr(metadata).to_str(), Ok(r#"{"name":"a"}"#));
            assert_eq!(std::slice::from_raw_parts(bytes, len), [1, 2, 3]);
            sample_free_string(metadata);
            sample_free_bytes(bytes, len, len);
        }
    }
}
"##;

#[test]
fn should_emit_a_working_take_factory_bytes_helper_for_custom_serialized_byte_fields() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write(
        root,
        "sample-core/Cargo.toml",
        "[package]\nname='sample-core'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nbytes={version='1',features=['serde']}\nserde={version='1',features=['derive']}\nserde_json='1'\n",
    );
    write(root, "sample-core/src/lib.rs", CORE);
    let source = root.join("sample-core/src/lib.rs");
    let api = alef::extract::extractor::extract(&[&source], "sample-core", "0.1.0", None).unwrap();
    let mut config = toml::from_str::<NewAlefConfig>(
        "[workspace]\nlanguages=['ffi']\n[[crates]]\nname='sample-core'\nsources=[]\n[crates.ffi]\nprefix='sample'\n",
    )
    .unwrap()
    .resolve()
    .unwrap()
    .remove(0);
    config.output_paths.insert("ffi".into(), root.join("sample-ffi/src"));
    let generated = FfiBackend.generate_bindings(&api, &config).unwrap();
    let library = generated.iter().find(|file| file.path.ends_with("lib.rs")).unwrap();
    for symbol in [
        "sample_input_alef_take_factory_bytes",
        "sample_upload_alef_take_factory_bytes",
    ] {
        assert!(library.content.contains(symbol), "missing {symbol}");
    }

    write(
        root,
        "sample-ffi/Cargo.toml",
        "[package]\nname='take-factory-bytes-probe'\nversion='0.0.0'\nedition='2024'\n[dependencies]\nsample-core={path='../sample-core'}\nbytes='1'\nserde={version='1',features=['derive']}\nserde_json='1'\n[workspace]\n",
    );
    write(root, "sample-ffi/src/lib.rs", &format!("{}\n{PROBE}", library.content));
    let tested = Command::new("cargo")
        .args(["test", "--quiet", "--lib"])
        .current_dir(root.join("sample-ffi"))
        .env(
            "CARGO_TARGET_DIR",
            Path::new(env!("CARGO_MANIFEST_DIR")).join("target/ffi-take-factory-bytes-probe"),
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
    assert!(stdout.contains("1 passed"), "{stdout}");
}

fn write(root: &Path, relative: &str, content: &str) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}
