//! A type without serde derives assigns every initializer argument, or offers no initializer (alef#1325).

use super::map_field_constructor_tests::{compile_and_run, externs, extracted, initializer_count, wrappers};
use crate::core::ir::ApiSurface;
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

/// One field of one declared shape, built through the generated wrapper and compared in core.
struct Shape {
    declared: &'static str,
    argument: &'static str,
    expected: &'static str,
}

const fn shape(declared: &'static str, argument: &'static str, expected: &'static str) -> Shape {
    Shape {
        declared,
        argument,
        expected,
    }
}

const NEWTYPES: &str = r#"
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Tag(pub String);
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Root(pub std::path::PathBuf);
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Wait(pub std::time::Duration);
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Index(pub u32);
"#;

const ASSIGNABLE: &[Shape] = &[
    shape("Tag", r#""a".to_string()"#, r#"Tag("a".into())"#),
    shape("Option<Tag>", r#"Some("a".to_string())"#, r#"Some(Tag("a".into()))"#),
    shape("Vec<Tag>", r#"vec!["a".to_string()]"#, r#"vec![Tag("a".into())]"#),
    shape("Box<Tag>", r#""a".to_string()"#, r#"Box::new(Tag("a".into()))"#),
    shape("Root", r#""/r".to_string()"#, r#"Root("/r".into())"#),
    shape("Wait", "5", "Wait(std::time::Duration::from_millis(5))"),
    shape("Index", "7", "Index(7)"),
    shape("Box<Index>", "7", "Box::new(Index(7))"),
    shape("Box<u32>", "7", "Box::new(7)"),
    shape("Option<Box<u32>>", "Some(7)", "Some(Box::new(7))"),
    shape("std::sync::Arc<u32>", "7", "std::sync::Arc::new(7)"),
    shape(
        "std::sync::Arc<std::time::Duration>",
        "5",
        "std::sync::Arc::new(std::time::Duration::from_millis(5))",
    ),
    shape("std::sync::Arc<Vec<u32>>", "vec![1]", "std::sync::Arc::new(vec![1])"),
    shape("std::collections::HashSet<u32>", "vec![1]", "[1].into()"),
    shape(
        "std::collections::BTreeSet<String>",
        r#"vec!["a".to_string()]"#,
        r#"["a".to_string()].into()"#,
    ),
    shape("Box<char>", r#""c".to_string()"#, "Box::new('c')"),
    shape("Box<String>", r#""a".to_string()"#, r#"Box::new("a".to_string())"#),
    shape("std::sync::Arc<str>", r#""a".to_string()"#, r#""a".into()"#),
    shape(
        "Option<std::sync::Arc<str>>",
        r#"Some("a".to_string())"#,
        r#"Some("a".into())"#,
    ),
    shape(
        "Box<std::path::PathBuf>",
        r#""/r".to_string()"#,
        r#"Box::new("/r".into())"#,
    ),
    shape(
        "Vec<std::sync::Arc<String>>",
        r#"vec!["a".to_string()]"#,
        r#"vec![std::sync::Arc::new("a".into())]"#,
    ),
];

/// Shapes that a type without serde cannot be given, whatever the argument.
const UNASSIGNABLE: &[&str] = &[
    "[u32; 4]",
    "[u8; 4]",
    "Vec<Box<str>>",
    "Vec<Box<Other>>",
    "Vec<Box<u32>>",
    "std::rc::Rc<str>",
    "std::rc::Rc<Other>",
    "std::collections::VecDeque<u32>",
    "std::sync::Arc<Option<String>>",
    "Box<Option<u32>>",
    "std::sync::Arc<Vec<Other>>",
    "&'a str",
    "Vec<&'a str>",
];

/// Shapes whose getters do not compile, with or without an initializer.
const GETTERS_DO_NOT_COMPILE: &[&str] = &[
    "Root",
    "Wait",
    "Box<u32>",
    "Option<Box<u32>>",
    "std::sync::Arc<u32>",
    "std::sync::Arc<Vec<u32>>",
    "std::collections::HashSet<u32>",
];

/// The further shapes whose getters do not compile on a type with serde derives.
const SERDE_GETTERS_DO_NOT_COMPILE: &[&str] = &["Tag", "Option<Tag>", "Box<Tag>", "Box<String>"];

/// The whole generated wrapper, or only its initializer for a shape with a broken getter.
fn generated_wrapper(api: &ApiSurface, declared: &str, serialized: bool) -> String {
    let generated = wrappers(api, &HashSet::new());
    let broken =
        GETTERS_DO_NOT_COMPILE.contains(&declared) || serialized && SERDE_GETTERS_DO_NOT_COMPILE.contains(&declared);
    if !broken {
        return generated;
    }
    let start = generated.find("    pub fn new(").expect("a constructor");
    let end = start + generated[start..].find("\n    }\n").expect("its end") + "\n    }\n".len();
    format!(
        "pub struct Config(pub sample_core::Config);\nimpl Config {{\n{}}}\n",
        &generated[start..end]
    )
}

/// Compile the wrapper of one `Config` per shape against its core type, and run it.
fn assert_shapes_construct(derives: &str) {
    // The probe's serde lacks the `rc` feature that an `Arc` field needs to derive.
    let serialized = !derives.is_empty();
    let shapes = ASSIGNABLE
        .iter()
        .filter(|shape| !(serialized && shape.declared.contains("Arc<")));
    for (index, shape) in shapes.enumerate() {
        let source = format!(
            "{NEWTYPES}\n#[derive(Clone, Default{derives})]\npub struct Config {{\n    pub value: {},\n}}\n",
            shape.declared
        );
        let mut api = extracted(&source);
        api.types.retain(|ty| ty.name == "Config");
        let externs = externs(&api.types[0], &HashSet::new());
        assert_eq!(initializer_count(&externs), 1, "{}: {externs}", shape.declared);

        let generated = generated_wrapper(&api, shape.declared, serialized);
        let consumer = format!(
            "#[allow(unused_imports)]\nuse sample_core::{{Index, Root, Tag, Wait}};\nfn main() {{\n    \
             assert!(Config::new({}).0.value == {});\n}}\n",
            shape.argument, shape.expected
        );
        let directory = tempfile::tempdir().unwrap();
        let directory = directory.path().join(index.to_string());
        std::fs::create_dir(&directory).unwrap();

        compile_and_run(&directory, &[&source, &generated, &consumer]);
    }
}

#[test]
fn every_assignable_shape_compiles_without_serde() {
    assert_shapes_construct("");
}

#[test]
fn every_assignable_shape_compiles_with_serde() {
    assert_shapes_construct(", serde::Serialize, serde::Deserialize");
}

#[test]
fn an_argument_that_cannot_be_assigned_gets_no_initializer() {
    for unassignable in UNASSIGNABLE {
        let lifetime = if unassignable.contains("'a") { "<'a>" } else { "" };
        let api = extracted(&format!(
            "#[derive(Clone, Default)]\npub struct Other;\n\
             #[derive(Clone, Default)]\npub struct Config{lifetime} {{\n    pub extra: {unassignable},\n}}\n"
        ));
        let config = api.types.iter().find(|ty| ty.name == "Config").expect("Config");

        let externs = externs(config, &HashSet::new());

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
