//! A free function taking an `Option<Dto>` whose `Dto` has a `Default` impl.

use crate::core::backend::Backend;
use crate::core::config::new_config::NewAlefConfig;
use crate::core::ir::{ApiSurface, FieldDef, FunctionDef, ParamDef, TypeDef, TypeRef};

#[test]
fn an_optional_dto_argument_is_passed_to_the_core_without_a_second_some() {
    let cfg: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["python"]

[[crates]]
name = "covlib"
sources = ["src/lib.rs"]
"#,
    )
    .expect("fixture alef.toml parses");
    let config = cfg.resolve().expect("fixture alef.toml resolves").remove(0);
    let surface = ApiSurface {
        crate_name: "covlib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Options".to_string(),
            rust_path: "covlib::Options".to_string(),
            has_serde: true,
            has_default: true,
            fields: vec![FieldDef {
                name: "shout".to_string(),
                ty: TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool),
                ..Default::default()
            }],
            ..Default::default()
        }],
        functions: vec![FunctionDef {
            name: "greet".to_string(),
            rust_path: "covlib::greet".to_string(),
            params: vec![
                ParamDef {
                    name: "name".to_string(),
                    ty: TypeRef::String,
                    ..Default::default()
                },
                ParamDef {
                    name: "options".to_string(),
                    ty: TypeRef::Named("Options".to_string()),
                    optional: true,
                    ..Default::default()
                },
            ],
            return_type: TypeRef::String,
            error_type: Some("GreetError".to_string()),
            ..Default::default()
        }],
        ..Default::default()
    };

    let files = crate::backends::pyo3::Pyo3Backend
        .generate_bindings(&surface, &config)
        .expect("binding generation succeeds");
    let lib = &files
        .iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .expect("lib.rs is generated")
        .content;

    assert!(
        lib.contains("let options_core: Option<covlib::Options> = options.map(Into::into);"),
        "the fixture must reach the optional DTO conversion:\n{lib}"
    );
    assert!(lib.contains("covlib::greet(name, options_core)"), "{lib}");
}
