//! The Zig unregister and clear wrappers of a trait bridge only name an error set the module
//! declares (#1283).

use alef::backends::zig::ZigBackend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;
use alef::core::ir::{ApiSurface, TypeDef};

fn wrappers(error_type: &str, declared: &[&str]) -> Vec<String> {
    let config = format!(
        "[workspace]\nlanguages = ['ffi', 'zig']\n[[crates]]\nname = 'sample-core'\nsources = []\n{error_type}\
         [[crates.trait_bridges]]\ntrait_name = 'Scorer'\nregister_fn = 'register_scorer'\n\
         clear_fn = 'clear_scorers'\nregistry_getter = 'sample_core::registry'\n"
    );
    let config = toml::from_str::<NewAlefConfig>(&config)
        .expect("config")
        .resolve()
        .expect("resolved")
        .remove(0);
    let api = ApiSurface {
        crate_name: "sample-core".into(),
        types: vec![TypeDef {
            name: "Scorer".into(),
            rust_path: "sample_core::Scorer".into(),
            is_trait: true,
            ..Default::default()
        }],
        errors: declared
            .iter()
            .map(|name| {
                serde_json::from_value(serde_json::json!({
                    "name": name,
                    "rust_path": format!("sample_core::{name}"),
                    "variants": [],
                    "doc": "",
                }))
                .expect("error enum")
            })
            .collect(),
        ..Default::default()
    };
    let files = ZigBackend.generate_bindings(&api, &config).expect("bindings");
    files
        .iter()
        .flat_map(|file| file.content.lines())
        .filter(|line| line.starts_with("pub fn unregister_scorer(") || line.starts_with("pub fn clear_scorers("))
        .map(str::to_string)
        .collect()
}

fn expected(error_set: &str) -> Vec<String> {
    vec![
        format!("pub fn unregister_scorer(name: [*c]const u8) {error_set}!void {{"),
        format!("pub fn clear_scorers() {error_set}!void {{"),
    ]
}

#[test]
fn should_name_only_a_declared_error_set() {
    let unknown = "error{OutOfMemory,UnknownFfiError,Cancelled}";
    assert_eq!(
        wrappers("error_type = 'sample_core::ScoreError'\n", &["ScoreError"]),
        expected("ScoreError")
    );
    assert_eq!(wrappers("error_type = 'Error'\n", &["ScoreError"]), expected(unknown));
    assert_eq!(wrappers("", &["ScoreError"]), expected(unknown));
    assert_eq!(wrappers("", &[]), expected("anyerror"));
}
