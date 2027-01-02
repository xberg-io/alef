//! A type without serde derives assigns every initializer argument, or offers no initializer (alef#1325).

use super::map_field_constructor_tests::{compile_and_run, externs, extracted, initializer_count, wrappers};
use crate::core::ir::{ApiSurface, TypeRef};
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
    ).built()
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
    /// What the getter returns.
    read: &'static str,
}

const fn shape(declared: &'static str, argument: &'static str, expected: &'static str, read: &'static str) -> Shape {
    Shape {
        declared,
        argument,
        expected,
        read,
    }
}

const NEWTYPES: &str = r#"
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Tag(pub String);
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Root(pub std::path::PathBuf);
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Wait(pub std::time::Duration);
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Index(pub u32);
"#;

const ASSIGNABLE: &[Shape] = &[
    shape("Tag", r#""a".to_string()"#, r#"Tag("a".into())"#, r#""a""#),
    shape(
        "Option<Tag>",
        r#"Some("a".to_string())"#,
        r#"Some(Tag("a".into()))"#,
        r#"Some("a".to_string())"#,
    ),
    shape(
        "Vec<Tag>",
        r#"vec!["a".to_string()]"#,
        r#"vec![Tag("a".into())]"#,
        r#"vec!["a".to_string()]"#,
    ),
    shape(
        "Box<Tag>",
        r#""a".to_string()"#,
        r#"Box::new(Tag("a".into()))"#,
        r#""a""#,
    ),
    shape("Root", r#""/r".to_string()"#, r#"Root("/r".into())"#, r#""/r""#),
    shape(
        "Option<Root>",
        r#"Some("/r".to_string())"#,
        r#"Some(Root("/r".into()))"#,
        r#"Some("/r".to_string())"#,
    ),
    shape("Wait", "5", "Wait(std::time::Duration::from_millis(5))", "5"),
    shape(
        "Option<Wait>",
        "Some(5)",
        "Some(Wait(std::time::Duration::from_millis(5)))",
        "Some(5)",
    ),
    shape("Index", "7", "Index(7)", "7"),
    shape("Option<Index>", "Some(7)", "Some(Index(7))", "Some(7)"),
    shape("Box<Index>", "7", "Box::new(Index(7))", "7"),
    shape("Option<Box<Index>>", "Some(7)", "Some(Box::new(Index(7)))", "Some(7)"),
    shape(
        "std::collections::HashSet<Index>",
        "vec![7]",
        "[Index(7)].into()",
        "vec![7]",
    ),
    shape("Box<u32>", "7", "Box::new(7)", "7"),
    shape("Option<Box<u32>>", "Some(7)", "Some(Box::new(7))", "Some(7)"),
    shape("std::sync::Arc<u32>", "7", "std::sync::Arc::new(7)", "7"),
    shape(
        "Option<std::sync::Arc<u32>>",
        "Some(7)",
        "Some(std::sync::Arc::new(7))",
        "Some(7)",
    ),
    shape(
        "Box<std::time::Duration>",
        "5",
        "Box::new(std::time::Duration::from_millis(5))",
        "5",
    ),
    shape(
        "std::sync::Arc<std::time::Duration>",
        "5",
        "std::sync::Arc::new(std::time::Duration::from_millis(5))",
        "5",
    ),
    shape(
        "std::sync::Arc<Vec<u32>>",
        "vec![1]",
        "std::sync::Arc::new(vec![1])",
        "vec![1]",
    ),
    shape("std::collections::HashSet<u32>", "vec![1]", "[1].into()", "vec![1]"),
    shape(
        "std::collections::HashSet<String>",
        r#"vec!["a".to_string()]"#,
        r#"["a".to_string()].into()"#,
        r#"vec!["a".to_string()]"#,
    ),
    shape(
        "std::collections::BTreeSet<String>",
        r#"vec!["a".to_string()]"#,
        r#"["a".to_string()].into()"#,
        r#"vec!["a".to_string()]"#,
    ),
    shape("Box<char>", r#""c".to_string()"#, "Box::new('c')", r#""c""#),
    shape(
        "Box<String>",
        r#""a".to_string()"#,
        r#"Box::new("a".to_string())"#,
        r#""a""#,
    ),
    shape(
        "std::sync::Arc<String>",
        r#""a".to_string()"#,
        r#"std::sync::Arc::new("a".to_string())"#,
        r#""a""#,
    ),
    shape("std::sync::Arc<str>", r#""a".to_string()"#, r#""a".into()"#, r#""a""#),
    shape(
        "Option<std::sync::Arc<str>>",
        r#"Some("a".to_string())"#,
        r#"Some("a".into())"#,
        r#"Some("a".to_string())"#,
    ),
    shape(
        "Box<std::path::PathBuf>",
        r#""/r".to_string()"#,
        r#"Box::new("/r".into())"#,
        r#""/r""#,
    ),
    shape(
        "Vec<std::sync::Arc<String>>",
        r#"vec!["a".to_string()]"#,
        r#"vec![std::sync::Arc::new("a".into())]"#,
        r#"vec!["a".to_string()]"#,
    ),
    shape(
        "Vec<std::sync::Arc<u32>>",
        "vec![1]",
        "vec![std::sync::Arc::new(1)]",
        "vec![1]",
    ),
    shape(
        "Option<Box<String>>",
        r#"Some("a".to_string())"#,
        r#"Some(Box::new("a".to_string()))"#,
        r#"Some("a".to_string())"#,
    ),
    shape(
        "Option<Box<std::time::Duration>>",
        "Some(5)",
        "Some(Box::new(std::time::Duration::from_millis(5)))",
        "Some(5)",
    ),
    shape(
        "Option<std::sync::Arc<std::time::Duration>>",
        "Some(5)",
        "Some(std::sync::Arc::new(std::time::Duration::from_millis(5)))",
        "Some(5)",
    ),
    shape(
        "std::sync::Arc<std::path::PathBuf>",
        r#""/r".to_string()"#,
        r#"std::sync::Arc::new("/r".into())"#,
        r#""/r""#,
    ),
    shape(
        "std::sync::Arc<char>",
        r#""c".to_string()"#,
        "std::sync::Arc::new('c')",
        r#""c""#,
    ),
    shape("Box<Vec<u32>>", "vec![1]", "Box::new(vec![1])", "vec![1]"),
    shape(
        "std::sync::Arc<std::collections::HashSet<String>>",
        r#"vec!["a".to_string()]"#,
        r#"std::sync::Arc::new(["a".to_string()].into())"#,
        r#"vec!["a".to_string()]"#,
    ),
    shape(
        "std::sync::Arc<std::collections::BTreeSet<std::path::PathBuf>>",
        r#"vec!["/r".to_string()]"#,
        r#"std::sync::Arc::new(["/r".into()].into())"#,
        r#"vec!["/r".to_string()]"#,
    ),
    shape(
        "std::sync::Arc<std::collections::HashSet<u32>>",
        "vec![1]",
        "std::sync::Arc::new([1].into())",
        "vec![1]",
    ),
    shape(
        "Box<std::collections::HashSet<u32>>",
        "vec![1]",
        "Box::new([1].into())",
        "vec![1]",
    ),
    shape(
        "Box<std::collections::HashSet<String>>",
        r#"vec!["a".to_string()]"#,
        r#"Box::new(["a".to_string()].into())"#,
        r#"vec!["a".to_string()]"#,
    ),
    shape(
        "Vec<std::sync::Arc<str>>",
        r#"vec!["a".to_string()]"#,
        r#"vec!["a".into()]"#,
        r#"vec!["a".to_string()]"#,
    ),
    shape(
        "Vec<std::sync::Arc<Index>>",
        "vec![7]",
        "vec![std::sync::Arc::new(Index(7))]",
        "vec![7]",
    ),
    shape("Box<Vec<Index>>", "vec![7]", "Box::new(vec![Index(7)])", "vec![7]"),
    shape(
        "std::sync::Arc<Vec<Index>>",
        "vec![7]",
        "std::sync::Arc::new(vec![Index(7)])",
        "vec![7]",
    ),
];

/// Shapes whose elements are behind an `Arc` anywhere but directly in a bare `Vec`.
const SHARED_ELEMENTS: &[(&str, &str)] = &[
    (
        "std::collections::HashSet<std::sync::Arc<str>>",
        r#"["a".into()].into()"#,
    ),
    (
        "std::collections::BTreeSet<std::sync::Arc<String>>",
        r#"[std::sync::Arc::new("a".into())].into()"#,
    ),
    (
        "std::sync::Arc<Vec<std::sync::Arc<str>>>",
        r#"std::sync::Arc::new(vec!["a".into()])"#,
    ),
    ("Box<Vec<std::sync::Arc<str>>>", r#"Box::new(vec!["a".into()])"#),
    (
        "std::sync::Arc<std::collections::HashSet<std::sync::Arc<str>>>",
        r#"std::sync::Arc::new(["a".into()].into())"#,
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
    "std::collections::HashSet<std::sync::Arc<str>>",
    "std::collections::BTreeSet<std::sync::Arc<String>>",
    "std::sync::Arc<Vec<std::sync::Arc<str>>>",
    "Box<Vec<std::sync::Arc<str>>>",
    "std::sync::Arc<std::collections::HashSet<std::sync::Arc<str>>>",
    "std::collections::HashSet<std::sync::Arc<Other>>",
    "Box<[Other]>",
    "std::sync::Arc<[Other]>",
    "std::sync::Arc<std::sync::Mutex<String>>",
];

/// Compile the whole wrapper of one `Config` per shape against its core type, and run it.
fn assert_shapes_construct(derives: &str) {
    for (index, shape) in ASSIGNABLE.iter().enumerate() {
        let source = format!(
            "{NEWTYPES}\n#[derive(Clone, Default{derives})]\npub struct Config {{\n    pub value: {},\n}}\n",
            shape.declared
        );
        let api = sanitized(&source);
        let externs = externs(&api.types[0], &HashSet::new());
        assert_eq!(initializer_count(&externs), 1, "{}: {externs}", shape.declared);

        let generated = wrappers(&api, &HashSet::new());
        // A type without serde has no getter for a list of anything but primitives.
        let skipped = derives.is_empty()
            && matches!(&api.types[0].fields[0].ty, TypeRef::Vec(element)
                if !matches!(element.as_ref(), TypeRef::Primitive(_)));
        assert_eq!(
            generated.contains("pub fn value("),
            !skipped,
            "{}: {generated}",
            shape.declared
        );
        let read = match skipped {
            true => String::new(),
            false => format!("assert_eq!(config.value(), {});", shape.read),
        };
        let consumer = format!(
            "#[allow(unused_imports)]\nuse sample_core::{{Index, Root, Tag, Wait}};\nfn main() {{\n    \
             let config = Config::new({}).built();\n    {read}\n    assert!(config.0.value == {});\n}}\n",
            shape.argument, shape.expected
        );
        let directory = tempfile::tempdir().unwrap();
        let directory = directory.path().join(index.to_string());
        std::fs::create_dir(&directory).unwrap();

        compile_and_run(&directory, &[&source, &generated, &consumer]);
    }
}

/// A getter over a value the test puts into core directly: the field, its value and what Swift
/// reads back.
const GETTERS: &[(&str, &str, &str)] = &[
    ("String", r#""a \"b\"".into()"#, r#""a \"b\"""#),
    ("Option<String>", r#"Some("a".into())"#, r#"Some("a".to_string())"#),
    ("Vec<Box<u32>>", "vec![Box::new(1)]", "vec![1]"),
    ("std::collections::HashSet<Box<u32>>", "[Box::new(1)].into()", "vec![1]"),
    (
        "std::sync::Arc<Option<String>>",
        r#"std::sync::Arc::new(Some("a".into()))"#,
        r#"Some("a".to_string())"#,
    ),
    ("Box<Option<u32>>", "Box::new(Some(1))", "Some(1)"),
    ("Box<Option<char>>", "Box::new(Some('c'))", r#"Some("c".to_string())"#),
    (
        "std::sync::Arc<Option<std::path::PathBuf>>",
        r#"std::sync::Arc::new(Some("/r".into()))"#,
        r#"Some("/r".to_string())"#,
    ),
    ("std::rc::Rc<str>", r#""a".into()"#, r#""a""#),
    ("std::rc::Rc<u32>", "std::rc::Rc::new(1)", "1"),
    ("[u32; 2]", "[1, 2]", "vec![1, 2]"),
    // Sanitized to text by the pipeline.
    ("std::collections::VecDeque<u32>", "[1].into()", r#""[1]""#),
];

/// The API the backend sees: extracted, then sanitized as the pipeline does.
pub(super) fn sanitized(source: &str) -> ApiSurface {
    let mut api = extracted(source);
    crate::cli::pipeline::sanitize_binding_projection(&mut api);
    api.types.retain(|ty| ty.name == "Config");
    api
}

fn assert_getters_read(derives: &str) {
    for (index, (declared, value, read)) in GETTERS.iter().enumerate() {
        let source = format!("#[derive(Clone{derives})]\npub struct Config {{\n    pub value: {declared},\n}}\n");
        let generated = wrappers(&sanitized(&source), &HashSet::new());
        let getter_start = generated.find("    pub fn value(").expect("a getter");
        let getter_end =
            getter_start + generated[getter_start..].find("\n    }\n").expect("its end") + "\n    }\n".len();
        let wrapper = format!(
            "pub struct Config(pub sample_core::Config);\nimpl Config {{\n{}}}\n",
            &generated[getter_start..getter_end]
        );
        let consumer = format!(
            "fn main() {{\n    let config = Config(sample_core::Config {{ value: {value} }});\n    \
             assert_eq!(config.value(), {read});\n}}\n"
        );
        let directory = tempfile::tempdir().unwrap();
        let directory = directory.path().join(index.to_string());
        std::fs::create_dir(&directory).unwrap();

        compile_and_run(&directory, &[&source, &wrapper, &consumer]);
    }
}

#[test]
fn every_getter_reads_the_plain_value_without_serde() {
    assert_getters_read("");
}

#[test]
fn every_getter_reads_the_plain_value_with_serde() {
    assert_getters_read(", serde::Serialize, serde::Deserialize");
}

#[test]
fn a_locked_field_keeps_its_ordinary_getter() {
    let api = sanitized("pub struct Config {\n    pub value: std::sync::Mutex<String>,\n}\n");

    let generated = wrappers(&api, &HashSet::new());

    assert!(generated.contains(r#"format!("{:?}", self.0.value)"#), "{generated}");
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
fn a_list_of_shared_elements_behind_a_set_or_pointer_compiles() {
    for derives in ["", ", serde::Serialize, serde::Deserialize"] {
        for (declared, value) in SHARED_ELEMENTS {
            let source =
                format!("#[derive(Clone, Default{derives})]\npub struct Config {{\n    pub value: {declared},\n}}\n");
            let generated = wrappers(&sanitized(&source), &HashSet::new());
            let directory = tempfile::tempdir().unwrap();
            // A type without serde has no getter for these.
            let main = match derives.is_empty() {
                true => "fn main() {}".to_string(),
                false => format!(
                    "fn main() {{\n    let config = Config(sample_core::Config {{ value: {value} }});\n    \
                     assert_eq!(config.value(), vec![\"a\".to_string()]);\n}}\n"
                ),
            };

            compile_and_run(directory.path(), &[&source, &generated, &main]);
        }
    }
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

/// `Result<T, _>` resolves to `T` but has no `Display`, so its getter must not convert the value.
#[test]
fn a_result_field_keeps_a_getter_that_compiles() {
    const SERDE: &str = ", serde::Serialize, serde::Deserialize";
    for (derives, declared, value, read) in [
        ("", "Result<String, String>", r#"Ok("a".into())"#, r##"r#"Ok("a")"#"##),
        (
            "",
            "Option<std::sync::Arc<Result<String, String>>>",
            r#"Some(std::sync::Arc::new(Ok("a".into())))"#,
            r##"Some(r#"Ok("a")"#.to_string())"##,
        ),
        // A `Result` serializes as an object, which is not text.
        (
            SERDE,
            "Vec<Result<String, String>>",
            r#"vec![Ok("a".into())]"#,
            "Vec::<String>::new()",
        ),
    ] {
        let source = format!("#[derive(Clone{derives})]\npub struct Config {{\n    pub value: {declared},\n}}\n");
        let api = sanitized(&source);
        let generated = wrappers(&api, &HashSet::new());
        assert!(generated.contains("pub fn value("), "{declared}: {generated}");
        let directory = tempfile::tempdir().unwrap();
        let consumer = format!(
            "fn main() {{\n    let config = Config(sample_core::Config {{ value: {value} }});\n    \
             assert_eq!(config.value(), {read});\n}}\n"
        );

        compile_and_run(directory.path(), &[&source, &generated, &consumer]);
    }
}
