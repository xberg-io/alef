//! Regression test for #1107: the cached PyO3 getter of an `Option<Vec>`/`Option<HashMap>`
//! field must return `None` instead of calling `.copy()` on it, on both the first read and the
//! cache hit. Builds the generated binding crate and reads the fields from Python.

use alef::backends::pyo3::Pyo3Backend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;
use alef::core::ir::{ApiSurface, FieldDef, TypeDef, TypeRef};
use std::path::Path;
use std::process::Command;

#[path = "support/python_native.rs"]
mod python_native;

#[test]
fn optional_container_getters_return_none_when_unset() {
    let config = toml::from_str::<NewAlefConfig>(
        "[workspace]\nlanguages=['python']\n[[crates]]\nname='sample-core'\nsources=[]\n[crates.python]\nmodule_name='_sample'\n",
    )
    .unwrap()
    .resolve()
    .unwrap()
    .remove(0);
    let field = |name: &str, ty: TypeRef| FieldDef {
        name: name.into(),
        ty,
        optional: true,
        ..Default::default()
    };
    let api = ApiSurface {
        crate_name: "sample-core".into(),
        types: vec![TypeDef {
            name: "Metadata".into(),
            rust_path: "sample_core::Metadata".into(),
            has_default: true,
            is_clone: true,
            fields: vec![
                field("authors", TypeRef::Vec(Box::new(TypeRef::String))),
                field(
                    "extra",
                    TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
                ),
            ],
            ..Default::default()
        }],
        ..Default::default()
    };
    let generated = Pyo3Backend.generate_bindings(&api, &config).unwrap();
    let binding = &generated[0].content;
    assert!(
        binding.contains("__alef_cached_authors") && binding.contains("__alef_cached_extra"),
        "both optional containers must use the cached getter:\n{binding}"
    );

    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    write(
        root,
        "sample-core/Cargo.toml",
        "[package]\nname='sample-core'\nversion='0.0.0'\nedition='2024'\n",
    );
    write(
        root,
        "sample-core/src/lib.rs",
        include_str!("pyo3_optional_container_getters/core.rs"),
    );
    write(
        root,
        "sample-py/Cargo.toml",
        "[package]\nname='optional-container-probe'\nversion='0.0.0'\nedition='2024'\n[dependencies]\nsample-core={path='../sample-core'}\npyo3={version='0.30',features=['auto-initialize']}\nserde={version='1',features=['derive']}\nserde_json='1'\n",
    );
    write(
        root,
        "sample-py/src/lib.rs",
        &format!(
            "{binding}\n{}",
            include_str!("pyo3_optional_container_getters/probe.rs")
        ),
    );
    write(
        root,
        "sample-py/src/probe.py",
        include_str!("pyo3_optional_container_getters/probe.py"),
    );
    let mut command = Command::new("cargo");
    python_native::configure_python(&mut command);
    let output = command
        .args(["test", "--quiet", "--lib"])
        .current_dir(root.join("sample-py"))
        .env(
            "CARGO_TARGET_DIR",
            Path::new(env!("CARGO_MANIFEST_DIR")).join("target/pyo3-optional-container-probe"),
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
}

fn write(root: &Path, relative: &str, content: &str) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}
