//! Generated bindings for borrowed parameters and feature-gated variants must delegate and name only
//! what they declare.

use alef::backends::php::PhpBackend;
use alef::backends::wasm::WasmBackend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;

const SOURCE: &str = r#"
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Input {
    pub name: String,
}

#[derive(Debug)]
pub struct Error;

pub async fn fetch(items: &[Input]) -> u32 { 0 }
pub async fn fetch_opt(items: Option<&[Input]>) -> u32 { 0 }
pub async fn fetch_one(item: &Input) -> u32 { 0 }
pub async fn fetch_fallible(items: &[Input]) -> Result<u32, Error> { Ok(0) }

#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Format {
    Plain,
    #[cfg(feature = "gpu")]
    #[default]
    Gpu,
}

pub fn render(format: Format) -> Format { format }

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type")]
pub enum Engine {
    Cpu { threads: u32 },
    #[cfg(feature = "gpu")]
    Gpu { device: u32 },
}

pub fn start(engine: Engine) -> Engine { engine }
"#;

fn generate(backend: &dyn Backend, language: &str) -> String {
    generate_from(SOURCE, backend, language, "")
}

fn generate_from(code: &str, backend: &dyn Backend, language: &str, language_config: &str) -> String {
    let directory = tempfile::tempdir().expect("temporary directory");
    let source = directory.path().join("lib.rs");
    std::fs::write(&source, code).expect("source");
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample", "0.1.0", None).expect("extract");
    let config: NewAlefConfig = toml::from_str(&format!(
        "[workspace]\nlanguages = [\"{language}\"]\n\n[[crates]]\nname = \"sample\"\nsources = [\"src/lib.rs\"]\n\n\
         [crates.{language}]\n{language_config}"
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

/// The source of the function or method whose signature starts with `signature`.
fn item<'a>(code: &'a str, signature: &str) -> &'a str {
    let start = code
        .find(signature)
        .unwrap_or_else(|| panic!("no `{signature}` in:\n{code}"));
    let rest = &code[start..];
    // A method ends where the next one starts; a top-level item ends at its closing brace.
    let end = if signature.starts_with("pub fn") {
        rest[1..].find("pub fn ").map(|i| i + 1)
    } else {
        rest.find("\n}")
    };
    &rest[..end.unwrap_or(rest.len())]
}

#[test]
fn php_delegates_async_functions_taking_borrowed_structs() {
    let code = generate(&PhpBackend, "php");

    for name in ["fetch", "fetch_opt", "fetch_one", "fetch_fallible"] {
        let body = item(&code, &format!("pub fn {name}("));
        assert!(body.contains(&format!("sample::{name}(")), "{name}: {body}");
        assert!(!body.contains("compile_error!"), "{name}: {body}");
        assert!(!body.contains("Not implemented"), "{name}: {body}");
    }
}

#[test]
fn php_gates_the_factory_of_a_feature_gated_data_variant() {
    let code = generate(&PhpBackend, "php");

    let factory = item(&code, "pub fn _factory_gpu(");
    let build = factory.find("sample::Engine::Gpu").expect("factory builds the variant");
    assert!(factory[..build].contains("#[cfg(feature = \"gpu\")]"), "{factory}");
    assert!(factory.contains("#[cfg(not(feature = \"gpu\"))]"), "{factory}");
}

#[test]
fn wasm_declares_every_forwarded_variant_its_conversions_name() {
    let code = generate(&WasmBackend, "wasm");

    // `#[wasm_bindgen]` names every variant it is given, so a gated one reaches it only when compiled.
    assert!(
        code.contains("#[cfg(feature = \"gpu\")]\nmacro_rules! __alef_WasmFormat_variant_"),
        "{code}"
    );
    assert!(
        code.contains("#[cfg(not(feature = \"gpu\"))]\nmacro_rules! __alef_WasmFormat_variant_"),
        "{code}"
    );

    let into_core = item(&code, "impl From<WasmFormat> for sample::Format {");
    assert!(into_core.contains("#[cfg(feature = \"gpu\")]"), "{into_core}");
    assert!(!code.contains("panic!(\"this binding was built without"), "{code}");

    let default = item(&code, "impl Default for WasmFormat {");
    assert!(
        default.contains(
            "#[cfg(feature = \"gpu\")] let value = Self::Gpu; #[cfg(not(any(feature = \"gpu\")))] let value = Self::Plain;"
        ),
        "{default}"
    );
}

const GATED_FIRST: &str = r#"
pub enum Device {
    #[cfg(feature = "gpu")]
    #[default]
    Gpu,
    Cpu,
    Npu,
}

pub fn pick(device: Device) -> Device { device }
"#;

#[test]
fn wasm_keeps_the_numbers_of_the_default_build_when_a_gated_variant_comes_first() {
    let code = generate_from(GATED_FIRST, &WasmBackend, "wasm", "");

    for variant in ["Cpu = 0,", "Npu = 1,", "Gpu = 2,"] {
        assert!(code.contains(variant), "{variant}: {code}");
    }
}

#[test]
fn wasm_gates_a_feature_gated_default_whether_or_not_the_feature_is_configured() {
    for language_config in ["", "features = [\"gpu\"]\n"] {
        let code = generate_from(GATED_FIRST, &WasmBackend, "wasm", language_config);

        let default = item(&code, "impl Default for WasmDevice {");
        assert!(
            default.contains(
                "#[cfg(feature = \"gpu\")] let value = Self::Gpu; #[cfg(not(any(feature = \"gpu\")))] let value = Self::Cpu;"
            ),
            "{language_config}: {default}"
        );
    }
}
