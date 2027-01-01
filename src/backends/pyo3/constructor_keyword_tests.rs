//! Constructor keywords of a field with a serde rename: the native `#[new]` and the `.pyi` stub
//! spell them alike and Python-safely, and the wire key stays as the core declares it. ~keep

use crate::core::backend::Backend;
use crate::core::config::ResolvedCrateConfig;
use crate::core::config::new_config::NewAlefConfig;
use crate::core::ir::{ApiSurface, FieldDef, PrimitiveType, TypeDef, TypeRef};

fn python_config() -> ResolvedCrateConfig {
    let cfg: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["python"]

[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]

[crates.python]
module_name = "_test_lib"
rename_fields = { "GeometryTypes.line_string" = "line" }

[crates.python.stubs]
output = "packages/python/test_lib"
"#,
    )
    .expect("fixture alef.toml parses");
    cfg.resolve().expect("fixture alef.toml resolves").remove(0)
}

fn counter(name: &str, wire: &str) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty: TypeRef::Primitive(PrimitiveType::U64),
        serde_rename: Some(wire.to_string()),
        ..Default::default()
    }
}

/// The native binding source and the `.pyi` stub of one struct.
fn render() -> (String, String) {
    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "GeometryTypes".to_string(),
            rust_path: "test_lib::GeometryTypes".to_string(),
            has_serde: true,
            has_default: true,
            fields: vec![
                counter("point", "Point"),
                counter("line_string", "LineString"),
                counter("kind", "type"),
            ],
            ..Default::default()
        }],
        ..Default::default()
    };
    let backend = crate::backends::pyo3::Pyo3Backend;
    let config = python_config();
    let binding = backend
        .generate_bindings(&api, &config)
        .expect("binding generation succeeds")
        .into_iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .expect("lib.rs is generated")
        .content;
    let stub = backend
        .generate_type_stubs(&api, &config)
        .expect("stub generation succeeds")
        .into_iter()
        .find(|file| file.path.extension().is_some_and(|ext| ext == "pyi"))
        .expect("a .pyi stub is generated")
        .content;
    (binding, stub)
}

#[test]
fn a_capitalized_serde_rename_is_not_a_constructor_keyword() {
    let (binding, stub) = render();

    assert!(binding.contains("point=Self::default().point"), "{binding}");
    assert!(stub.contains("point: int = ..."), "{stub}");
    assert!(
        !binding.contains("Point=") && !stub.contains("Point:"),
        "{binding}\n{stub}"
    );
    assert!(binding.contains("serde(rename = \"Point\")"), "{binding}");
}

#[test]
fn a_configured_alias_replaces_a_capitalized_serde_rename() {
    let (binding, stub) = render();

    assert!(binding.contains("line=Self::default().line,"), "{binding}");
    assert!(stub.contains("line: int = ..."), "{stub}");
    assert!(!binding.contains("LineString=") && !stub.contains("LineString:"));
    assert!(binding.contains("serde(rename = \"LineString\")"), "{binding}");
    // The mirror struct names the field by the alias, so the constructor must too.
    assert!(!binding.contains("line_string: line"), "{binding}");
}

#[test]
fn a_lowercase_serde_rename_stays_the_constructor_keyword() {
    let (binding, stub) = render();

    assert!(binding.contains("r#type=Self::default().kind"), "{binding}");
    assert!(stub.contains("type: int = ..."), "{stub}");
    assert!(binding.contains("serde(rename = \"type\")"), "{binding}");
}
