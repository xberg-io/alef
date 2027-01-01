//! A feature the core dependency line enables unconditionally is compiled into the core crate even
//! when the wrapper's own forwarding feature is off, so the wrapper's gates must admit it.

use alef::backends::magnus::MagnusBackend;
use alef::backends::napi::NapiBackend;
use alef::backends::pyo3::Pyo3Backend;
use alef::backends::rustler::RustlerBackend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;

const SOURCE: &str = r#"
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub enum Format {
    Plain,
    #[cfg(feature = "svg")]
    Svg,
    #[cfg(feature = "gpu")]
    Gpu,
    #[cfg(feature = "extra")]
    Extra,
}

pub fn render(format: Format) -> Format { format }
"#;

fn generate(backend: &dyn Backend, language: &str, language_config: &str) -> String {
    generate_from(SOURCE, backend, language, language_config)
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

fn backends() -> [(&'static dyn Backend, &'static str); 4] {
    [
        (&RustlerBackend, "elixir"),
        (&MagnusBackend, "ruby"),
        (&Pyo3Backend, "python"),
        (&NapiBackend, "node"),
    ]
}

#[test]
fn a_feature_on_the_only_dependency_line_is_always_admitted() {
    for (backend, language) in backends() {
        let code = generate(backend, language, "features = [\"svg\"]\n");

        assert!(!code.contains("feature = \"svg\""), "{language}: {code}");
        assert!(!code.contains("cfg(all())"), "{language}: {code}");
        assert!(code.contains("Svg"), "{language}: {code}");
        assert!(code.contains("feature = \"gpu\""), "{language}: {code}");
    }
}

#[test]
fn a_feature_of_one_target_line_is_admitted_on_that_target() {
    for (backend, language) in backends() {
        let code = generate(
            backend,
            language,
            "features = [\"svg\", \"extra\"]\n\
             target_dep_overrides = [{ cfg = 'target_os = \"windows\"', features = [\"gpu\", \"extra\"] }]\n",
        );

        let svg = "any(feature = \"svg\", not(target_os = \"windows\"))";
        let gpu = "any(feature = \"gpu\", target_os = \"windows\")";
        assert!(code.contains(svg), "{language}: {code}");
        assert!(code.contains(gpu), "{language}: {code}");
        assert!(!code.contains("feature = \"extra\""), "{language}: {code}");
    }
}

#[test]
fn a_binding_without_a_forwarded_feature_still_covers_its_mirrored_variant() {
    for (backend, language) in backends() {
        let code = generate(backend, language, "");

        // The variant is compiled out of the binding's own enum, so the host cannot name it.
        assert!(
            !code.contains("panic!(\"this binding was built without"),
            "{language}: {code}"
        );
        for feature in ["extra", "gpu", "svg"] {
            let gate = format!("#[cfg(feature = \"{feature}\")]");
            assert!(code.matches(&gate).count() >= 3, "{language} {feature}: {code}");
        }
    }
}

#[test]
fn the_default_variant_moves_to_a_compiled_one_when_its_feature_is_off() {
    let code = generate_from(
        r#"
#[derive(Default)]
pub enum Engine {
    #[cfg(feature = "gpu")]
    #[default]
    Metal,
    Cpu,
}

pub fn run(engine: Engine) -> Engine { engine }
"#,
        &Pyo3Backend,
        "python",
        "",
    );

    assert!(code.contains("#[cfg_attr(feature = \"gpu\", default)]"), "{code}");
    assert!(code.contains("#[cfg_attr(not(feature = \"gpu\"), default)]"), "{code}");
}
