//! Small, self-contained `test_file.rs` unit tests split into a sibling file (matching the
//! `import_lines.rs`/`lint_clean_python_tests.rs` split) to keep `test_file.rs` itself under
//! material headroom below its baselined file-size ceiling.

use super::*;
use crate::e2e::escape::sanitize_filename;
use crate::e2e::fixture::FixtureGroup;

fn test_filenames(groups: &[FixtureGroup]) -> Vec<String> {
    groups
        .iter()
        .map(|g| format!("test_{}.py", sanitize_filename(&g.category)))
        .collect()
}

#[test]
fn test_filenames_produces_snake_case_names() {
    let groups = vec![
        FixtureGroup {
            category: "MyCategory".to_string(),
            fixtures: Vec::new(),
        },
        FixtureGroup {
            category: "another-thing".to_string(),
            fixtures: Vec::new(),
        },
    ];
    let names = test_filenames(&groups);
    assert_eq!(names[0], "test_mycategory.py");
    assert_eq!(names[1], "test_another_thing.py");
}

#[test]
fn per_call_native_types_are_excluded_from_public_imports() {
    let import_names = vec!["create_client".to_string(), "WidgetRequest".to_string()];
    let native_imports = [("my_lib._internal_bindings".to_string(), "WidgetRequest".to_string())]
        .into_iter()
        .collect();

    assert_eq!(
        public_import_names(&import_names, &native_imports),
        vec!["create_client"]
    );
}

#[test]
fn an_enum_argument_typed_by_options_type_is_imported_for_every_call_and_options_via() {
    let enums = [crate::core::ir::EnumDef {
        name: "EmbedRole".to_string(),
        ..Default::default()
    }];
    let fixture = |call: Option<&str>| -> Fixture {
        serde_json::from_value(serde_json::json!({
            "id": "role", "description": "role", "call": call, "input": { "role": "document" },
        }))
        .expect("fixture")
    };
    let args = r#"args = [{ name = "role", field = "input.role", type = "json_object" }]"#;
    for options_via in ["kwargs", "from_json", "json", "dict"] {
        let python = format!("options_type = \"EmbedRole\"\noptions_via = \"{options_via}\"");
        let e2e_config: E2eConfig = toml::from_str(&format!(
            "[call]\nfunction = \"embed\"\nmodule = \"sample\"\n{args}\n[call.overrides.python]\n{python}\n\
             [calls.other]\nfunction = \"other\"\nmodule = \"sample\"\n{args}\n[calls.other.overrides.python]\n{python}\n"
        ))
        .expect("e2e configuration");
        for call in [None, Some("other")] {
            let rendered = render_test_file(
                "enums",
                &[&fixture(call)],
                &e2e_config,
                &crate::core::config::ResolvedCrateConfig::default(),
                &[],
                &enums,
                &[],
                &[],
                false,
            );
            assert!(rendered.contains("role = EmbedRole(\"document\")"), "{rendered}");
            assert!(
                rendered
                    .lines()
                    .any(|line| line.starts_with("from sample import") && line.contains("EmbedRole")),
                "{options_via} {call:?}:\n{rendered}"
            );
        }
    }
}
