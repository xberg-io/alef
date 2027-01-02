//! `[crates.<lang>] wrapper_tests` emits a suite beside each binding that names its types, and
//! `wrapper_test_skips` rejects a name that is no type.

use alef::backends::csharp::CsharpBackend;
use alef::backends::dart::DartBackend;
use alef::backends::java::JavaBackend;
use alef::backends::kotlin_android::KotlinAndroidBackend;
use alef::backends::swift::SwiftBackend;
use alef::backends::zig::ZigBackend;
use alef::core::backend::{Backend, GeneratedFile};
use alef::core::config::{ResolvedCrateConfig, new_config::NewAlefConfig};
use alef::core::ir::{
    ApiSurface, EnumDef, EnumVariant, FieldDef, FunctionDef, ParamDef, PrimitiveType, TypeDef, TypeRef,
};

fn config(language: &str, table: &str) -> ResolvedCrateConfig {
    let toml = format!(
        "[workspace]\nlanguages = [\"ffi\", \"{language}\"]\n\n[[crates]]\nname = \"demo\"\nsources = [\"src/lib.rs\"]\n\n\
         [crates.{language}]\n{table}\n"
    );
    let config: NewAlefConfig = toml::from_str(&toml).expect("test config must parse");
    config.resolve().expect("test config must resolve").remove(0)
}

fn api() -> ApiSurface {
    let point = TypeDef {
        name: "Point".into(),
        rust_path: "demo::Point".into(),
        has_serde: true,
        fields: vec![FieldDef {
            name: "label".into(),
            ty: TypeRef::String,
            ..FieldDef::default()
        }],
        ..TypeDef::default()
    };
    let echo = FunctionDef {
        name: "echo".into(),
        rust_path: "demo::echo".into(),
        params: vec![ParamDef {
            name: "point".into(),
            ty: TypeRef::Named("Point".into()),
            ..ParamDef::default()
        }],
        return_type: TypeRef::Named("Point".into()),
        ..FunctionDef::default()
    };
    ApiSurface {
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![point],
        functions: vec![echo],
        ..ApiSurface::default()
    }
}

struct Case {
    backend: Box<dyn Backend>,
    table: &'static str,
    /// Keys of the table beside `wrapper_tests`.
    extra: &'static str,
    file: &'static str,
    expected: &'static str,
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            backend: Box::new(JavaBackend),
            table: "java",
            extra: "",
            file: "AlefWrapperTest.java",
            expected: "\"Point\", Point.class",
        },
        Case {
            backend: Box::new(CsharpBackend),
            table: "csharp",
            extra: "",
            file: "AlefWrapperTests.cs",
            expected: "[\"Point\"] = (typeof(Point)",
        },
        Case {
            backend: Box::new(KotlinAndroidBackend),
            table: "kotlin_android",
            extra: "",
            file: "AlefWrapperTest.kt",
            expected: "fun codecPoint()",
        },
        Case {
            backend: Box::new(SwiftBackend),
            table: "swift",
            extra: "",
            file: "AlefWrapperTests.swift",
            expected: "func codec_Point()",
        },
        Case {
            backend: Box::new(ZigBackend),
            table: "zig",
            extra: "",
            file: "alef_wrapper_test.zig",
            expected: "test \"codec Point\"",
        },
        Case {
            backend: Box::new(DartBackend),
            table: "dart",
            extra: "style = \"ffi\"",
            file: "alef_wrapper_test.dart",
            expected: "test(\"codec Point\"",
        },
    ]
}

fn suite<'a>(files: &'a [GeneratedFile], name: &str) -> Option<&'a GeneratedFile> {
    files.iter().find(|file| file.path.ends_with(name))
}

#[test]
fn every_static_backend_emits_a_suite_only_when_asked() {
    for Case {
        backend,
        table,
        extra,
        file,
        expected,
    } in cases()
    {
        let off = backend.generate_bindings(&api(), &config(table, extra)).expect(table);
        assert!(suite(&off, file).is_none(), "{table} emitted a suite nobody asked for");

        let on = config(table, &format!("{extra}\nwrapper_tests = true"));
        let on = backend.generate_bindings(&api(), &on).expect(table);
        let test = suite(&on, file).unwrap_or_else(|| panic!("{table} emitted no {file}"));
        assert!(
            test.content.contains(expected),
            "{table} lacks {expected} in:\n{}",
            test.content
        );
    }
}

#[test]
fn a_skip_naming_no_type_fails_every_static_backend() {
    for Case {
        backend, table, extra, ..
    } in cases()
    {
        let config = config(
            table,
            &format!("{extra}\nwrapper_tests = true\nwrapper_test_skips = {{ Missing = \"why\" }}"),
        );
        let error = backend.generate_bindings(&api(), &config).expect_err(table);
        assert!(error.to_string().contains("Missing"), "{table}: {error}");
    }
}

#[test]
fn dart_wrapper_tests_need_the_ffi_style() {
    let config = config("dart", "wrapper_tests = true");
    let error = DartBackend
        .generate_bindings(&api(), &config)
        .expect_err("frb has no wrappers of its own");
    assert!(error.to_string().contains("ffi"), "{error}");
}

fn generated(backend: &dyn Backend, api: &ApiSurface, language: &str, table: &str, file: &str) -> String {
    let config = config(language, &format!("wrapper_tests = true\n{table}"));
    let files = backend.generate_bindings(api, &config).expect(language);
    suite(&files, file)
        .unwrap_or_else(|| panic!("{language} emitted no {file}"))
        .content
        .clone()
}

fn record(name: &str, fields: &[(&str, TypeRef)]) -> TypeDef {
    TypeDef {
        name: name.into(),
        rust_path: format!("demo::{name}"),
        has_serde: true,
        fields: fields
            .iter()
            .map(|(name, ty)| FieldDef {
                name: (*name).into(),
                ty: ty.clone(),
                ..FieldDef::default()
            })
            .collect(),
        ..TypeDef::default()
    }
}

fn unit_enum(name: &str, variants: &[&str]) -> EnumDef {
    EnumDef {
        name: name.into(),
        rust_path: format!("demo::{name}"),
        has_serde: true,
        variants: variants
            .iter()
            .map(|name| EnumVariant {
                name: (*name).into(),
                ..EnumVariant::default()
            })
            .collect(),
        ..EnumDef::default()
    }
}

/// The names that follow `prefix` on the lines of `suite`.
fn declared<'a>(suite: &'a str, prefix: &str) -> Vec<&'a str> {
    suite
        .lines()
        .filter_map(|line| line.trim().strip_prefix(prefix)?.split_once('(').map(|(name, _)| name))
        .collect()
}

#[test]
fn kotlin_ignore_takes_a_compile_time_constant() {
    let reason = "a reason that is far longer than one source line of the suite may be, ".repeat(3);
    let suite = generated(
        &KotlinAndroidBackend,
        &api(),
        "kotlin_android",
        &format!("wrapper_test_skips = {{ Point = \"{reason}\" }}"),
        "AlefWrapperTest.kt",
    );
    let (_, ignore) = suite.split_once("@Ignore(").expect("the skipped type is listed");
    let (argument, _) = ignore.split_once("fun ").expect("a test follows");
    assert!(!argument.contains("listOf") && !argument.contains("join"), "{argument}");
}

#[test]
fn test_names_of_a_variant_and_a_type_do_not_collide() {
    let mut api = api();
    api.types.push(record("ShapeLine", &[("label", TypeRef::String)]));
    api.types.push(record("Shape_Line", &[("label", TypeRef::String)]));
    api.enums.push(unit_enum("Shape", &["Line"]));
    let suites = [
        (
            generated(&KotlinAndroidBackend, &api, "kotlin_android", "", "AlefWrapperTest.kt"),
            "fun ",
        ),
        (
            generated(&SwiftBackend, &api, "swift", "", "AlefWrapperTests.swift"),
            "@Test func ",
        ),
    ];
    for (suite, prefix) in suites {
        let names = declared(&suite, prefix);
        let unique: std::collections::BTreeSet<_> = names.iter().collect();
        assert!(names.len() > 3, "{suite}");
        assert_eq!(names.len(), unique.len(), "{names:?}");
    }
}

#[test]
fn zig_tests_only_what_its_declarations_can_read() {
    let mut camel = record("Camel", &[("max_depth", TypeRef::Primitive(PrimitiveType::U32))]);
    camel.serde_rename_all = Some("camelCase".into());
    let mut kebab = unit_enum("Kebab", &["DarkBlue"]);
    kebab.serde_rename_all = Some("kebab-case".into());
    let mut tagged = unit_enum("Tagged", &["Dot"]);
    tagged.serde_tag = Some("kind".into());
    let mut plain = unit_enum("Plain", &["DarkBlue"]);
    plain.serde_rename_all = Some("snake_case".into());
    let mut mixed = unit_enum("Mixed", &["Number", "Empty"]);
    mixed.serde_rename_all = Some("snake_case".into());
    mixed.variants[0].is_tuple = true;
    mixed.variants[0].fields = vec![FieldDef {
        name: "_0".into(),
        ty: TypeRef::Primitive(PrimitiveType::U32),
        ..FieldDef::default()
    }];
    let mut named = unit_enum("Named", &["Circle"]);
    named.variants[0].fields = vec![FieldDef {
        name: "radius".into(),
        ty: TypeRef::Primitive(PrimitiveType::U32),
        ..FieldDef::default()
    }];
    let mut api = api();
    api.types.extend([
        camel,
        record("Holder", &[("camel", TypeRef::Named("Camel".into()))]),
        record("Blob", &[("data", TypeRef::Bytes)]),
        record("Free", &[("extra", TypeRef::Json)]),
    ]);
    api.enums.extend([kebab, tagged, plain, mixed, named]);

    let suite = generated(&ZigBackend, &api, "zig", "", "alef_wrapper_test.zig");

    for label in ["Point", "Plain.DarkBlue", "Mixed.Number"] {
        assert!(
            suite.contains(&format!("test \"codec {label}\"")),
            "{label} lost:\n{suite}"
        );
    }
    for name in ["Camel", "Holder", "Blob", "Free", "Kebab", "Tagged", "Named"] {
        assert!(
            !suite.contains(&format!("test \"codec {name}\"")),
            "{name} cannot be read:\n{suite}"
        );
        assert!(
            !suite.contains(&format!("test \"codec {name}.")),
            "{name} cannot be read:\n{suite}"
        );
        assert!(
            suite.contains(&format!("test \"not covered: {name}")),
            "{name} unlisted:\n{suite}"
        );
    }
}

#[test]
fn csharp_handle_tests_observe_the_task_and_the_async_sequence() {
    let suite = generated(&CsharpBackend, &api(), "csharp", "", "AlefWrapperTests.cs");
    assert!(suite.contains("Assert.ThrowsAsync<ObjectDisposedException>"), "{suite}");
    assert!(
        suite.contains("await task") && suite.contains("await foreach"),
        "{suite}"
    );
}

#[test]
fn java_tests_stay_within_the_method_size_limit_and_check_the_cause() {
    let mut api = api();
    api.types
        .extend((0..120).map(|i| record(&format!("Record{i}"), &[("label", TypeRef::String)])));
    let suite = generated(&JavaBackend, &api, "java", "", "AlefWrapperTest.java");

    let most = suite
        .split("    private static ")
        .map(|method| method.matches("cases.add(").count())
        .max()
        .unwrap_or_default();
    assert!((1..=50).contains(&most), "one method adds {most} cases");
    assert_eq!(suite.matches("cases.add(new Case(").count(), 121);
    assert!(suite.contains("instanceof IllegalStateException"), "{suite}");
}
