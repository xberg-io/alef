//! Methods of a class whose public name is the native class must accept and return the public
//! `options.py` dataclasses, as free functions do. Builds the generated binding crate, imports
//! the generated package from Python and type-checks a consumer against its stubs.

use alef::backends::pyo3::Pyo3Backend;
use alef::core::backend::Backend;
use alef::core::config::{NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::{ApiSurface, FieldDef, FunctionDef, MethodDef, ParamDef, ReceiverKind, TypeDef, TypeRef};
use std::path::Path;
use std::process::Command;

#[path = "support/python_native.rs"]
mod python_native;

#[test]
fn class_methods_accept_and_return_the_public_types() {
    let (api, config) = surface();
    let root = tempfile::tempdir().unwrap();
    let root = root.path();

    let public = Pyo3Backend.generate_public_api(&api, &config).unwrap();
    for file in &public {
        let name = file.path.file_name().unwrap().to_str().unwrap();
        write(root, &format!("sample/{name}"), &file.content);
    }
    let stubs = Pyo3Backend.generate_type_stubs(&api, &config).unwrap();
    write(root, "sample/_sample.pyi", &stubs[0].content);

    write(
        root,
        "sample-core/Cargo.toml",
        "[package]\nname='sample-core'\nversion='0.0.0'\nedition='2024'\n",
    );
    write(
        root,
        "sample-core/src/lib.rs",
        include_str!("pyo3_method_conversion/core.rs"),
    );
    write(
        root,
        "sample-py/Cargo.toml",
        "[package]\nname='method-conversion-probe'\nversion='0.0.0'\nedition='2024'\n[dependencies]\nsample-core={path='../sample-core'}\npyo3={version='0.30',features=['auto-initialize']}\npyo3-async-runtimes={version='0.30',features=['tokio-runtime']}\nserde={version='1',features=['derive']}\nserde_json='1'\ntokio={version='1',features=['full']}\n",
    );
    let binding = Pyo3Backend.generate_bindings(&api, &config).unwrap();
    write(
        root,
        "sample-py/src/lib.rs",
        &format!(
            "{}\n{}",
            binding[0].content,
            include_str!("pyo3_method_conversion/probe.rs")
        ),
    );
    write(
        root,
        "sample-py/src/probe.py",
        include_str!("pyo3_method_conversion/probe.py"),
    );
    let mut command = Command::new("cargo");
    python_native::configure_python(&mut command);
    let output = command
        .args(["test", "--quiet", "--lib"])
        .current_dir(root.join("sample-py"))
        .env(
            "CARGO_TARGET_DIR",
            Path::new(env!("CARGO_MANIFEST_DIR")).join("target/pyo3-method-conversion-probe"),
        )
        .env("RUSTC_WRAPPER", "")
        .output()
        .unwrap();
    assert!(
        output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    write(root, "pyrefly.toml", "project-includes=['*.py']\nsearch-path=['.']\n");
    write(root, "consumer.py", include_str!("pyo3_method_conversion/consumer.py"));
    let checked = Command::new("pyrefly")
        .args(["check", "consumer.py", "sample/api.py"])
        .current_dir(root)
        .output()
        .unwrap();
    assert!(
        checked.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&checked.stdout),
        String::from_utf8_lossy(&checked.stderr)
    );
}

fn surface() -> (ApiSurface, ResolvedCrateConfig) {
    let config = toml::from_str::<NewAlefConfig>(
        "[workspace]\nlanguages=['python']\n[[crates]]\nname='sample-core'\nsources=[]\n[crates.python]\nmodule_name='_sample'\n[crates.python.stubs]\noutput='sample'\n",
    )
    .unwrap()
    .resolve()
    .unwrap()
    .remove(0);
    let named = |name: &str| TypeRef::Named(name.into());
    let data = |name: &str| TypeDef {
        name: name.into(),
        rust_path: format!("sample_core::{name}"),
        has_default: true,
        is_clone: true,
        fields: vec![FieldDef {
            name: "label".into(),
            ty: TypeRef::String,
            ..Default::default()
        }],
        ..Default::default()
    };
    let param = |name: &str, ty: TypeRef| ParamDef {
        name: name.into(),
        ty,
        ..Default::default()
    };
    let method = |name: &str, params: Vec<ParamDef>, return_type: TypeRef| MethodDef {
        name: name.into(),
        params,
        return_type,
        receiver: Some(ReceiverKind::Ref),
        ..Default::default()
    };
    let constructor = |name: &str, params: Vec<ParamDef>| MethodDef {
        is_static: true,
        receiver: None,
        ..method(name, params, named("Engine"))
    };
    let mut maybe_config = param("config", named("Config"));
    maybe_config.optional = true;
    let engine = TypeDef {
        name: "Engine".into(),
        rust_path: "sample_core::Engine".into(),
        is_opaque: true,
        is_clone: true,
        methods: vec![
            constructor("new", Vec::new()),
            constructor("with_config", vec![param("config", named("Config"))]),
            method("configuration", Vec::new(), named("Config")),
            method(
                "process",
                vec![param("source", TypeRef::String), param("config", named("Config"))],
                named("Report"),
            ),
            method(
                "maybe",
                vec![maybe_config],
                TypeRef::Optional(Box::new(named("Report"))),
            ),
            method(
                "batch",
                vec![param("configs", TypeRef::Vec(Box::new(named("Config"))))],
                TypeRef::Vec(Box::new(named("Report"))),
            ),
            MethodDef {
                is_async: true,
                ..method("run", vec![param("config", named("Config"))], named("Report"))
            },
            method("name", Vec::new(), TypeRef::String),
        ],
        ..Default::default()
    };
    let api = ApiSurface {
        crate_name: "sample-core".into(),
        types: vec![data("Config"), data("Report"), engine],
        functions: vec![FunctionDef {
            name: "engine".into(),
            rust_path: "sample_core::engine".into(),
            return_type: named("Engine"),
            ..Default::default()
        }],
        ..Default::default()
    };
    (api, config)
}

fn write(root: &Path, relative: &str, content: &str) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}
