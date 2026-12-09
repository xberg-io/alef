//! End-to-end coverage for the borrowed byte wrapper (#1040), the `PyRef` config parameter
//! (#1052) and the cached heavy-field getters (#1044): the generated crate must compile and
//! accept real Python `bytes` values, and repeated attribute reads must return the same object.
//!
//! The in-process generator tests assert on emitted source; only compiling and calling the module
//! proves the wrapper's `FromPyObject`/`IntoPyObject` impls, the `py-clone` requirement and the
//! `From<&T>` borrowed conversion actually line up.

use super::Pyo3Backend;
use crate::core::backend::Backend;
use crate::core::config::{ResolvedCrateConfig, new_config::NewAlefConfig};
use crate::core::ir::{
    ApiSurface, FieldDef, FunctionDef, MethodDef, ParamDef, PrimitiveType, ReceiverKind, TypeDef, TypeRef,
};
use std::path::Path;

const CORE_SOURCE: &str = r#"
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct ExtractInput {
    pub bytes: Option<Vec<u8>>,
    pub data: Vec<u8>,
    pub chunks: Vec<Vec<u8>>,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct BoundaryConfig {
    pub enabled: bool,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Leaf {
    pub title: String,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct OcrConfig {
    pub tessdata_bytes: Option<std::collections::HashMap<String, Vec<u8>>>,
    pub fallback_bytes: Option<std::collections::HashMap<String, Option<Vec<u8>>>>,
}

impl OcrConfig {
    pub fn language_count(&self) -> usize {
        self.tessdata_bytes.as_ref().map_or(0, std::collections::HashMap::len)
    }
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Report {
    pub content: String,
    pub leaves: Vec<Leaf>,
    pub names: Vec<String>,
    pub extra: std::collections::HashMap<String, String>,
    pub leaf: Option<Leaf>,
    pub count: u32,
}

pub fn count_borrowed(pdf_bytes: &[u8]) -> usize {
    pdf_bytes.len()
}

pub fn count_owned(bytes: Vec<u8>) -> usize {
    bytes.len()
}

pub fn ocr_language_count(config: OcrConfig) -> usize {
    config.language_count()
}

pub fn extract(input: ExtractInput, config: &BoundaryConfig) -> usize {
    if config.enabled {
        input.bytes.map_or(0, |bytes| bytes.len())
    } else {
        0
    }
}
"#;

const RUNTIME_TEST: &str = r#"
#[test]
fn generated_boundary_accepts_python_bytes_and_a_borrowed_config() {
    use pyo3::types::PyBytes;

    Python::initialize();
    Python::attach(|py| {
        let module = PyModule::new(py, "bytes_binding").expect("module");
        module
            .add_function(pyo3::wrap_pyfunction!(count_borrowed, &module).unwrap())
            .unwrap();
        module
            .add_function(pyo3::wrap_pyfunction!(count_owned, &module).unwrap())
            .unwrap();
        module
            .add_function(pyo3::wrap_pyfunction!(extract, &module).unwrap())
            .unwrap();

        let borrowed: usize = module
            .getattr("count_borrowed")
            .unwrap()
            .call1((PyBytes::new(py, b"hello"),))
            .unwrap()
            .extract()
            .unwrap();
        assert_eq!(borrowed, 5);

        let owned: usize = module
            .getattr("count_owned")
            .unwrap()
            .call1((PyBytes::new(py, b"four"),))
            .unwrap()
            .extract()
            .unwrap();
        assert_eq!(owned, 4);

        let input = Py::new(
            py,
            ExtractInput {
                bytes: Some(AlefPyBytes::Owned(b"abc".to_vec())),
                data: AlefPyBytes::Owned(vec![7, 8]),
                chunks: vec![AlefPyBytes::Owned(vec![9])],
                ..Default::default()
            },
        )
        .unwrap();
        let config = Py::new(
            py,
            BoundaryConfig {
                enabled: true,
                ..Default::default()
            },
        )
        .unwrap();
        let extracted: usize = module
            .getattr("extract")
            .unwrap()
            .call1((input, config))
            .unwrap()
            .extract()
            .unwrap();
        assert_eq!(extracted, 3);

        // #1044: heavy field getters build the Python object once and hand the same object
        // back on later reads. Only compiling the generated `#[getter]`s and calling them
        // proves the `#[pyclass(dict)]` cache and the `&Bound<Self>` receiver line up.
        let report = Py::new(
            py,
            Report::from(test_lib::Report {
                content: "hello".to_string(),
                leaves: vec![test_lib::Leaf {
                    title: "leaf".to_string(),
                }],
                names: vec!["name".to_string()],
                extra: [("key".to_string(), "value".to_string())].into_iter().collect(),
                leaf: Some(test_lib::Leaf {
                    title: "optional".to_string(),
                }),
                count: 7,
            }),
        )
        .unwrap();
        let first_content = report.bind(py).getattr("content").unwrap();
        let second_content = report.bind(py).getattr("content").unwrap();
        assert!(first_content.is(&second_content));
        assert_eq!(first_content.extract::<String>().unwrap(), "hello");

        // A container getter hands out a fresh shallow outer container per read: its elements are
        // the shared cached Python objects, but mutating the list/dict cannot change the document.
        let first_leaves = report.bind(py).getattr("leaves").unwrap();
        let second_leaves = report.bind(py).getattr("leaves").unwrap();
        assert!(
            !first_leaves.is(&second_leaves),
            "a Vec field must return a new outer list on every read"
        );
        assert_eq!(first_leaves.len().unwrap(), 1);
        assert_eq!(second_leaves.len().unwrap(), 1);
        assert!(
            first_leaves.get_item(0).unwrap().is(&second_leaves.get_item(0).unwrap()),
            "the list elements must stay shared"
        );

        let first_extra = report.bind(py).getattr("extra").unwrap();
        let second_extra = report.bind(py).getattr("extra").unwrap();
        assert!(
            !first_extra.is(&second_extra),
            "a Map field must return a new outer dict on every read"
        );
        assert_eq!(
            first_extra
                .extract::<std::collections::HashMap<String, String>>()
                .unwrap(),
            [("key".to_string(), "value".to_string())].into_iter().collect()
        );

        assert_eq!(
            report.bind(py).getattr("count").unwrap().extract::<u32>().unwrap(),
            7
        );

        // #1073: a byte map crosses into the binding as `AlefPyBytes` values, and both the
        // `From<core::OcrConfig>` construction and the delegated `language_count` method (which
        // rebuilds the core value from `self` through the lossy helper) must decode each value.
        let ocr = Py::new(
            py,
            OcrConfig::from(test_lib::OcrConfig {
                tessdata_bytes: Some(
                    [("eng".to_string(), vec![1, 2, 3])].into_iter().collect(),
                ),
                fallback_bytes: Some(
                    [("deu".to_string(), Some(vec![4, 5]))].into_iter().collect(),
                ),
            }),
        )
        .unwrap();
        let language_count: usize = ocr
            .bind(py)
            .call_method0("language_count")
            .unwrap()
            .extract()
            .unwrap();
        assert_eq!(language_count, 1);

        // #1040: an owned vector moves on both sides of the wrapper. Pointer identity proves the
        // allocation was not copied; the previous `Arc<[u8]>`/`as_slice().to_vec()` pair failed
        // both assertions.
        let owned = b"move-through-wrapper".to_vec();
        let owned_pointer = owned.as_ptr();
        let moved: Vec<u8> = AlefPyBytes::Owned(owned).into();
        assert_eq!(moved.as_ptr(), owned_pointer);

        let owned = b"wrap-without-copy".to_vec();
        let owned_pointer = owned.as_ptr();
        let moved: Vec<u8> = AlefPyBytes::from(owned).into();
        assert_eq!(moved.as_ptr(), owned_pointer);

        // A Python input stays borrowed: the wrapper points at the interpreter's buffer.
        let python_bytes = PyBytes::new(py, b"borrowed");
        let input: AlefPyBytes = python_bytes.extract().unwrap();
        assert!(matches!(&input, AlefPyBytes::Python(_)));
        assert_eq!(input.as_ptr(), python_bytes.as_bytes().as_ptr());
    });
}
"#;

fn field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.into(),
        ty,
        ..Default::default()
    }
}

fn param(name: &str, ty: TypeRef, is_ref: bool) -> ParamDef {
    ParamDef {
        name: name.into(),
        ty,
        is_ref,
        ..Default::default()
    }
}

fn api_surface() -> ApiSurface {
    ApiSurface {
        crate_name: "test-lib".into(),
        version: "0.1.0".into(),
        types: vec![
            TypeDef {
                name: "ExtractInput".into(),
                rust_path: "test_lib::ExtractInput".into(),
                has_serde: true,
                has_default: true,
                fields: vec![
                    field("bytes", TypeRef::Optional(Box::new(TypeRef::Bytes))),
                    field("data", TypeRef::Bytes),
                    field("chunks", TypeRef::Vec(Box::new(TypeRef::Bytes))),
                ],
                ..Default::default()
            },
            TypeDef {
                name: "BoundaryConfig".into(),
                rust_path: "test_lib::BoundaryConfig".into(),
                has_serde: true,
                has_default: true,
                fields: vec![field("enabled", TypeRef::Primitive(PrimitiveType::Bool))],
                ..Default::default()
            },
            TypeDef {
                name: "Leaf".into(),
                rust_path: "test_lib::Leaf".into(),
                has_serde: true,
                has_default: true,
                is_clone: true,
                fields: vec![field("title", TypeRef::String)],
                ..Default::default()
            },
            TypeDef {
                name: "Report".into(),
                rust_path: "test_lib::Report".into(),
                has_serde: true,
                has_default: true,
                is_clone: true,
                fields: vec![
                    field("content", TypeRef::String),
                    field("leaves", TypeRef::Vec(Box::new(TypeRef::Named("Leaf".into())))),
                    field("names", TypeRef::Vec(Box::new(TypeRef::String))),
                    field(
                        "extra",
                        TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
                    ),
                    field("leaf", TypeRef::Optional(Box::new(TypeRef::Named("Leaf".into())))),
                    field("count", TypeRef::Primitive(PrimitiveType::U32)),
                ],
                ..Default::default()
            },
            TypeDef {
                name: "OcrConfig".into(),
                rust_path: "test_lib::OcrConfig".into(),
                has_serde: true,
                has_default: true,
                is_clone: true,
                fields: vec![
                    FieldDef {
                        optional: true,
                        ..field(
                            "tessdata_bytes",
                            TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::Bytes)),
                        )
                    },
                    FieldDef {
                        optional: true,
                        ..field(
                            "fallback_bytes",
                            TypeRef::Map(
                                Box::new(TypeRef::String),
                                Box::new(TypeRef::Optional(Box::new(TypeRef::Bytes))),
                            ),
                        )
                    },
                ],
                methods: vec![MethodDef {
                    name: "language_count".into(),
                    return_type: TypeRef::Primitive(PrimitiveType::Usize),
                    receiver: Some(ReceiverKind::Ref),
                    ..MethodDef::default()
                }],
                ..Default::default()
            },
        ],
        functions: vec![
            FunctionDef {
                name: "count_borrowed".into(),
                rust_path: "test_lib::count_borrowed".into(),
                params: vec![param("pdf_bytes", TypeRef::Bytes, true)],
                return_type: TypeRef::Primitive(PrimitiveType::Usize),
                ..Default::default()
            },
            FunctionDef {
                name: "count_owned".into(),
                rust_path: "test_lib::count_owned".into(),
                params: vec![param("bytes", TypeRef::Bytes, false)],
                return_type: TypeRef::Primitive(PrimitiveType::Usize),
                ..Default::default()
            },
            FunctionDef {
                name: "extract".into(),
                rust_path: "test_lib::extract".into(),
                params: vec![
                    param("input", TypeRef::Named("ExtractInput".into()), false),
                    param("config", TypeRef::Named("BoundaryConfig".into()), true),
                ],
                return_type: TypeRef::Primitive(PrimitiveType::Usize),
                ..Default::default()
            },
            FunctionDef {
                name: "ocr_language_count".into(),
                rust_path: "test_lib::ocr_language_count".into(),
                params: vec![param("config", TypeRef::Named("OcrConfig".into()), false)],
                return_type: TypeRef::Primitive(PrimitiveType::Usize),
                ..Default::default()
            },
        ],
        ..Default::default()
    }
}

fn fixture_config(binding_directory: &Path) -> ResolvedCrateConfig {
    let config: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["python"]
[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]
[crates.python]
module_name = "_test_lib"
"#,
    )
    .unwrap();
    let mut config = config.resolve().unwrap().remove(0);
    config
        .output_paths
        .insert("python".into(), binding_directory.join("src"));
    config
}

fn write_fixture(root: &Path) -> std::path::PathBuf {
    let core = root.join("test-lib");
    let binding = root.join("test-lib-py");
    std::fs::create_dir_all(core.join("src")).unwrap();
    std::fs::create_dir_all(binding.join("src")).unwrap();
    std::fs::write(core.join("src/lib.rs"), CORE_SOURCE).unwrap();
    std::fs::write(
        core.join("Cargo.toml"),
        r#"
[package]
name = "test-lib"
version = "0.1.0"
edition = "2024"
[dependencies]
serde = { version = "1", features = ["derive"] }
"#,
    )
    .unwrap();
    // `py-clone` is what the scaffolded crate enables so the generated wrapper can be cloned by
    // a `#[pyclass(frozen, from_py_object)]` without the GIL.
    std::fs::write(
        binding.join("Cargo.toml"),
        r#"
[package]
name = "test-lib-py"
version = "0.1.0"
edition = "2024"
[dependencies]
pyo3 = { version = "=0.29.2", features = ["py-clone"] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
test-lib = { path = "../test-lib" }
"#,
    )
    .unwrap();
    binding
}

#[test]
fn generated_bytes_and_pyref_boundary_compiles_and_runs() {
    let temporary_directory = tempfile::tempdir().unwrap();
    let binding = write_fixture(temporary_directory.path());
    let generated = Pyo3Backend
        .generate_bindings(&api_surface(), &fixture_config(&binding))
        .unwrap();
    let mut source = generated
        .iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .expect("generated pyo3 lib.rs")
        .content
        .clone();
    assert!(source.contains("pub enum AlefPyBytes"), "{source}");
    // #1040: Python input borrows the bytes object (PyBackedBytes) instead of copying it, and the
    // owned variant moves through both conversions instead of copying again.
    assert!(
        source.contains("Python(pyo3::pybacked::PyBackedBytes)"),
        "the input variant must borrow the Python buffer:\n{source}"
    );
    assert!(
        source.contains("PyBackedBytes as pyo3::FromPyObject"),
        "input extraction must go through PyBackedBytes:\n{source}"
    );
    assert!(source.contains("Owned(Vec<u8>)"), "{source}");
    assert!(
        source.contains("AlefPyBytes::Owned(bytes) => bytes,"),
        "an owned vector must move back into the core:\n{source}"
    );
    assert!(
        !source.contains("Arc::from(bytes)"),
        "wrapping an owned vector must not copy it through an Arc:\n{source}"
    );
    assert!(
        source.contains("bytes: val.bytes.map(Into::into)")
            || source.contains("bytes: val.bytes.map(|item| item.into())"),
        "an Option<Vec<u8>> field must move through Into, not to_vec:\n{source}"
    );
    assert!(
        !source.contains("bytes: val.bytes.map(|v| v.to_vec())"),
        "an owned byte vector must not be copied again:\n{source}"
    );
    assert!(
        source.contains("data: val.data.into(),"),
        "a plain `Vec<u8>` field must move into core:\n{source}"
    );
    assert!(
        source.contains("chunks: val.chunks.into_iter().map(") && !source.contains("chunk.to_vec()"),
        "a `Vec<Vec<u8>>` field must move every element:\n{source}"
    );
    assert!(source.contains("pdf_bytes: AlefPyBytes"), "{source}");
    assert!(source.contains("config: pyo3::PyRef<'_, BoundaryConfig>"), "{source}");
    assert!(source.contains("impl From<&BoundaryConfig>"), "{source}");
    // #1073: every map value must be decoded from `AlefPyBytes`, both in the `From` conversion
    // and in the `self` -> core rebuild of the delegated method.
    assert!(
        source.contains("v.map(Into::into)"),
        "an optional map value must be decoded:\n{source}"
    );
    assert!(
        source.matches("(k, v.into())").count() >= 2,
        "the plain map conversion and the lossy method must both decode values:\n{source}"
    );
    assert!(
        !source.contains("(k.into(), v)"),
        "no raw `AlefPyBytes` map value may survive:\n{source}"
    );
    source.push_str(RUNTIME_TEST);
    std::fs::write(binding.join("src/lib.rs"), &source).unwrap();

    let mut command = std::process::Command::new("cargo");
    crate::test_support::python_native::configure_python(&mut command);
    let output = command
        .args(["test", "--quiet", "--manifest-path"])
        .arg(binding.join("Cargo.toml"))
        .env("CARGO_TARGET_DIR", temporary_directory.path().join("target"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "generated byte/PyRef bindings must compile and accept Python bytes:\n{}\n{}\n{source}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}
