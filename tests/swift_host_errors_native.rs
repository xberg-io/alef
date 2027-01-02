//! Build the Swift bridge crate without the feature of a gated variant and call its shims: a host
//! argument that names the variant is an error, not a panic, and a `&mut` data enum comes back
//! updated.

use alef::backends::swift::SwiftBackend;
use alef::core::config::Language;
use std::process::Command;

#[allow(dead_code)] // this test drives `generate` and builds the crate itself
#[path = "support/binding_compile.rs"]
mod binding_compile;

const GATED_CORE: &str = include_str!("fixtures/gated_variants/core.rs");

const SHAPES: &str = r#"
pub fn maybe(shape: Option<Shape>) -> u32 {
    u32::from(shape.is_some())
}

pub fn every(shapes: Vec<Shape>) -> u32 {
    shapes.len() as u32
}

pub fn lookup(shapes: std::collections::HashMap<String, Shape>) -> u32 {
    shapes.len() as u32
}

pub fn retune(shape: &mut Shape) {
    if let Shape::Circle { radius } = shape {
        *radius += 1;
    }
}

#[derive(Default)]
pub struct Options {
    pub weights: std::collections::HashMap<String, u32>,
    pub initial: char,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Marks {
    pub initial: char,
    pub last: Option<char>,
    pub all: Vec<char>,
}

#[derive(Default)]
pub struct Runner {
    offset: u32,
}

impl Runner {
    pub fn go(&self, shape: Shape) -> u32 {
        let _ = shape;
        self.offset
    }

    pub fn note(&self, value: serde_json::Value) -> u32 {
        u32::from(value.is_null())
    }
}
"#;

const PROBE: &str = r##"
#[cfg(test)]
mod probe {
    fn gated() -> String {
        r#"{"kind":"sphere","radius":1}"#.to_string()
    }

    fn rejection<T>(result: Result<T, super::AlefBridgeError>) -> String {
        match result {
            Ok(_) => panic!("the gated variant was accepted"),
            Err(error) => error.message(),
        }
    }

    #[test]
    fn a_gated_variant_is_an_error() {
        let runner = super::Runner(sample_core::Runner::default());
        for message in [
            rejection(super::reshape(gated())),
            rejection(super::maybe(Some(gated()))),
            rejection(super::every(vec![gated()])),
            rejection(super::lookup(format!(r#"{{"a":{}}}"#, gated()))),
            rejection(super::retune(gated())),
            rejection(super::runner_go(&runner, gated())),
        ] {
            assert!(message.contains("unknown variant `sphere`"), "{message}");
        }
        assert!(matches!(super::maybe(None), Ok(0)));
    }

    #[test]
    fn a_constructor_rejects_text_it_cannot_parse() {
        let weights = || r#"{"a":1}"#.to_string();
        let initial = || "a".to_string();
        let message = rejection(super::Options::new("nope".to_string(), initial()));
        assert!(message.contains("valid JSON for weights"), "{message}");
        let message = rejection(super::Options::new(weights(), "ab".to_string()));
        assert!(message.contains("one character for initial"), "{message}");
        assert!(super::Options::new(weights(), initial()).is_ok());
    }

    #[test]
    fn a_serde_constructor_rejects_text_that_is_not_one_character() {
        let one = || "a".to_string();
        for (result, field) in [
            (super::Marks::new("ab".to_string(), None, Vec::new()), "initial"),
            (super::Marks::new(String::new(), None, Vec::new()), "initial"),
            (super::Marks::new(one(), Some("ab".to_string()), Vec::new()), "last"),
            (super::Marks::new(one(), None, vec!["ab".to_string()]), "all"),
        ] {
            let message = rejection(result);
            assert!(message.contains(&format!("one character for {field}")), "{message}");
        }
        assert!(super::Marks::new(one(), Some(one()), vec![one()]).is_ok());
    }

    #[test]
    fn a_method_rejects_a_value_argument_that_is_not_json() {
        let runner = super::Runner(sample_core::Runner::default());
        let message = rejection(super::runner_note(&runner, "{".to_string()));
        assert!(message.contains("invalid JSON for value"), "{message}");
        assert_eq!(super::runner_note(&runner, "null".to_string()).ok(), Some(1));
    }

    #[test]
    fn a_mutably_borrowed_data_enum_comes_back_updated() {
        let circle = r#"{"kind":"circle","radius":1}"#.to_string();
        let Ok(updated) = super::retune(circle) else {
            panic!("a declared variant is accepted");
        };
        assert_eq!(updated.to_string(), r#"{"kind":"circle","radius":2}"#);
    }
}
"##;

#[test]
#[ignore = "requires Cargo swift-bridge dependencies"]
fn should_return_an_error_for_rejected_input_and_write_back_a_data_enum() {
    let root = tempfile::tempdir().expect("tempdir");
    let core = format!("{GATED_CORE}{SHAPES}");
    let manifest = binding_compile::generate(root.path(), Language::Swift, &SwiftBackend, &core);
    let library = manifest.with_file_name("src").join("lib.rs");
    let wrapper = std::fs::read_to_string(&library).expect("wrapper");
    std::fs::write(&library, format!("{wrapper}{PROBE}")).expect("probe");
    let content = std::fs::read_to_string(&manifest).expect("manifest");
    std::fs::write(&manifest, format!("{content}\n[workspace]\n")).expect("manifest");
    let target = std::env::var_os("ALEF_BINDING_COMPILE_TARGET_DIR")
        .map_or_else(|| root.path().join("target"), std::path::PathBuf::from);
    let output = Command::new("cargo")
        .args(["test", "--quiet", "--lib", "--no-default-features", "--manifest-path"])
        .arg(&manifest)
        .current_dir(manifest.parent().expect("crate directory"))
        .env("CARGO_TARGET_DIR", target.join("SwiftProbe"))
        .env("CARGO_INCREMENTAL", "0")
        .env("RUSTC_WRAPPER", "")
        .output()
        .expect("spawns cargo");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(stdout.contains("5 passed"), "{stdout}");
}
