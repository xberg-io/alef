//! A type without serde derives assigns every initializer argument, or offers no initializer (alef#1325).

use super::map_field_constructor_tests::{compile_and_run, externs, extracted, initializer_count, wrappers};
use std::collections::HashSet;

const SOURCE: &str = r#"
#[derive(Clone, Default)]
pub struct Config {
    pub name: String,
    pub alias: Option<String>,
    pub tags: Vec<String>,
    pub separator: char,
    pub quote: Option<char>,
    pub root: std::path::PathBuf,
    pub cache: Option<std::path::PathBuf>,
    pub includes: Vec<std::path::PathBuf>,
    pub markers: Vec<char>,
    pub delays: Vec<std::time::Duration>,
    pub extra: serde_json::Value,
    pub shared: std::sync::Arc<str>,
    pub boxed: Option<Box<str>>,
    pub borrowed: std::borrow::Cow<'static, str>,
}
"#;

const CONSUMER: &str = r##"
fn main() {
    let config = Config::new(
        "a".to_string(),
        Some("b".to_string()),
        vec!["t".to_string()],
        ";".to_string(),
        Some("'".to_string()),
        "/r".to_string(),
        Some("/c".to_string()),
        vec!["/i".to_string()],
        vec!["x".to_string()],
        vec![5],
        "[1]".to_string(),
        "s".to_string(),
        Some("o".to_string()),
        "w".to_string(),
    )
    .0;
    assert_eq!(config.name, "a");
    assert_eq!(config.alias.as_deref(), Some("b"));
    assert_eq!(config.tags, ["t"]);
    assert_eq!(config.separator, ';');
    assert_eq!(config.quote, Some('\''));
    assert_eq!(config.root, std::path::Path::new("/r"));
    assert_eq!(config.cache.as_deref(), Some(std::path::Path::new("/c")));
    assert_eq!(config.includes, [std::path::PathBuf::from("/i")]);
    assert_eq!(config.markers, ['x']);
    assert_eq!(config.delays, [std::time::Duration::from_millis(5)]);
    assert_eq!(config.extra, serde_json::json!([1]));
    assert_eq!(&*config.shared, "s");
    assert_eq!(config.boxed.as_deref(), Some("o"));
    assert_eq!(config.borrowed, "w");
}
"##;

#[test]
fn every_initializer_argument_reaches_its_field() {
    let api = extracted(SOURCE);
    assert!(!api.types[0].has_serde);
    let directory = tempfile::tempdir().unwrap();

    let wrappers = wrappers(&api, &HashSet::new());

    compile_and_run(directory.path(), &[SOURCE, &wrappers, CONSUMER]);
}

#[test]
fn an_argument_that_cannot_be_assigned_gets_no_initializer() {
    for unassignable in [
        "Vec<Box<str>>",
        "std::collections::HashSet<String>",
        "&'a str",
        "Vec<&'a str>",
        "std::rc::Rc<str>",
    ] {
        let lifetime = if unassignable.contains("'a") { "<'a>" } else { "" };
        let api = extracted(&format!(
            "#[derive(Clone, Default)]\npub struct Config{lifetime} {{\n    pub extra: {unassignable},\n}}\n"
        ));

        let externs = externs(&api.types[0], &HashSet::new());

        assert_eq!(initializer_count(&externs), 0, "{unassignable}: {externs}");
    }
}

#[test]
fn a_sanitized_list_of_a_serde_type_gets_no_initializer() {
    let mut api = extracted(
        "#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]\npub struct Config {\n    \
         pub extra: Vec<String>,\n}\n",
    );
    api.types[0].fields[0].sanitized = true;

    let externs = externs(&api.types[0], &HashSet::new());

    assert_eq!(initializer_count(&externs), 0, "{externs}");
}
