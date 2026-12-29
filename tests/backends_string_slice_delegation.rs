//! A string slice parameter is lent from the binding's owned vector by every Rust binding, without a
//! stub and without a separate `_refs` binding.

use alef::backends::magnus::MagnusBackend;
use alef::backends::napi::NapiBackend;
use alef::backends::php::PhpBackend;
use alef::backends::pyo3::Pyo3Backend;
use alef::backends::wasm::WasmBackend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;

const SOURCE: &str = "
pub fn count_owned(texts: &[String]) -> u32 { todo!() }

pub fn count_borrowed(parts: Option<&[&str]>) -> u32 { todo!() }

pub async fn fetch_borrowed(parts: &[&str]) -> Result<u32, std::io::Error> { todo!() }

#[derive(Clone)]
pub struct Client { size: u32 }

impl Client {
    pub fn new(size: u32) -> Self { todo!() }
    pub fn measure(&self, texts: &[String]) -> u32 { todo!() }
    pub async fn send(&self, parts: Option<&[&str]>) -> Result<u32, std::io::Error> { todo!() }
}
";

fn generate(backend: &dyn Backend, language: &str) -> String {
    let directory = tempfile::tempdir().expect("temporary directory");
    let source = directory.path().join("lib.rs");
    std::fs::write(&source, SOURCE).expect("source");
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample", "0.1.0", None).expect("extract");
    let config: NewAlefConfig = toml::from_str(&format!(
        "[workspace]\nlanguages = [\"{language}\"]\n\n[[crates]]\nname = \"sample\"\nsources = [\"src/lib.rs\"]\n"
    ))
    .expect("config");
    let config = config.resolve().expect("resolved config").remove(0);
    backend
        .generate_bindings(&api, &config)
        .expect("generate")
        .into_iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .expect("binding source")
        .content
}

#[test]
fn every_rust_binding_delegates_string_slices() {
    let backends: [(&dyn Backend, &str); 5] = [
        (&Pyo3Backend, "python"),
        (&NapiBackend, "node"),
        (&MagnusBackend, "ruby"),
        (&PhpBackend, "php"),
        (&WasmBackend, "wasm"),
    ];
    for (backend, language) in backends {
        let code = generate(backend, language);

        for stub in ["compile_error!", "Not implemented", "_refs"] {
            assert!(!code.contains(stub), "{language} has `{stub}`: {code}");
        }
        for name in ["parts", "texts"] {
            assert!(code.contains(name), "{language}: {code}");
        }
        let lent = ".map(|v| v.iter().map(String::as_str).collect::<Vec<_>>()).as_deref()";
        assert!(
            code.contains(lent),
            "{language} does not lend the optional slice: {code}"
        );
    }
}
