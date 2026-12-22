use crate::backends::swift::SwiftBackend;
use crate::core::backend::Backend;
use crate::core::config::NewAlefConfig;

const SOURCE: &str = r#"
pub struct Hidden {
    pub value: String,
}

pub struct Visible {
    pub name: String,
    pub hidden: Hidden,
    pub maybe_hidden: Option<Hidden>,
    pub hidden_list: Vec<Hidden>,
}

pub fn make_visible() -> Visible {
    unimplemented!()
}
"#;

#[test]
fn excluded_type_in_field_is_not_referenced_by_bridge() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("lib.rs");
    std::fs::write(&source, SOURCE).unwrap();
    let api = crate::extract::extractor::extract(&[source.as_path()], "sample_core", "0.0.0", None).unwrap();
    let config: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["swift"]
[[crates]]
name = "sample_core"
sources = ["lib.rs"]
[crates.swift]
exclude_types = ["Hidden"]
"#,
    )
    .unwrap();
    let config = config.resolve().unwrap().remove(0);
    let rust = super::emit(&api, &config)
        .unwrap()
        .into_iter()
        .find(|file| file.path.ends_with("src/lib.rs"))
        .unwrap()
        .content;
    let swift = SwiftBackend
        .generate_bindings(&api, &config)
        .unwrap()
        .iter()
        .filter(|file| file.path.extension().is_some_and(|ext| ext == "swift"))
        .map(|file| file.content.clone())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        !rust.contains("Hidden"),
        "excluded type leaked into the bridge crate: {rust}"
    );
    assert!(
        !swift.contains("Hidden"),
        "excluded type leaked into the Swift sources: {swift}"
    );
    assert!(
        rust.contains("fn name(&self) -> String;"),
        "visible getter must remain: {rust}"
    );
}
