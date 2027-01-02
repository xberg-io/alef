//! Values behind a pointer or a lock: each generated initializer and getter compiles and keeps the value.

use super::map_field_constructor_tests::{compile_and_run, externs, initializer_count, wrappers};
use super::unserialized_constructor_tests::sanitized;
use std::collections::HashSet;

const SERDE: &str = ", serde::Serialize, serde::Deserialize";

const TYPES: &str = r#"
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Index(pub u32);
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[cfg_attr(alef, alef(transparent_string(from = "from", into = "into_inner")))]
pub struct Secret(String);
impl Secret {
    pub fn from(value: String) -> Self {
        Self(value)
    }
    pub fn into_inner(self) -> String {
        self.0
    }
}
"#;

fn config(derives: &str, declared: &str) -> String {
    format!("{TYPES}\n#[derive(Clone, Default{derives})]\npub struct Config {{\n    pub value: {declared},\n}}\n")
}

/// Compile the whole wrapper against the core type, then run `body`.
fn run(source: &str, body: &str) -> String {
    let generated = wrappers(&sanitized(source), &HashSet::new());
    let imports = match source.contains("struct Index") {
        true => "#[allow(unused_imports)]\nuse sample_core::{Index, Secret};\n",
        false => "",
    };
    let consumer =
        format!("{imports}#[allow(unused_imports)]\nuse std::{{rc::Rc, sync::Arc}};\nfn main() {{\n    {body}\n}}\n");
    let directory = tempfile::tempdir().unwrap();

    compile_and_run(directory.path(), &[source, &generated, &consumer]);
    generated
}

fn initializers(source: &str) -> usize {
    initializer_count(&externs(&sanitized(source).types[0], &HashSet::new()))
}

/// The value put into core and what the getter returns for it, `None` where there is no getter.
fn assert_no_initializer(derives: &str, declared: &str, value: &str, read: Option<&str>) {
    let source = config(derives, declared);
    assert_eq!(initializers(&source), 0, "{declared}{derives}");
    let body = read.map_or_else(String::new, |read| {
        format!(
            "let config = Config(sample_core::Config {{ value: {value} }});\n    assert_eq!(config.value(), {read});"
        )
    });

    let generated = run(&source, &body);

    assert_eq!(
        generated.contains("pub fn value("),
        read.is_some(),
        "{declared}{derives}: {generated}"
    );
}

#[test]
fn a_list_of_wrapped_scalar_newtypes_gets_no_initializer() {
    for derives in ["", SERDE] {
        for (declared, value, read) in [
            ("Vec<Box<Index>>", "vec![Box::new(Index(7))]", "vec![7]"),
            ("Vec<std::rc::Rc<Index>>", "vec![Rc::new(Index(7))]", "vec![7]"),
            (
                "std::collections::HashSet<std::sync::Arc<Index>>",
                "[Arc::new(Index(7))].into()",
                "vec![7]",
            ),
            ("Option<Vec<Box<Index>>>", "Some(vec![Box::new(Index(7))])", r#""[7]""#),
            ("Option<Box<Vec<Index>>>", "Some(Box::new(vec![Index(7)]))", r#""[7]""#),
        ] {
            assert_no_initializer(derives, declared, value, Some(read));
        }
    }
}

#[test]
fn a_shared_transparent_string_reads_without_an_initializer() {
    let text = r#"Secret::from("a".into())"#;
    for derives in ["", SERDE] {
        for (declared, value, read, listed) in [
            ("std::sync::Arc<Secret>", format!("Arc::new({text})"), r#""a""#, false),
            (
                "Option<std::sync::Arc<Secret>>",
                format!("Some(Arc::new({text}))"),
                r#"Some("a".to_string())"#,
                false,
            ),
            (
                "std::sync::Arc<Option<Secret>>",
                format!("Arc::new(Some({text}))"),
                r#"Some("a".to_string())"#,
                false,
            ),
            (
                "Vec<std::sync::Arc<Secret>>",
                format!("vec![Arc::new({text})]"),
                r#"vec!["a".to_string()]"#,
                true,
            ),
            (
                "std::sync::Arc<Vec<Secret>>",
                format!("Arc::new(vec![{text}])"),
                r#"vec!["a".to_string()]"#,
                true,
            ),
            (
                "Option<Vec<std::sync::Arc<Secret>>>",
                format!("Some(vec![Arc::new({text})])"),
                r##"r#"["a"]"#"##,
                true,
            ),
        ] {
            // A type without serde has no getter for a list of text.
            let read = (!listed || !derives.is_empty()).then_some(read);
            assert_no_initializer(derives, declared, &value, read);
        }
    }
}

/// A string-like argument is the value itself, even where it also reads as JSON.
#[test]
fn a_text_argument_that_reads_as_json_is_kept() {
    for (declared, argument, expected) in [
        ("Box<String>", r#""123".to_string()"#, r#"Box::new("123".to_string())"#),
        (
            "Box<String>",
            r#""\"x\"".to_string()"#,
            r#"Box::new("\"x\"".to_string())"#,
        ),
        (
            "std::sync::Arc<String>",
            r#""null".to_string()"#,
            r#"Arc::new("null".to_string())"#,
        ),
        (
            "Option<std::sync::Arc<str>>",
            r#"Some("true".to_string())"#,
            r#"Some("true".into())"#,
        ),
        (
            "std::path::PathBuf",
            r#""123".to_string()"#,
            r#"std::path::PathBuf::from("123")"#,
        ),
        (
            "Option<std::path::PathBuf>",
            r#"Some("null".to_string())"#,
            r#"Some("null".into())"#,
        ),
    ] {
        run(
            &config(SERDE, declared),
            &format!("assert!(Config::new({argument}).built().0.value == {expected});"),
        );
    }
}

/// A locked string takes JSON or the text itself, so plain text that reads as other JSON is kept.
#[test]
fn a_locked_string_argument_that_reads_as_non_string_json_is_kept() {
    for (lock, read) in [("Mutex", "lock"), ("RwLock", "read")] {
        let declared = format!("Box<std::sync::{lock}<String>>");
        let optional = format!("Option<{declared}>");
        for text in ["123", "true", "null", "[1]", r#"{"a":1}"#] {
            for (declared, argument, value) in [
                (&declared, format!("{text:?}.to_string()"), "config.0.value"),
                (
                    &optional,
                    format!("Some({text:?}.to_string())"),
                    "config.0.value.as_ref().unwrap()",
                ),
            ] {
                run(
                    &locked_config(declared),
                    &format!(
                        "let config = Config::new({argument}).built();\n    \
                         assert_eq!(*{value}.{read}().unwrap(), {text:?});\n    \
                         let copy = Config::new(config.value()).built();\n    \
                         assert_eq!(copy.value(), config.value());"
                    ),
                );
            }
        }
    }
}

/// A locked path has no getter, so its argument is never JSON.
#[test]
fn a_locked_path_argument_that_reads_as_json_is_kept() {
    run(
        &locked_config("Box<std::sync::Mutex<std::path::PathBuf>>"),
        "let config = Config::new(\"123\".to_string()).built();\n    \
         assert_eq!(*config.0.value.lock().unwrap(), std::path::PathBuf::from(\"123\"));",
    );
}

/// A sanitized field's getter returns JSON, so its initializer has to decode that JSON again.
#[test]
fn a_sanitized_getter_value_round_trips_through_the_initializer() {
    // Declared through a macro, which extraction does not expand, so the type is unknown to the surface.
    const LABEL: &str = "macro_rules! label {\n    () => {\n        \
                         #[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]\n        \
                         pub struct Label(pub String);\n    };\n}\nlabel!();\n";
    for (declared, value) in [
        ("Label", r#"sample_core::Label("a".into())"#),
        ("Option<Label>", r#"Some(sample_core::Label("a".into()))"#),
    ] {
        let source = format!("{LABEL}{}", config(SERDE, declared));
        assert!(sanitized(&source).types[0].fields[0].sanitized, "{declared}");

        run(
            &source,
            &format!(
                "let original = Config(sample_core::Config {{ value: {value} }});\n    \
                 let copy = Config::new(original.value()).built();\n    assert_eq!(copy.0.value, original.0.value);"
            ),
        );
    }
}

#[test]
fn a_sanitized_field_rejects_invalid_json_in_the_initializer() {
    const LABEL: &str = "macro_rules! label {\n    () => {\n        \
                         #[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]\n        \
                         pub struct Label { pub n: u32 }\n    };\n}\nlabel!();\n";
    for (declared, argument) in [
        ("Label", r#""{".to_string()"#),
        ("Option<Label>", r#"Some("{".to_string())"#),
    ] {
        let source = format!("{LABEL}{}", config(SERDE, declared));

        run(&source, &format!("assert!(Config::new({argument}).is_err());"));
    }
}

/// A config that cannot derive `Clone`, as a lock is not `Clone`.
fn locked_config(declared: &str) -> String {
    format!("#[derive(Default{SERDE})]\npub struct Config {{\n    pub value: {declared},\n}}\n")
}

/// The getter of a locked string behind a pointer returns JSON, so its initializer has to decode it.
#[test]
fn a_boxed_locked_string_getter_value_round_trips_through_the_initializer() {
    for (declared, value, locked) in [
        (
            "Box<std::sync::Mutex<String>>",
            r#"Box::new("a".to_string().into())"#,
            "value.lock()",
        ),
        (
            "Box<std::sync::RwLock<String>>",
            r#"Box::new("a".to_string().into())"#,
            "value.read()",
        ),
        (
            "Option<Box<std::sync::Mutex<String>>>",
            r#"Some(Box::new("a".to_string().into()))"#,
            "value.as_ref().unwrap().lock()",
        ),
    ] {
        let read = |config: &str| format!("*{config}.0.{locked}.unwrap()");

        run(
            &locked_config(declared),
            &format!(
                "let original = Config(sample_core::Config {{ value: {value} }});\n    \
                 let copy = Config::new(original.value()).built();\n    assert_eq!({}, \"a\");",
                read("copy")
            ),
        );
    }
}

#[test]
fn a_direct_initializer_wraps_shared_scalar_newtypes() {
    let source = format!("{TYPES}\npub struct Config {{\n    pub value: Vec<std::sync::Arc<Index>>,\n}}\n");
    assert_eq!(initializers(&source), 1);

    run(
        &source,
        "let config = Config::new(vec![7]).built();\n    assert_eq!(config.0.value, [Arc::new(Index(7))]);",
    );
}

#[test]
fn a_list_of_durations_or_json_values_keeps_its_elements() {
    run(
        &config(SERDE, "Vec<std::time::Duration>"),
        "let config = Config::new(vec![5]).built();\n    \
         assert_eq!(config.0.value, [std::time::Duration::from_millis(5)]);\n    \
         assert_eq!(config.value(), vec![5]);",
    );
    run(
        &config(SERDE, "Vec<serde_json::Value>"),
        r##"let values = vec![serde_json::json!("a"), serde_json::json!(1), serde_json::json!({"k": null})];
    let config = Config(sample_core::Config { value: values });
    assert_eq!(config.value(), vec!["a".to_string(), "1".to_string(), r#"{"k":null}"#.to_string()]);"##,
    );
}

#[test]
fn a_locked_value_that_is_not_text_has_no_getter() {
    for derives in ["", SERDE] {
        for declared in [
            "std::sync::Arc<std::sync::Mutex<u32>>",
            "Option<std::sync::Arc<std::sync::Mutex<u32>>>",
            "std::sync::Arc<std::sync::RwLock<Vec<u32>>>",
            "std::sync::Mutex<u32>",
            "Option<std::sync::Mutex<char>>",
            "std::sync::Mutex<std::path::PathBuf>",
            "Result<u32, String>",
        ] {
            let source = format!(
                "#[derive({})]\npub struct Config {{\n    pub value: {declared},\n}}\n",
                derives.trim_start_matches(", ")
            );
            let source = source.replace("#[derive()]\n", "");

            let generated = run(&source, "");

            assert!(!generated.contains("pub fn value("), "{declared}{derives}: {generated}");
        }
    }
}

#[test]
fn a_locked_string_keeps_a_getter_that_compiles() {
    for derives in ["", SERDE] {
        for declared in ["std::sync::Mutex<String>", "std::sync::RwLock<String>"] {
            let derive = derives.trim_start_matches(", ");
            let source = format!("#[derive({derive})]\npub struct Config {{\n    pub value: {declared},\n}}\n")
                .replace("#[derive()]\n", "");

            let generated = run(
                &source,
                "let config = Config(sample_core::Config { value: \"a\".to_string().into() });\n    \
                 assert!(config.value().contains('a'));",
            );

            assert!(generated.contains("pub fn value("), "{declared}{derives}: {generated}");
        }
    }
}
