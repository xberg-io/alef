//! The header names generator-declared types without the export prefix. cbindgen applies the
//! `[export.rename]` table while the FFI crate builds, so only a real build and a real C compiler
//! show which names a consumer gets.
#![cfg(unix)]

use alef::backends::ffi::FfiBackend;
use alef::core::config::Language;

#[path = "support/ffi_fixture.rs"]
mod ffi_fixture;

const CORE: &str = r#"
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};

pub type Error = String;

#[derive(Clone, Serialize, Deserialize)]
pub struct NodeInfo {
    pub tag: String,
    pub depth: u32,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub enum Outcome {
    #[default]
    Continue,
    Skip,
}

pub trait Walker: Send {
    fn visit_node(&mut self, context: &NodeInfo) -> Outcome {
        let _ = context;
        Outcome::Continue
    }
}

pub type WalkerHandle = Arc<Mutex<dyn Walker + Send>>;

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct RunOptions {
    pub retries: u32,
    #[serde(skip)]
    pub walker: Option<WalkerHandle>,
}

pub trait OcrBackend: Send + Sync {
    fn recognize(&self, image: String) -> Result<String, String>;
}

pub struct OcrRegistry;

impl OcrRegistry {
    pub fn write(&self) -> OcrRegistry {
        OcrRegistry
    }

    pub fn register(&mut self, backend: Arc<dyn OcrBackend>) -> Result<(), String> {
        let _ = backend;
        Ok(())
    }

    pub fn remove(&mut self, name: &str) -> Result<(), String> {
        let _ = name;
        Ok(())
    }
}

pub fn ocr_registry() -> OcrRegistry {
    OcrRegistry
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ChatRequest {
    pub prompt: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct StreamChunk {
    pub delta: String,
}

pub struct Client;

impl Client {
    pub fn new() -> Client {
        Client
    }

    pub async fn chat_stream(
        &self,
        request: ChatRequest,
    ) -> Result<futures_util::stream::BoxStream<'static, Result<StreamChunk, String>>, String> {
        Ok(Box::pin(futures_util::stream::iter([Ok(StreamChunk { delta: request.prompt })])))
    }
}

pub fn inspect(settings: RunOptions) -> Result<String, String> {
    Ok(settings.retries.to_string())
}

/// An error type that already carries the prefix, with a method so the header declares it.
#[derive(Debug, thiserror::Error)]
pub enum DemoKitError {
    #[error("unavailable")]
    Unavailable,
}

impl DemoKitError {
    pub fn status_code(&self) -> u16 {
        503
    }
}

pub async fn fetch(url: String) -> Result<String, DemoKitError> {
    Ok(url)
}

/// Its parameter already takes the name the cancellable variant would use.
pub async fn resume(cancel_token: String) -> Result<String, DemoKitError> {
    Ok(cancel_token)
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Input {
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "serialize_bytes")]
    pub bytes: Option<bytes::Bytes>,
}

fn serialize_bytes<S: serde::Serializer>(value: &Option<bytes::Bytes>, serializer: S) -> Result<S::Ok, S::Error> {
    value.as_deref().map(<[u8]>::len).serialize(serializer)
}

impl Input {
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        Self { bytes: Some(bytes.into()) }
    }

    pub fn from_json_with_bytes(bytes: Vec<u8>, metadata_json: String) -> Result<Self, serde_json::Error> {
        let mut value: Self = serde_json::from_str(&metadata_json)?;
        value.bytes = Some(bytes.into());
        Ok(value)
    }
}
"#;

const DEPENDENCIES: &str = "bytes = { version = \"1\", features = [\"serde\"] }\nfutures-util = \"0.3\"\n\
serde = { version = \"1\", features = [\"derive\"] }\nserde_json = \"1\"\n\
thiserror = \"2\"\n";

/// The two-word prefix keeps `DemoKit` (type names) and `DEMO_KIT` (export prefix) distinct.
const ALEF_TOML: &str = r#"
[workspace]
languages = ["ffi"]

[[crates]]
name = "sample-core"
sources = ["crates/sample-core/src/lib.rs"]

[crates.ffi]
prefix = "demo_kit"
lib_name = "sample_core_ffi"
visitor_callbacks = true
abi_version = 7

[[crates.trait_bridges]]
trait_name = "OcrBackend"
register_fn = "register_ocr_backend"
registry_getter = "sample_core::ocr_registry"

[[crates.trait_bridges]]
trait_name = "Walker"
type_alias = "WalkerHandle"
param_name = "walker"
bind_via = "options_field"
options_type = "RunOptions"
options_field = "walker"
context_type = "NodeInfo"
result_type = "Outcome"

[[crates.adapters]]
name = "chat_stream"
pattern = "streaming"
core_path = "chat_stream"
owner_type = "Client"
request_type = "sample_core::ChatRequest"
item_type = "StreamChunk"
[[crates.adapters.params]]
name = "request"
type = "ChatRequest"
"#;

/// Names every header type the rename table covers, the ABI version define and its export. The table's
/// visitor and bridge rows have no header type: those objects cross the ABI as `DemoKitHandle`.
const CONSUMER: &str = r#"
#include <stddef.h>
#include <stdio.h>
#include "HEADER"

int main(void) {
    DemoKitHandle handle = 0;
    DemoKitErrorCode code = DemoKitErrorCodeNone;
    DemoKitStreamCallback stream_callback = NULL;
    DemoKitContext *context = NULL;
    DemoKitVisitorCallbacks callbacks = {0};
    DemoKitOcrBackendVTable vtable = {0};
    DemoKitError *error = NULL;
    vtable.struct_size = sizeof vtable;
    (void)handle;
    (void)stream_callback;
    (void)context;
    (void)callbacks;
    (void)error;
    printf("%d %u %u %d\n", (int)code, (unsigned)DEMO_KIT_ABI_VERSION, (unsigned)demo_kit_abi_version(),
           (int)DemoKitErrorCodeInvalidJson);
    return 0;
}
"#;

#[test]
fn should_compile_and_run_c_and_cxx_consumers_that_use_the_renamed_header_types() {
    let directory = tempfile::tempdir().expect("tempdir");
    let fixture = ffi_fixture::Fixture::new(directory.path(), CORE, DEPENDENCIES, ALEF_TOML);
    fixture.generate(Language::Ffi, &FfiBackend);
    let library_dir = fixture.build_ffi("ffi-renamed-header-probe");

    if cfg!(target_os = "linux") {
        let library = library_dir.join("libsample_core_ffi.so");
        let dynamic = ffi_fixture::run(std::process::Command::new("readelf").arg("-d").arg(&library));
        assert!(dynamic.contains("soname: [libsample_core_ffi.so.7]"), "{dynamic}");
        let alias = library_dir.join("libsample_core_ffi.so.7");
        assert_eq!(
            std::fs::read_link(&alias).expect("generated Linux runtime alias"),
            std::path::Path::new("libsample_core_ffi.so"),
        );
        assert!(alias.is_file(), "runtime alias does not resolve to the built library");
    }

    let header_path = fixture.header_path();
    let header = std::fs::read_to_string(&header_path).expect("generated header");
    for generator_name in [
        "DEMO_KITAlef",
        "DEMO_KITDemoKit",
        "DemoKitAlef",
        "alef_take_factory_bytes",
    ] {
        assert!(
            !header.contains(generator_name),
            "header still says {generator_name}:\n{header}"
        );
    }
    assert!(!header.to_lowercase().contains("alef_"), "{header}");
    assert!(
        !header
            .lines()
            .any(|line| line.to_lowercase().contains("alef") && !line.contains("auto-generated")),
        "{header}"
    );
    assert!(header.contains("cancel_token"), "{header}");
    assert!(header.contains("cancellation_token"), "{header}");
    assert!(header.contains("typedef struct DemoKitError DemoKitError;"), "{header}");
    assert!(!header.contains("DEMO_KITDemoKit"), "{header}");
    // Types the user declared keep the export prefix.
    assert!(header.contains("DEMO_KITRunOptions"), "{header}");

    let file_name = header_path.file_name().expect("header name").to_string_lossy();
    let printed = ffi_fixture::run_c_consumer(
        &fixture,
        &library_dir,
        "sample_core_ffi",
        &CONSUMER.replace("HEADER", &file_name),
    );
    assert_eq!(printed, "0 7 7 7\n");
    let printed = ffi_fixture::run_cxx_consumer(
        &fixture,
        &library_dir,
        "sample_core_ffi",
        &CONSUMER.replace("HEADER", &file_name),
    );
    assert_eq!(printed, "0 7 7 7\n");
}
