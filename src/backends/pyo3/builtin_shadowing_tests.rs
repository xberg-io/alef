//! A field named after a builtin type shadows it in every annotation of its class body (#1584). ~keep

use crate::core::backend::{Backend, GeneratedFile};
use crate::core::config::new_config::NewAlefConfig;
use crate::core::ir::{ApiSurface, FieldDef, TypeDef, TypeRef, ValueTrait};

fn surface() -> ApiSurface {
    let field = |name: &str| FieldDef {
        name: name.to_string(),
        ty: TypeRef::String,
        ..Default::default()
    };
    let mut api = ApiSurface {
        crate_name: "covlib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "ModelObject".to_string(),
            rust_path: "covlib::ModelObject".to_string(),
            has_serde: true,
            has_default: true,
            is_clone: true,
            fields: vec![field("object"), field("bool"), field("int")],
            ..Default::default()
        }],
        ..Default::default()
    };
    api.docs_only.value_traits.insert(
        "covlib::ModelObject".to_string(),
        [ValueTrait::PartialEq, ValueTrait::Hash, ValueTrait::PartialOrd]
            .into_iter()
            .collect(),
    );
    api
}

/// `options.py` and the `.pyi` stub.
fn render() -> (String, String) {
    let cfg: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["python"]

[[crates]]
name = "covlib"
sources = ["src/lib.rs"]

[crates.python.stubs]
output = "packages/python/covlib"
"#,
    )
    .expect("fixture alef.toml parses");
    let config = cfg.resolve().expect("fixture alef.toml resolves").remove(0);
    let backend = crate::backends::pyo3::Pyo3Backend;
    let content = |files: Vec<GeneratedFile>, suffix: &str| {
        files
            .into_iter()
            .find(|file| file.path.to_string_lossy().ends_with(suffix))
            .unwrap_or_else(|| panic!("{suffix} is generated"))
            .content
    };
    let public = backend
        .generate_public_api(&surface(), &config)
        .expect("api generation succeeds");
    let stubs = backend
        .generate_type_stubs(&surface(), &config)
        .expect("stub generation succeeds");
    (content(public, "options.py"), content(stubs, ".pyi"))
}

/// The annotations of `source` that name `builtin` bare, found in `def` lines and attributes.
fn bare_annotations<'a>(source: &'a str, builtin: &str) -> Vec<&'a str> {
    let pattern = regex::Regex::new(&format!(r"(->|:)\s*(\w+\[)?{builtin}\b")).expect("valid pattern");
    source
        .lines()
        .filter(|line| line.starts_with("    ") && pattern.is_match(line))
        .collect()
}

#[test]
fn a_field_named_after_a_builtin_type_qualifies_every_annotation_of_its_class() {
    let (options, stub) = render();

    for source in [&options, &stub] {
        assert!(source.contains("def __eq__(self, other: builtins.object)"), "{source}");
        assert!(source.contains("def __lt__"), "{source}");
        for builtin in ["object", "bool", "int"] {
            assert_eq!(bare_annotations(source, builtin), Vec::<&str>::new(), "{source}");
        }
    }
    assert!(
        options.contains("def _alef_native(self) -> builtins.object:"),
        "{options}"
    );
    assert!(options.contains("    import builtins\n"), "{options}");
    assert!(stub.contains("import builtins\n"), "{stub}");
}
