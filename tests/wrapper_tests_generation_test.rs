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
use alef::core::ir::{ApiSurface, FieldDef, FunctionDef, ParamDef, TypeDef, TypeRef};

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
