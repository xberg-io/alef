use super::Pyo3Backend;
use super::config::cfg_present_for_pyo3;
use super::mutex::{rewrite_to_tokio_mutex_impl, rewrite_to_tokio_mutex_struct};
use crate::backends::pyo3::type_map::Pyo3Mapper;
use crate::codegen::generators::gen_pyo3_data_enum_with_mapper;
use crate::core::backend::Backend;
use crate::core::config::Language;
use crate::core::ir::{EnumDef, EnumVariant, FieldDef, PrimitiveType, TypeRef};

#[test]
fn unit_enum_supports_map_keys_and_required_record_has_no_invented_default() {
    let cfg = super::config::binding_config("core", true);
    let role = EnumDef {
        name: "Role".into(),
        variants: vec![EnumVariant {
            name: "Source".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let generated = crate::codegen::generators::gen_enum(&role, &cfg, None);
    // PyO3's `eq_int` support needs PartialEq, while the Python-facing hash is
    // supplied by the generated __hash__ method below; Rust Eq/Hash derives are
    // neither required nor emitted for this wrapper.
    assert!(generated.contains("PartialEq"), "{generated}");
    assert!(generated.contains("fn __hash__(&self) -> isize"), "{generated}");
    assert!(generated.contains("self.clone() as isize"), "{generated}");
    let request = crate::core::ir::TypeDef {
        name: "Request".into(),
        fields: vec![FieldDef {
            name: "policy".into(),
            ty: TypeRef::Named("RequiredPolicy".into()),
            ..Default::default()
        }],
        has_default: false,
        ..Default::default()
    };
    let generated = crate::codegen::generators::gen_struct(&request, &Pyo3Mapper::new(), &cfg);
    assert!(!generated.contains("Default"), "{generated}");
}

#[test]
fn tuple_variant_factory_accepts_typed_payload_without_shadowing_getter() {
    let def = EnumDef {
        name: "Policy".into(),
        rust_path: "core::Policy".into(),
        serde_tag: Some("operation".into()),
        serde_content: Some("policy".into()),
        variants: vec![EnumVariant {
            name: "Analyze".into(),
            is_tuple: true,
            fields: vec![FieldDef {
                name: "_0".into(),
                ty: TypeRef::Named("AnalyzePolicy".into()),
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    };
    let generated = gen_pyo3_data_enum_with_mapper(&def, "core", Some(&Pyo3Mapper::new()));
    assert!(
        generated.contains("_factory_from_analyze(value: AnalyzePolicy)"),
        "{generated}"
    );
    assert!(generated.contains("Policy::Analyze(value.into())"), "{generated}");
    assert!(generated.contains("fn analyze(&self)"), "{generated}");
    syn::parse_file(&generated).expect("factory and accessor must form valid Rust");
}

/// The production pyo3 data-enum path emits one `#[staticmethod]` constructor per data-carrying
/// struct variant, mapped through the real `Pyo3Mapper`. Proves the wiring at `gen_bindings/mod.rs`,
/// not just the generator helper.
#[test]
fn data_enum_emits_variant_constructors_through_pyo3_mapper() {
    let str_field = |name: &str| FieldDef {
        name: name.to_string(),
        ty: TypeRef::String,
        ..Default::default()
    };
    let def = EnumDef {
        name: "EmbeddingModelType".to_string(),
        rust_path: "crate::EmbeddingModelType".to_string(),
        serde_content: None,
        serde_tag: Some("type".to_string()),
        has_serde: true,
        is_clone: true,
        variants: vec![
            EnumVariant {
                name: "Preset".to_string(),
                fields: vec![str_field("name")],
                ..Default::default()
            },
            EnumVariant {
                name: "Custom".to_string(),
                fields: vec![
                    str_field("model_id"),
                    FieldDef {
                        name: "dimensions".to_string(),
                        ty: TypeRef::Primitive(PrimitiveType::U32),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    let generated = gen_pyo3_data_enum_with_mapper(&def, "core", Some(&Pyo3Mapper::new()));

    assert!(generated.contains("#[staticmethod]"), "{generated}");
    assert!(generated.contains(r#"#[pyo3(name = "preset")]"#), "{generated}");
    assert!(
        generated.contains("pub fn _factory_preset(name: String) -> Self"),
        "{generated}"
    );
    assert!(
        generated.contains("Self { inner: crate::EmbeddingModelType::Preset { name } }"),
        "{generated}"
    );
    assert!(generated.contains(r#"#[pyo3(name = "custom")]"#), "{generated}");
    assert!(
        generated.contains("pub fn _factory_custom(model_id: String, dimensions: u32) -> Self"),
        "{generated}"
    );
    assert!(
        generated.contains("Self { inner: crate::EmbeddingModelType::Custom { model_id, dimensions } }"),
        "{generated}"
    );
}

/// Pyo3Backend::name returns "pyo3".
#[test]
fn pyo3_backend_name_is_pyo3() {
    let b = Pyo3Backend;
    assert_eq!(b.name(), "pyo3");
}

/// Pyo3Backend::language returns Language::Python.
#[test]
fn pyo3_backend_language_is_python() {
    let b = Pyo3Backend;
    assert_eq!(b.language(), Language::Python);
}

/// rewrite_to_tokio_mutex_struct replaces std::sync::Mutex with tokio::sync::Mutex in struct.
#[test]
fn rewrite_tokio_mutex_struct_replaces_std_mutex() {
    let input = "pub inner: Arc<std::sync::Mutex<MyType>>";
    let result = rewrite_to_tokio_mutex_struct(input);
    assert_eq!(result, "pub inner: Arc<tokio::sync::Mutex<MyType>>");
}

/// rewrite_to_tokio_mutex_struct is a no-op when no std::sync::Mutex is present.
#[test]
fn rewrite_tokio_mutex_struct_noop_when_no_std_mutex() {
    let input = "pub inner: Arc<tokio::sync::Mutex<MyType>>";
    let result = rewrite_to_tokio_mutex_struct(input);
    assert_eq!(result, input);
}

/// rewrite_to_tokio_mutex_impl replaces all three patterns in impl block.
#[test]
fn rewrite_tokio_mutex_impl_replaces_all_patterns() {
    let input = concat!(
        "pub inner: Arc<std::sync::Mutex<MyType>>,\n",
        "Self { inner: Arc::new(std::sync::Mutex::new(val)) }\n",
        "let guard = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);\n",
        "let result = inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner).run().await;\n",
    );
    let result = rewrite_to_tokio_mutex_impl(input);
    assert!(result.contains("Arc<tokio::sync::Mutex<MyType>>"));
    assert!(result.contains("Arc::new(tokio::sync::Mutex::new(val))"));
    assert!(result.contains("let guard = self.inner.blocking_lock();"));
    assert!(result.contains("let result = inner.lock().await.run().await;"));
}

/// rewrite_to_tokio_mutex_impl is a no-op when no std patterns are present.
#[test]
fn rewrite_tokio_mutex_impl_noop_when_already_tokio() {
    let input = concat!(
        "pub inner: Arc<tokio::sync::Mutex<MyType>>,\n",
        "Self { inner: Arc::new(tokio::sync::Mutex::new(val)) }\n",
        "let guard = self.inner.lock().await;\n",
    );
    let result = rewrite_to_tokio_mutex_impl(input);
    assert_eq!(result, input);
}

/// `cfg_present_for_pyo3` accepts `not(target_arch = "wasm32")` gates.
#[test]
fn cfg_present_for_pyo3_accepts_non_wasm_gate() {
    assert!(cfg_present_for_pyo3("not(target_arch = \"wasm32\")"));
    assert!(cfg_present_for_pyo3("not (target_arch = \"wasm32\")"));
}

/// `cfg_present_for_pyo3` accepts feature gates since pyo3 compiles with known features.
#[test]
fn cfg_present_for_pyo3_accepts_feature_gates() {
    assert!(cfg_present_for_pyo3("feature = \"pdf\""));
    assert!(cfg_present_for_pyo3("feature = \"html\""));
    assert!(cfg_present_for_pyo3("feature=\"tree-sitter\""));
    assert!(cfg_present_for_pyo3(
        "any(feature=\"keywords-yake\", feature=\"keywords-rake\")"
    ));
}

/// `cfg_present_for_pyo3` rejects unsupported gates.
#[test]
fn cfg_present_for_pyo3_rejects_unsupported_gates() {
    assert!(!cfg_present_for_pyo3("target_arch = \"wasm32\""));
    assert!(!cfg_present_for_pyo3("any(unix, windows)"));
    assert!(!cfg_present_for_pyo3("any(unix, feature=\"pdf\")"));
}

fn python_config() -> crate::core::config::ResolvedCrateConfig {
    let cfg: crate::core::config::new_config::NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["python"]

[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]

[crates.python]
module_name = "test_lib"
"#,
    )
    .unwrap();
    cfg.resolve().unwrap().remove(0)
}

/// A `#[pyo3(get)]` field getter and a `#[pymethods]` wrapper with the same Python name both
/// bind that name on the class. pyo3 registers the method last, which silently kills the getter
/// and turns the documented attribute into a bound method. The field wins; the wrapper is
/// dropped, matching the ffi/wasm/go/ruby resolution.
#[test]
fn struct_impl_block_skips_method_colliding_with_a_field_getter() {
    use crate::core::ir::{ApiSurface, MethodDef, ReceiverKind, TypeDef};

    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "LlmConfig".to_string(),
            rust_path: "test_lib::LlmConfig".to_string(),
            has_serde: true,
            fields: vec![FieldDef {
                name: "providers".to_string(),
                ty: TypeRef::String,
                optional: true,
                ..Default::default()
            }],
            methods: vec![MethodDef {
                name: "providers".to_string(),
                return_type: TypeRef::String,
                receiver: Some(ReceiverKind::Ref),
                cfg: None,
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    };

    let files = Pyo3Backend.generate_bindings(&api, &python_config()).unwrap();
    let content = &files[0].content;

    assert!(
        content.contains("pub providers:"),
        "the struct field must still be emitted:\n{content}"
    );
    let wrappers = content.matches("fn providers(&self)").count();
    assert_eq!(
        wrappers, 0,
        "the same-named #[pymethods] wrapper must be skipped, found {wrappers}:\n{content}"
    );
}

#[test]
fn from_json_deserializes_the_core_type_before_conversion() {
    use crate::core::ir::{ApiSurface, TypeDef};

    let temporary_directory = tempfile::tempdir().unwrap();
    let binding_directory = temporary_directory.path().join("test-lib-py");
    std::fs::create_dir_all(binding_directory.join("src")).unwrap();
    std::fs::write(
        binding_directory.join("Cargo.toml"),
        "[dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\nserde_json = \"1\"\n",
    )
    .unwrap();
    let mut config = python_config();
    config
        .output_paths
        .insert("python".to_string(), binding_directory.join("src"));

    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![
            TypeDef {
                name: "ExtractionConfig".to_string(),
                rust_path: "test-lib::config::ExtractionConfig".to_string(),
                has_serde: true,
                fields: vec![FieldDef {
                    name: "chunking".to_string(),
                    ty: TypeRef::String,
                    ..Default::default()
                }],
                ..Default::default()
            },
            TypeDef {
                name: "BorrowedConfig".to_string(),
                rust_path: "test-lib::config::BorrowedConfig".to_string(),
                has_serde: true,
                has_lifetime_params: true,
                fields: vec![FieldDef {
                    name: "label".to_string(),
                    ty: TypeRef::String,
                    ..Default::default()
                }],
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    let files = Pyo3Backend.generate_bindings(&api, &config).unwrap();
    let content = &files[0].content;

    assert!(
        content.contains("serde_json::from_str::<test_lib::config::ExtractionConfig>(&json_str)"),
        "from_json must preserve the core serde contract before converting to the binding: {content}"
    );
    assert!(
        content.contains("serde_json::from_str::<test_lib::config::BorrowedConfig<'_>>(&json_str)"),
        "from_json must specialize lifetime-bearing core DTOs before deserializing: {content}"
    );
    assert!(
        content.contains(".map(Into::into)"),
        "from_json must convert the deserialized core value into the pyo3 wrapper: {content}"
    );
}

#[test]
fn nested_data_enum_records_are_not_skipped_as_opaque() {
    use crate::core::ir::{ApiSurface, TypeDef};
    let record = |name: &str, field: &str, ty: TypeRef| TypeDef {
        name: name.into(),
        rust_path: format!("test_lib::{name}"),
        has_serde: true,
        fields: vec![FieldDef {
            name: field.into(),
            ty,
            ..Default::default()
        }],
        ..Default::default()
    };
    let api = ApiSurface {
        crate_name: "test-lib".into(),
        version: "0.1.0".into(),
        enums: vec![EnumDef {
            name: "Policy".into(),
            rust_path: "test_lib::Policy".into(),
            has_serde: true,
            variants: vec![EnumVariant {
                name: "Analyze".into(),
                fields: vec![FieldDef {
                    name: "label".into(),
                    ty: TypeRef::String,
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        }],
        types: vec![
            record("Request", "policy", TypeRef::Named("Policy".into())),
            record("Prepared", "request", TypeRef::Named("Request".into())),
            record(
                "Batch",
                "items",
                TypeRef::Vec(Box::new(TypeRef::Named("Prepared".into()))),
            ),
        ],
        ..Default::default()
    };
    let files = Pyo3Backend.generate_bindings(&api, &python_config()).unwrap();
    let content = &files[0].content;
    assert!(content.contains("pub request: Request"));
    assert!(content.contains("pub items: Vec<Prepared>"));
    assert!(!content.contains("#[serde(skip)]"), "{content}");
    syn::parse_file(content).unwrap();
}

#[test]
fn lifetime_from_json_compiles_for_a_borrowing_core_dto() {
    use crate::core::ir::{ApiSurface, CoreWrapper, TypeDef};

    let temporary_directory = tempfile::tempdir().unwrap();
    let core_directory = temporary_directory.path().join("test-lib");
    let binding_directory = temporary_directory.path().join("test-lib-py");
    std::fs::create_dir_all(core_directory.join("src")).unwrap();
    std::fs::create_dir_all(binding_directory.join("src")).unwrap();
    std::fs::write(
        core_directory.join("Cargo.toml"),
        "[package]\nname = \"test-lib\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
         [dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\n",
    )
    .unwrap();
    std::fs::write(
        core_directory.join("src/lib.rs"),
        "use std::borrow::Cow;\n\
         #[derive(Clone, serde::Deserialize)]\n\
         pub struct BorrowedConfig<'a> {\n\
             #[serde(borrow)]\n\
             pub label: Cow<'a, str>,\n\
         }\n",
    )
    .unwrap();
    std::fs::write(
        binding_directory.join("Cargo.toml"),
        "[package]\nname = \"test-lib-py\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
         [dependencies]\npyo3 = \"=0.29.2\"\nserde = { version = \"1\", features = [\"derive\"] }\n\
         serde_json = \"1\"\ntest-lib = { path = \"../test-lib\" }\n",
    )
    .unwrap();

    let mut config = python_config();
    config.python.as_mut().unwrap().module_name = Some("_test_lib".to_string());
    config
        .output_paths
        .insert("python".to_string(), binding_directory.join("src"));
    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "BorrowedConfig".to_string(),
            rust_path: "test-lib::BorrowedConfig".to_string(),
            has_serde: true,
            has_lifetime_params: true,
            fields: vec![FieldDef {
                name: "label".to_string(),
                ty: TypeRef::String,
                core_wrapper: CoreWrapper::Cow,
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    };
    let generated = Pyo3Backend.generate_bindings(&api, &config).unwrap();
    std::fs::write(binding_directory.join("src/lib.rs"), &generated[0].content).unwrap();

    let output = std::process::Command::new("cargo")
        .args(["check", "--quiet", "--manifest-path"])
        .arg(binding_directory.join("Cargo.toml"))
        .env("CARGO_TARGET_DIR", temporary_directory.path().join("target"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "generated borrowing DTO binding must compile:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Regression test for issue #380, exercised through the real `Pyo3Backend::generate_bindings`
/// path (not just the `gen_function` unit): a `&mut T` DTO parameter on a unit-returning free
/// function must render as a binding that returns the mutated intermediate.
#[test]
fn generate_bindings_writeback_free_function_returns_mutated_dto() {
    use crate::core::ir::{ApiSurface, FunctionDef, ParamDef};

    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![crate::core::ir::TypeDef {
            name: "Record".to_string(),
            rust_path: "test_lib::Record".to_string(),
            has_serde: true,
            fields: vec![FieldDef {
                name: "score".to_string(),
                ty: TypeRef::Primitive(PrimitiveType::U32),
                ..Default::default()
            }],
            ..Default::default()
        }],
        functions: vec![FunctionDef {
            name: "tag_record".to_string(),
            rust_path: "test_lib::tag_record".to_string(),
            params: vec![ParamDef {
                name: "record".to_string(),
                ty: TypeRef::Named("Record".to_string()),
                is_ref: true,
                is_mut: true,
                ..Default::default()
            }],
            return_type: TypeRef::Unit,
            ..Default::default()
        }],
        ..Default::default()
    };

    let files = Pyo3Backend.generate_bindings(&api, &python_config()).unwrap();
    let content = &files[0].content;

    assert!(
        content.contains("record_core.into()"),
        "expected the write-back tail through the real generate_bindings path:\n{content}"
    );
}

/// `reject_unsupported_writeback` must fire through the real `Pyo3Backend::generate_bindings`
/// path: a `&mut T` DTO param on a function that ALSO returns a value has no free return slot
/// for the write-back value, so generation must fail loudly (naming the function).
#[test]
fn generate_bindings_rejects_mut_dto_param_with_non_unit_return() {
    use crate::core::ir::{ApiSurface, FunctionDef, ParamDef};

    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![crate::core::ir::TypeDef {
            name: "Record".to_string(),
            rust_path: "test_lib::Record".to_string(),
            has_serde: true,
            fields: vec![FieldDef {
                name: "score".to_string(),
                ty: TypeRef::Primitive(PrimitiveType::U32),
                ..Default::default()
            }],
            ..Default::default()
        }],
        functions: vec![FunctionDef {
            name: "tag_and_count".to_string(),
            rust_path: "test_lib::tag_and_count".to_string(),
            params: vec![ParamDef {
                name: "record".to_string(),
                ty: TypeRef::Named("Record".to_string()),
                is_ref: true,
                is_mut: true,
                ..Default::default()
            }],
            return_type: TypeRef::Primitive(PrimitiveType::U32),
            ..Default::default()
        }],
        ..Default::default()
    };

    let error = Pyo3Backend
        .generate_bindings(&api, &python_config())
        .expect_err("a `&mut` DTO param plus a non-unit return must be rejected at generation time");
    let message = error.to_string();
    assert!(
        message.contains("tag_and_count"),
        "diagnostic must name the offending function:\n{message}"
    );
}

fn adapter_test_wrapper(containers: Vec<crate::core::ir::NewtypeContainer>) -> String {
    crate::core::ir::NewtypeWrapper::encode_explicit(&[crate::core::ir::NewtypeWrapperMetadata::transparent_string(
        "test_lib::SecretString",
        "from",
        "into_inner",
        containers,
    )])
}

fn adapter_test_map_param() -> crate::core::ir::ParamDef {
    use crate::core::ir::{NewtypeContainer, ParamDef};

    ParamDef {
        name: "value".to_string(),
        ty: TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
        is_ref: true,
        newtype_wrapper: Some(adapter_test_wrapper(vec![NewtypeContainer::MapKey])),
        ..ParamDef::default()
    }
}

fn long_promoted_wrapper_params() -> Vec<crate::core::ir::ParamDef> {
    use crate::core::ir::ParamDef;

    vec![
        ParamDef {
            name: "optional_argument_with_a_name_that_forces_multiline_rendering".to_string(),
            ty: TypeRef::String,
            optional: true,
            ..ParamDef::default()
        },
        ParamDef {
            name: "required_secret_map_after_the_optional_argument".to_string(),
            ..adapter_test_map_param()
        },
    ]
}

fn explicit_wrapper_adapter_api() -> crate::core::ir::ApiSurface {
    use crate::core::ir::{ApiSurface, MethodDef, ParamDef, ReceiverKind, TypeDef};

    ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Record".to_string(),
            rust_path: "test_lib::Record".to_string(),
            is_clone: true,
            methods: vec![
                MethodDef {
                    name: "promoted_static".to_string(),
                    params: vec![
                        ParamDef {
                            name: "optional".to_string(),
                            ty: TypeRef::String,
                            optional: true,
                            ..ParamDef::default()
                        },
                        ParamDef {
                            name: "required".to_string(),
                            ..adapter_test_map_param()
                        },
                    ],
                    return_type: TypeRef::Primitive(PrimitiveType::Bool),
                    is_static: true,
                    ..MethodDef::default()
                },
                MethodDef {
                    name: "long_promoted_static".to_string(),
                    params: long_promoted_wrapper_params(),
                    return_type: TypeRef::Primitive(PrimitiveType::Bool),
                    is_static: true,
                    ..MethodDef::default()
                },
                MethodDef {
                    name: "long_promoted_instance".to_string(),
                    params: long_promoted_wrapper_params(),
                    return_type: TypeRef::Primitive(PrimitiveType::Bool),
                    receiver: Some(ReceiverKind::Ref),
                    ..MethodDef::default()
                },
                MethodDef {
                    name: "async_fallible".to_string(),
                    params: vec![adapter_test_map_param()],
                    return_type: TypeRef::Primitive(PrimitiveType::Bool),
                    is_async: true,
                    error_type: Some("test_lib::Error".to_string()),
                    receiver: Some(ReceiverKind::Ref),
                    ..MethodDef::default()
                },
            ],
            ..Default::default()
        }],
        ..Default::default()
    }
}

#[test]
fn generated_methods_cover_explicit_wrapper_adapter_shapes() {
    let files = Pyo3Backend
        .generate_bindings(&explicit_wrapper_adapter_api(), &python_config())
        .unwrap();
    let content = &files[0].content;
    assert!(content.contains("test_lib::Record::promoted_static"), "{content}");
    assert!(
        content.contains("required.expect(\"'required' is required\")"),
        "{content}"
    );
    assert!(content.contains("future_into_py(py, async move"), "{content}");
    assert!(content.contains("PyRuntimeError"), "{content}");
    assert!(!content.contains("compile_error!"), "{content}");
}

fn emitted_method_signature<'a>(content: &'a str, method: &str) -> &'a str {
    let start = content
        .find(&format!("pub fn {method}"))
        .unwrap_or_else(|| panic!("missing emitted method {method}:\n{content}"));
    let tail = &content[start..];
    let end = tail
        .find(") ->")
        .unwrap_or_else(|| panic!("missing return type for {method}:\n{tail}"));
    &tail[..end]
}

#[test]
fn long_emitted_method_signatures_preserve_promoted_required_options() {
    let files = Pyo3Backend
        .generate_bindings(&explicit_wrapper_adapter_api(), &python_config())
        .unwrap();
    let content = &files[0].content;
    let required = "required_secret_map_after_the_optional_argument: Option<HashMap<String, String>>";
    let required_unwrap = "required_secret_map_after_the_optional_argument.expect(\"'required_secret_map_after_the_optional_argument' is required\")";

    for method in ["long_promoted_static", "long_promoted_instance"] {
        let signature = emitted_method_signature(content, method);
        assert!(signature.contains(required), "{method} lost promotion in:\n{signature}");
        assert!(signature.contains('\n'), "{method} must exercise multiline rendering");
    }
    assert_eq!(
        content.matches(required_unwrap).count(),
        2,
        "both emitted bodies must unwrap their promoted binding:\n{content}"
    );
}

#[test]
fn deprecated_function_warns_and_documents_the_note() {
    use crate::core::ir::{ApiSurface, DeprecationInfo, FunctionDef, VersionAnnotation};

    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        functions: vec![FunctionDef {
            name: "old_api".to_string(),
            rust_path: "test_lib::old_api".to_string(),
            doc: "Do the old thing.\n\nUse the new API instead.".to_string(),
            version: VersionAnnotation {
                deprecated: Some(DeprecationInfo {
                    since: Some("1.1.0".to_string()),
                    note: Some("use `new_api`".to_string()),
                }),
                ..Default::default()
            },
            ..Default::default()
        }],
        ..Default::default()
    };

    let files = Pyo3Backend.generate_public_api(&api, &python_config()).unwrap();
    let api_py = files
        .iter()
        .find(|file| file.path.ends_with("api.py"))
        .expect("api.py must be emitted");

    assert!(
        api_py.content.contains("import warnings as _alef_warnings\n"),
        "{}",
        api_py.content
    );
    assert!(
        api_py.content.contains(
            "_alef_warnings.warn(\"Deprecated since 1.1.0: use `new_api`\", DeprecationWarning, stacklevel=2)"
        ),
        "{}",
        api_py.content
    );
    assert!(
        api_py
            .content
            .contains("Deprecated: Deprecated since 1.1.0: use `new_api`"),
        "{}",
        api_py.content
    );
}

#[test]
fn non_deprecated_function_gets_no_python_deprecation_marker() {
    use crate::core::ir::{ApiSurface, FunctionDef};

    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        functions: vec![FunctionDef {
            name: "current_api".to_string(),
            rust_path: "test_lib::current_api".to_string(),
            doc: "Do the current thing.".to_string(),
            ..Default::default()
        }],
        ..Default::default()
    };

    let files = Pyo3Backend.generate_public_api(&api, &python_config()).unwrap();
    let api_py = files
        .iter()
        .find(|file| file.path.ends_with("api.py"))
        .expect("api.py must be emitted");

    assert!(!api_py.content.contains("import warnings"), "{}", api_py.content);
    assert!(!api_py.content.contains("_alef_warnings.warn"), "{}", api_py.content);
    assert!(!api_py.content.contains("Deprecated:"), "{}", api_py.content);
}

#[test]
fn deprecated_note_quotes_and_trailing_quote_are_escaped_in_the_docstring() {
    use crate::core::ir::{ApiSurface, DeprecationInfo, FunctionDef, VersionAnnotation};

    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        functions: vec![FunctionDef {
            name: "old_api".to_string(),
            rust_path: "test_lib::old_api".to_string(),
            doc: "Do the old thing.".to_string(),
            version: VersionAnnotation {
                deprecated: Some(DeprecationInfo {
                    since: None,
                    note: Some(r#"use "new" and """ then ""#.to_string()),
                }),
                ..Default::default()
            },
            ..Default::default()
        }],
        ..Default::default()
    };

    let files = Pyo3Backend.generate_public_api(&api, &python_config()).unwrap();
    let api_py = files
        .iter()
        .find(|file| file.path.ends_with("api.py"))
        .expect("api.py must be emitted");

    assert!(
        api_py
            .content
            .contains("Deprecated: use \\\"new\\\" and \\\"\\\"\\\" then \\\""),
        "quotes in the note must be escaped for the triple-quoted docstring:\n{}",
        api_py.content
    );
    assert!(
        api_py.content.contains(
            "_alef_warnings.warn(\"use \\\"new\\\" and \\\"\\\"\\\" then \\\"\", DeprecationWarning, stacklevel=2)"
        ),
        "the warning literal must use the same escaping:\n{}",
        api_py.content
    );
}

#[test]
fn warnings_parameter_does_not_shadow_the_aliased_module() {
    use crate::core::ir::{ApiSurface, DeprecationInfo, FunctionDef, ParamDef, TypeRef, VersionAnnotation};

    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        functions: vec![FunctionDef {
            name: "old_api".to_string(),
            rust_path: "test_lib::old_api".to_string(),
            params: vec![ParamDef {
                name: "warnings".to_string(),
                ty: TypeRef::String,
                ..Default::default()
            }],
            doc: "Do the old thing.".to_string(),
            version: VersionAnnotation {
                deprecated: Some(DeprecationInfo {
                    since: None,
                    note: Some("use new_api".to_string()),
                }),
                ..Default::default()
            },
            ..Default::default()
        }],
        ..Default::default()
    };

    let files = Pyo3Backend.generate_public_api(&api, &python_config()).unwrap();
    let api_py = files
        .iter()
        .find(|file| file.path.ends_with("api.py"))
        .expect("api.py must be emitted");

    assert!(
        api_py.content.contains("def old_api(warnings: str)"),
        "the parameter must keep its name:\n{}",
        api_py.content
    );
    assert!(
        api_py.content.contains("_alef_warnings.warn("),
        "the warning must call the aliased module:\n{}",
        api_py.content
    );
}

/// A non-opaque pyclass method whose core return is `Option<Cow<'_, str>>` must hand Python an
/// `Option<String>`: the binding emits `.map(|v| v.into_owned())`, and the `Cow` cannot cross a
/// `py.detach` closure, so the call keeps the GIL.
#[test]
fn optional_cow_method_return_is_owned_and_keeps_the_gil() {
    use crate::codegen::generators::gen_method;
    use crate::core::ir::{MethodDef, ReceiverKind, TypeDef, TypeRef};

    let method = MethodDef {
        name: "text".to_owned(),
        return_type: TypeRef::Optional(Box::new(TypeRef::String)),
        receiver: Some(ReceiverKind::Ref),
        returns_cow: true,
        ..MethodDef::default()
    };
    let typ = TypeDef {
        name: "Message".to_owned(),
        rust_path: "sample_core::Message".to_owned(),
        ..TypeDef::default()
    };
    let mapper = crate::backends::pyo3::type_map::Pyo3Mapper::new();
    let cfg = super::config::binding_config("sample_core", true);

    let output = gen_method(
        &method,
        &mapper,
        &cfg,
        &typ,
        false,
        &ahash::AHashSet::new(),
        &ahash::AHashSet::new(),
        &ahash::AHashMap::new(),
    );

    assert!(
        output.contains("core_self.text().map(|v| v.into_owned())"),
        "expected the optional Cow to be owned at the boundary:\n{output}"
    );
    assert!(
        !output.contains("py.detach"),
        "a Cow return must not be detached:\n{output}"
    );
}

/// `Result<Option<Cow<'_, str>>>` composes the error mapping with the ownership conversion:
/// the `?` runs first, then `.map(|v| v.into_owned())` on the unwrapped value.
#[test]
fn fallible_optional_cow_method_return_maps_error_then_owns() {
    use crate::codegen::generators::gen_method;
    use crate::core::ir::{MethodDef, ReceiverKind, TypeDef, TypeRef};

    let method = MethodDef {
        name: "text".to_owned(),
        return_type: TypeRef::Optional(Box::new(TypeRef::String)),
        error_type: Some("TextError".to_owned()),
        receiver: Some(ReceiverKind::Ref),
        returns_cow: true,
        ..MethodDef::default()
    };
    let typ = TypeDef {
        name: "Message".to_owned(),
        rust_path: "sample_core::Message".to_owned(),
        ..TypeDef::default()
    };
    let mapper = crate::backends::pyo3::type_map::Pyo3Mapper::new();
    let cfg = super::config::binding_config("sample_core", true);

    let output = gen_method(
        &method,
        &mapper,
        &cfg,
        &typ,
        false,
        &ahash::AHashSet::new(),
        &ahash::AHashSet::new(),
        &ahash::AHashMap::new(),
    );

    assert!(
        output.contains("let result = core_self.text().map_err("),
        "the `?` must run before the conversion:\n{output}"
    );
    assert!(
        output.contains("Ok(result.map(|v| v.into_owned()))"),
        "expected the owned conversion once the error is handled:\n{output}"
    );
}

/// PyO3 carries skipped fields in core-typed private storage and initializes that storage to
/// `None` in its kwargs constructor; the generated struct must stay parseable Rust.
#[test]
fn carried_skipped_field_uses_core_storage_in_pyo3_struct_and_constructor() {
    use crate::codegen::type_mapper::TypeMapper as _;

    let typ = crate::core::ir::TypeDef {
        name: "Settings".to_string(),
        rust_path: "sample_core::Settings".to_string(),
        is_clone: true,
        has_default: true,
        fields: vec![
            FieldDef {
                name: "label".to_string(),
                ty: TypeRef::String,
                ..Default::default()
            },
            FieldDef {
                name: "internal".to_string(),
                ty: TypeRef::Named("Internal".to_string()),
                optional: true,
                binding_excluded: true,
                binding_exclusion_reason: Some("alef(skip)".to_string()),
                carried_core_eligible: Some(true),
                core_field_wrapper_modeled: true,
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let cfg = super::config::binding_config("sample_core", true);
    let mapper = Pyo3Mapper::new();
    let generated = crate::codegen::generators::gen_struct(&typ, &mapper, &cfg);
    assert!(
        generated.contains("__alef_carried_internal: Option<Option<sample_core::Internal>>,"),
        "{generated}"
    );
    assert!(!generated.contains("pub __alef_carried_internal"), "{generated}");
    syn::parse_file(&generated).expect("PyO3 struct with carried field must parse");

    let constructor =
        crate::codegen::config_gen::gen_pyo3_kwargs_constructor(&typ, &|ty: &TypeRef| mapper.map_type(ty));
    assert!(
        constructor.contains("__alef_carried_internal: None"),
        "constructor must initialize private carry storage:\n{constructor}"
    );
}
