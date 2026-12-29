//! A NIF receives `Vec<String>`; how it lends it to the core follows the core's element type.

use alef::backends::rustler::RustlerBackend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;

const SOURCE: &str = "
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Options { pub size: u32 }

pub fn owned_elements(texts: &[String], config: &Options) -> Result<u32, std::io::Error> { todo!() }

pub fn borrowed_elements(parts: &[&str], config: &Options) -> Result<u32, std::io::Error> { todo!() }
";

/// No defaultable parameter beside the slice, so nothing else turns delegation on.
const SLICE_ONLY_SOURCE: &str = "
pub async fn fetch_owned(texts: &[String]) -> Result<u32, std::io::Error> { todo!() }

pub async fn fetch_borrowed(parts: &[&str]) -> Result<u32, std::io::Error> { todo!() }

pub async fn fetch_optional_borrowed(parts: Option<&[&str]>) -> Result<u32, std::io::Error> { todo!() }

pub fn count_owned(texts: &[String]) -> u32 { todo!() }

pub fn count_optional(texts: Option<&[String]>) -> u32 { todo!() }

pub fn count_optional_borrowed(parts: Option<&[&str]>) -> u32 { todo!() }

#[derive(Clone)]
pub struct Client { size: u32 }

impl Client {
    pub fn new(size: u32) -> Self { todo!() }
    pub async fn send(&self, texts: &[String]) -> Result<u32, std::io::Error> { todo!() }
    pub fn measure(&self, parts: &[&str]) -> u32 { todo!() }
}
";

fn generate_nif(source_code: &str) -> String {
    let directory = tempfile::tempdir().expect("temporary directory");
    let source = directory.path().join("lib.rs");
    std::fs::write(&source, source_code).expect("source");
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample", "0.1.0", None).expect("extract");
    let config: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"elixir\"]\n\n[[crates]]\nname = \"sample\"\nsources = [\"src/lib.rs\"]\n",
    )
    .expect("config");
    let config = config.resolve().expect("resolved config").remove(0);

    let files = RustlerBackend.generate_bindings(&api, &config).expect("generate");
    files
        .into_iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .expect("NIF source")
        .content
}

#[test]
fn string_slice_parameters_keep_the_core_element_type() {
    let nif = generate_nif(SOURCE);

    assert!(nif.contains("sample::owned_elements(&texts, "), "{nif}");
    assert!(nif.contains("let parts_refs: Vec<&str> = parts.iter()"), "{nif}");
    assert!(nif.contains("sample::borrowed_elements(&parts_refs, "), "{nif}");
}

#[test]
fn a_string_slice_parameter_alone_does_not_stub_the_nif() {
    let nif = generate_nif(SLICE_ONLY_SOURCE);

    assert!(!nif.contains("Not implemented"), "{nif}");
    assert!(!nif.contains("compile_error!"), "{nif}");
    for call in [
        "sample::fetch_owned(",
        "sample::fetch_borrowed(",
        "sample::count_owned(",
        "sample::count_optional(",
    ] {
        assert!(nif.contains(call), "missing {call}: {nif}");
    }
    assert!(nif.contains(".send(&texts)"), "{nif}");
    assert!(nif.contains(".measure("), "{nif}");
    assert!(
        nif.contains("sample::count_optional_borrowed(parts_refs.as_deref())"),
        "{nif}"
    );
    let lent = "parts.as_ref().map(|v| v.iter().map(String::as_str).collect::<Vec<_>>()).as_deref()";
    assert!(
        nif.contains(&format!("sample::fetch_optional_borrowed({lent})")),
        "{nif}"
    );
}

#[test]
fn a_required_borrowed_struct_does_not_stub_the_nif() {
    let nif = generate_nif(
        "
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Input { pub size: u32 }

pub async fn fetch(input: &Input) -> Result<u32, std::io::Error> { todo!() }

#[derive(Clone)]
pub struct Client { size: u32 }

impl Client {
    pub async fn send(&self, input: &Input) -> Result<u32, std::io::Error> { todo!() }
    pub fn measure(&self, input: &Input) -> u32 { todo!() }
}
",
    );

    assert!(!nif.contains("Not implemented"), "{nif}");
    assert!(!nif.contains("compile_error!"), "{nif}");
    assert!(nif.contains("sample::fetch(&input.clone().into())"), "{nif}");
}
