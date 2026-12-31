//! A method taking tuples, extracted from source, is dropped like a free function taking them.

use alef::backends::napi::NapiBackend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;

const CORE: &str = "pub struct Client;\n\
    impl Client {\n\
        pub fn new() -> Self { Client }\n\
        pub async fn post(&self, headers: Vec<(String, String)>) {}\n\
        pub async fn send(headers: Vec<(String, String)>) {}\n\
        pub async fn ping(&self) {}\n\
    }\n";

#[test]
fn should_generate_parsable_bindings_when_methods_take_a_list_of_tuples() {
    let root = tempfile::tempdir().expect("tempdir");
    let source = root.path().join("lib.rs");
    std::fs::write(&source, CORE).expect("source");
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample-core", "0.1.0", None).expect("extracts");
    let raw: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"node\"]\n[[crates]]\nname = \"sample-core\"\nsources = [\"lib.rs\"]\n",
    )
    .expect("configuration");
    let config = raw.resolve().expect("resolves").remove(0);

    let files = NapiBackend.generate_bindings(&api, &config).expect("generates");

    let lib = files.iter().find(|file| file.path.ends_with("lib.rs")).expect("lib.rs");
    syn::parse_file(&lib.content).expect("generated Rust parses");
    assert!(lib.content.contains("fn __alef_cancellable_ping("), "{}", lib.content);
    for dropped in ["fn post(", "fn send("] {
        assert!(!lib.content.contains(dropped), "{dropped} was bound:\n{}", lib.content);
    }
}
