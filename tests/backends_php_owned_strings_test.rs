use alef::backends::php::PhpBackend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;
use alef::core::ir::{ApiSurface, CoreWrapper, FieldDef, TypeDef, TypeRef};

fn config() -> alef::core::config::ResolvedCrateConfig {
    let cfg: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["php"]

[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]

[crates.php]
"#,
    )
    .expect("test config must parse");
    cfg.resolve().expect("test config must resolve").remove(0)
}

fn field(name: &str, ty: TypeRef, core_wrapper: CoreWrapper) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        core_wrapper,
        ..Default::default()
    }
}

/// alef#1047: the generated `From<core>` consumes the core value, so an owned `String` field must
/// move. `to_string()` copies the whole content, which for a document/page/chunk payload is a
/// full extra allocation per node. A `Cow` field keeps the conversion because it is borrowed.
#[test]
fn core_to_binding_moves_owned_strings_and_keeps_cow_conversion() {
    let page = TypeDef {
        name: "Page".to_string(),
        rust_path: "my_lib::Page".to_string(),
        fields: vec![
            field("content", TypeRef::String, CoreWrapper::None),
            field("title", TypeRef::String, CoreWrapper::Cow),
        ],
        is_clone: true,
        has_default: true,
        has_serde: true,
        ..Default::default()
    };
    let api = ApiSurface {
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![page],
        ..Default::default()
    };
    let files = PhpBackend.generate_bindings(&api, &config()).unwrap();
    let content = &files
        .iter()
        .find(|file| file.path.to_string_lossy().ends_with("lib.rs"))
        .expect("lib.rs generated")
        .content;

    assert!(
        content.contains("content: val.content,"),
        "an owned String field must move out of the consumed core value;\n{content}"
    );
    assert!(
        !content.contains("content: val.content.to_string()"),
        "an owned String field must not copy its whole payload;\n{content}"
    );
    assert!(
        content.contains("title: val.title.to_string()"),
        "a Cow field still needs the owned conversion;\n{content}"
    );
}
