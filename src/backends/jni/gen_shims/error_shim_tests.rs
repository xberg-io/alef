#[cfg(test)]
mod error_shim_tests {
    use super::tests::{api_with_functions, btree_fixture_config};
    use super::*;

    /// `Env::throw_new` and `Env::throw` return `Err(JavaException)` when the exception was thrown,
    /// so a bare `.is_err()` check always took the `RuntimeException` fallback and the declared
    /// class never reached the caller.
    #[test]
    fn a_thrown_exception_is_not_mistaken_for_a_failed_throw() {
        let (api, config) = typed_error_api_and_config();
        let content = emit_lib_rs(&api, &config);
        assert!(
            content.contains("matches!(result, Ok(()) | Err(jni::errors::Error::JavaException))"),
            "a pending exception is the success case of a throw: {content}"
        );
        assert!(
            !content.contains(".is_err() {\n        let fallback"),
            "the fallback must not run after a successful throw: {content}"
        );
    }

    /// The call sites throw through the typed path, so the kind, the status and the retry delay
    /// reach the declared exception class.
    #[test]
    fn core_errors_are_thrown_with_kind_status_and_retry_delay() {
        let (api, config) = typed_error_api_and_config();
        let content = emit_lib_rs(&api, &config);
        assert!(
            content.contains("fn jni_error_parts_sample_error(e: &sample::SampleError) -> JniErrorParts"),
            "one parts reader per core error: {content}"
        );
        assert!(
            content.contains("sample::SampleError::RateLimited => Some(\"RateLimited\")"),
            "the kind of a unit variant is its name: {content}"
        );
        assert!(
            content.contains("sample::SampleError::Timeout { .. } => Some(\"Timeout\")"),
            "the kind of a struct variant is its name: {content}"
        );
        assert!(
            content.contains("match e.status_code() { 0 => -1, status => i32::from(status) }"),
            "a status of 0 means no HTTP status: {content}"
        );
        assert!(
            content.contains("e.retry_after().map_or(-1, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))"),
            "the retry delay travels as whole milliseconds: {content}"
        );
        assert!(
            content.contains("\"(Ljava/lang/String;Ljava/lang/String;IJILjava/lang/String;)V\""),
            "the exception is built through its (message, kind, status, retryAfterMs, isTransient, errorType) \
             constructor: {content}"
        );
        assert!(
            content.contains("is_transient: i32::from(e.is_transient()),"),
            "is_transient travels as 0 or 1: {content}"
        );
        assert!(
            content.contains("error_type: Some(e.error_type().to_string()),"),
            "error_type travels as text: {content}"
        );
        assert!(
            content.contains("throw_jni_error_from(env, &e);"),
            "call sites must throw the core error, not its message: {content}"
        );
        assert!(
            !content.contains("throw_jni_error(env, &e.to_string());"),
            "no call site may drop the typed error: {content}"
        );
    }

    /// A stream error arrives boxed, so the reader must look inside the box.
    #[test]
    fn boxed_stream_errors_are_read_through_the_box() {
        let (api, config) = typed_error_api_and_config();
        let content = emit_lib_rs(&api, &config);
        assert!(
            content.contains("boxed.and_then(|b| b.downcast_ref::<sample::SampleError>())"),
            "stream errors are Box<dyn Error>: {content}"
        );
    }

    pub(super) fn typed_error_api_and_config() -> (crate::core::ir::ApiSurface, crate::core::config::ResolvedCrateConfig)
    {
        use crate::core::config::NewAlefConfig;
        use crate::core::ir::{ErrorDef, ErrorVariant, MethodDef};
        let raw: NewAlefConfig = toml::from_str(
            r#"
[workspace]
languages = ["kotlin_android", "jni"]

[[crates]]
name = "demo"
sources = ["src/lib.rs"]

[crates.kotlin_android]
package = "dev.sample_crate"
namespace = "dev.sample_crate"
"#,
        )
        .unwrap();
        let config = raw.resolve().unwrap().remove(0);
        let method = |name: &str, return_type: TypeRef| MethodDef {
            name: name.to_string(),
            return_type,
            ..MethodDef::default()
        };
        let variant = |name: &str| ErrorVariant {
            name: name.to_string(),
            is_unit: true,
            ..ErrorVariant::default()
        };
        let error = ErrorDef {
            exception_base: None,
            name: "SampleError".to_string(),
            rust_path: "sample::SampleError".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                variant("RateLimited"),
                ErrorVariant {
                    name: "Timeout".to_string(),
                    fields: vec![crate::core::ir::FieldDef {
                        name: "after".to_string(),
                        ..Default::default()
                    }],
                    ..ErrorVariant::default()
                },
            ],
            doc: String::new(),
            methods: vec![
                method("status_code", TypeRef::Primitive(PrimitiveType::U16)),
                method("retry_after", TypeRef::Optional(Box::new(TypeRef::Duration))),
                method("is_transient", TypeRef::Primitive(PrimitiveType::Bool)),
                method("error_type", TypeRef::String),
            ],
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        };
        let function = crate::core::ir::FunctionDef {
            name: "ping".to_string(),
            error_type: Some("SampleError".to_string()),
            return_type: TypeRef::String,
            ..Default::default()
        };
        let api = crate::core::ir::ApiSurface {
            docs_only: Default::default(),
            unresolved_modules: Vec::new(),
            crate_name: "demo".into(),
            version: "0.1.0".into(),
            types: vec![],
            functions: vec![function],
            enums: vec![],
            errors: vec![error],
            excluded_type_paths: Default::default(),
            excluded_trait_names: ::std::collections::HashSet::new(),
            services: vec![],
            handler_contracts: vec![],
            unsupported_public_items: Vec::new(),
        };
        (api, config)
    }

    /// Build an `ApiSurface` whose single opaque client type carries `methods`,
    /// so `emit_lib_rs` routes them through `emit_method_shim` (the request-map
    /// multi-param path) rather than the per-param free-function path.
    fn api_with_client_methods(methods: Vec<crate::core::ir::MethodDef>) -> crate::core::ir::ApiSurface {
        let client = crate::core::ir::TypeDef {
            name: "Loader".into(),
            rust_path: "demo::Loader".into(),
            is_opaque: true,
            methods,
            ..Default::default()
        };
        crate::core::ir::ApiSurface {
            docs_only: Default::default(),
            unresolved_modules: Vec::new(),
            crate_name: "demo".into(),
            version: "0.1.0".into(),
            types: vec![client],
            functions: vec![],
            enums: vec![],
            errors: vec![],
            excluded_type_paths: Default::default(),
            excluded_trait_names: ::std::collections::HashSet::new(),
            services: vec![],
            handler_contracts: vec![],
            unsupported_public_items: Vec::new(),
        }
    }

    /// Multi-param method `parse_preset(path: &str, raw: &[u8])` is decoded from the
    /// request map. The `&[u8]` param must bind `let raw: Vec<u8>` (not the generic
    /// `serde_json::Value` catch-all) and be passed as `&raw` so `&Vec<u8>` derefs to
    /// `&[u8]` (E0308 otherwise: `expected &[u8], found &Value`).
    #[test]
    fn request_map_byte_slice_param_binds_vec_u8_not_json_value() {
        let method = crate::core::ir::MethodDef {
            name: "parse_preset".into(),
            params: vec![
                crate::core::ir::ParamDef {
                    name: "path".into(),
                    ty: TypeRef::String,
                    is_ref: true,
                    ..Default::default()
                },
                crate::core::ir::ParamDef {
                    name: "raw".into(),
                    ty: TypeRef::Bytes,
                    is_ref: true,
                    ..Default::default()
                },
            ],
            return_type: TypeRef::Named("Preset".into()),
            error_type: Some("LoadError".into()),
            receiver: Some(crate::core::ir::ReceiverKind::Ref),
            cfg: None,
            ..Default::default()
        };
        let content = emit_lib_rs(&api_with_client_methods(vec![method]), &btree_fixture_config());
        assert!(
            content.contains("let raw: Vec<u8> = match req_map.get(\"raw\")"),
            "request-map &[u8] param must bind Vec<u8>: {content}"
        );
        assert!(
            !content.contains("let raw: serde_json::Value"),
            "request-map &[u8] param must NOT bind serde_json::Value: {content}"
        );
        assert!(
            content.contains("client.parse_preset(&path, &raw)"),
            "call site must pass &path and &raw: {content}"
        );
    }

    /// Multi-param method `load_at(path: &Path, raw: &[u8])`: a `&Path` param in the
    /// request-map path must deserialize as `String` then convert to `PathBuf` (so
    /// `&path` derefs `&PathBuf` → `&Path`), never bind the `serde_json::Value`
    /// catch-all (E0277: `Value` does not impl `AsRef<Path>`).
    #[test]
    fn request_map_path_param_binds_pathbuf_not_json_value() {
        let method = crate::core::ir::MethodDef {
            name: "load_at".into(),
            params: vec![
                crate::core::ir::ParamDef {
                    name: "path".into(),
                    ty: TypeRef::Path,
                    is_ref: true,
                    ..Default::default()
                },
                crate::core::ir::ParamDef {
                    name: "raw".into(),
                    ty: TypeRef::Bytes,
                    is_ref: true,
                    ..Default::default()
                },
            ],
            return_type: TypeRef::Named("Preset".into()),
            error_type: Some("LoadError".into()),
            receiver: Some(crate::core::ir::ReceiverKind::Ref),
            cfg: None,
            ..Default::default()
        };
        let content = emit_lib_rs(&api_with_client_methods(vec![method]), &btree_fixture_config());
        assert!(
            content.contains("let path = std::path::PathBuf::from(path);"),
            "request-map &Path param must convert to PathBuf: {content}"
        );
        assert!(
            !content.contains("let path: serde_json::Value"),
            "request-map &Path param must NOT bind serde_json::Value: {content}"
        );
        assert!(
            content.contains("client.load_at(&path, &raw)"),
            "call site must pass &path and &raw: {content}"
        );
    }

    /// A client type listed in `[crates.kotlin_android].exclude_types` (or the shared
    /// `[crates.ffi].exclude_types`) must not have any JNI shims emitted. The
    /// kotlin_android binding backend already drops the Kotlin class via
    /// `effective_exclude_types`; without the matching filter here the JNI side emits
    /// orphan `#[no_mangle]` shims and re-exposes a type every other FFI-derived
    /// binding hides (e.g. the test-only client). The exclusion must be *targeted*:
    /// a sibling client that is not excluded keeps its shims.
    #[test]
    fn excluded_client_type_emits_no_shims_but_keeps_others() {
        use crate::core::config::NewAlefConfig;
        let raw: NewAlefConfig = toml::from_str(
            r#"
[workspace]
languages = ["kotlin_android", "jni"]

[[crates]]
name = "demo"
sources = ["src/lib.rs"]

[crates.kotlin_android]
package = "dev.sample_crate"
namespace = "dev.sample_crate"
exclude_types = ["Loader"]
"#,
        )
        .unwrap();
        let config = raw.resolve().unwrap().remove(0);
        let method = |name: &str| crate::core::ir::MethodDef {
            name: name.into(),
            params: vec![crate::core::ir::ParamDef {
                name: "path".into(),
                ty: TypeRef::String,
                is_ref: true,
                ..Default::default()
            }],
            return_type: TypeRef::String,
            error_type: Some("LoadError".into()),
            receiver: Some(crate::core::ir::ReceiverKind::Ref),
            cfg: None,
            ..Default::default()
        };
        let client = |name: &str, m: crate::core::ir::MethodDef| crate::core::ir::TypeDef {
            name: name.into(),
            rust_path: format!("demo::{name}"),
            is_opaque: true,
            methods: vec![m],
            ..Default::default()
        };
        let api = crate::core::ir::ApiSurface {
            docs_only: Default::default(),
            unresolved_modules: Vec::new(),
            crate_name: "demo".into(),
            version: "0.1.0".into(),
            types: vec![
                client("Loader", method("excluded_call")),
                client("Keeper", method("kept_call")),
            ],
            functions: vec![],
            enums: vec![],
            errors: vec![],
            excluded_type_paths: Default::default(),
            excluded_trait_names: ::std::collections::HashSet::new(),
            services: vec![],
            handler_contracts: vec![],
            unsupported_public_items: Vec::new(),
        };
        let content = emit_lib_rs(&api, &config);
        assert!(
            !content.contains("excluded_call"),
            "excluded client type must not emit method shims: {content}"
        );
        assert!(
            !content.contains("FreeLoader") && !content.contains("nativeFreeLoader"),
            "excluded client type must not emit a destructor shim: {content}"
        );
        assert!(
            content.contains("client.kept_call"),
            "a non-excluded sibling client must keep its shims: {content}"
        );
    }

    #[test]
    fn synchronous_function_body_is_panic_contained() {
        let function = crate::core::ir::FunctionDef {
            name: "normalize".into(),
            rust_path: "demo::normalize".into(),
            params: vec![crate::core::ir::ParamDef {
                name: "input".into(),
                ty: TypeRef::String,
                is_ref: true,
                ..Default::default()
            }],
            return_type: TypeRef::String,
            ..Default::default()
        };
        let content = emit_lib_rs(&api_with_functions(vec![function]), &btree_fixture_config());
        syn::parse_file(&content).expect("generated JNI crate must parse as Rust");
        let function_body = content
            .split("Java_dev_sample_1crate_DemoBridge_nativeNormalize")
            .nth(1)
            .expect("nativeNormalize shim");

        assert!(function_body.contains("run_or_throw(env, |env|"), "{function_body}");
        let boundary = function_body.find("run_or_throw(env, |env|").expect("panic boundary");
        let core_call = function_body.find("core_crate::normalize").expect("core call");
        assert!(
            boundary < core_call,
            "panic boundary must precede the core call: {function_body}"
        );
    }

    #[test]
    fn capsule_language_returns_raw_grammar_pointer_without_box_destructor() {
        let config = capsule_fixture_config();
        let function = crate::core::ir::FunctionDef {
            name: "language_sample".into(),
            rust_path: "sample::language_sample".into(),
            return_type: TypeRef::Named("Language".into()),
            ..Default::default()
        };
        let mut api = api_with_functions(vec![function]);
        api.types.push(crate::core::ir::TypeDef {
            name: "Language".into(),
            is_opaque: true,
            ..Default::default()
        });

        let content = emit_lib_rs(&api, &config);

        assert!(
            content.contains("v.into_raw() as jlong"),
            "capsule return must mirror the C FFI raw-pointer transfer: {content}"
        );
        assert!(
            !content.contains("Box::into_raw(Box::new(v))"),
            "capsule must not box Language: {content}"
        );
        assert!(
            !content.contains("nativeFreeLanguage"),
            "host runtime owns the raw language pointer: {content}"
        );
        syn::parse_file(&content).expect("generated JNI crate parses");
    }

    fn capsule_fixture_config() -> crate::core::config::ResolvedCrateConfig {
        let raw: crate::core::config::NewAlefConfig = toml::from_str(
            r#"
[workspace]
languages = ["kotlin_android", "jni", "ffi"]
[[crates]]
name = "sample"
sources = ["src/lib.rs"]
[crates.kotlin_android]
package = "dev.sample"
[crates.kotlin_android.capsule_types.Language]
host_type = "dev.runtime.Language"
construct_expr = "dev.runtime.Language({ptr})"
[crates.ffi.capsule_types.Language]
into_raw_type = "tree_sitter::ffi::TSLanguage"
c_return_type = "TSLanguage"
"#,
        )
        .expect("valid config");
        raw.resolve().expect("resolved config").remove(0)
    }

    #[test]
    fn capsule_client_methods_return_raw_grammar_pointers_without_boxes() {
        let api = crate::core::ir::ApiSurface {
            types: vec![
                crate::core::ir::TypeDef {
                    name: "LanguageRegistry".into(),
                    is_opaque: true,
                    methods: vec![
                        capsule_method("get_language", TypeRef::Named("Language".into()), true),
                        capsule_method(
                            "find_language",
                            TypeRef::Optional(Box::new(TypeRef::Named("Language".into()))),
                            false,
                        ),
                    ],
                    ..Default::default()
                },
                crate::core::ir::TypeDef {
                    name: "Language".into(),
                    is_opaque: true,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let content = emit_lib_rs(&api, &capsule_fixture_config());

        assert!(
            content.contains("v.into_raw() as jlong"),
            "direct method capsule must return its raw grammar pointer: {content}"
        );
        assert!(
            content.contains("Some(inner) => inner.into_raw() as jlong"),
            "optional method capsule must map Some to the raw grammar pointer: {content}"
        );
        assert!(
            !content.contains("Box::into_raw(Box::new(v))"),
            "capsule must not box Language: {content}"
        );
        syn::parse_file(&content).expect("generated JNI crate parses");
    }

    #[test]
    fn capsule_client_methods_own_borrowed_and_cow_values_before_raw_transfer() {
        let mut borrowed = capsule_method("borrowed_language", TypeRef::Named("Language".into()), true);
        borrowed.returns_ref = true;
        let mut optional_borrowed = capsule_method(
            "optional_borrowed_language",
            TypeRef::Optional(Box::new(TypeRef::Named("Language".into()))),
            false,
        );
        optional_borrowed.returns_ref = true;
        let mut cow = capsule_method("cow_language", TypeRef::Named("Language".into()), false);
        cow.returns_ref = true;
        cow.returns_cow = true;
        let mut optional_cow = capsule_method(
            "optional_cow_language",
            TypeRef::Optional(Box::new(TypeRef::Named("Language".into()))),
            false,
        );
        optional_cow.returns_ref = true;
        optional_cow.returns_cow = true;
        let content = emit_lib_rs(
            &api_with_client_methods(vec![borrowed, optional_borrowed, cow, optional_cow]),
            &capsule_fixture_config(),
        );

        assert!(
            content.contains("v.clone().into_raw() as jlong"),
            "borrowed capsule must be cloned before ownership transfer: {content}"
        );
        assert!(
            content.contains("Some(inner) => inner.clone().into_raw() as jlong"),
            "optional borrowed capsule must clone Some before ownership transfer: {content}"
        );
        assert!(
            content.contains("v.into_owned().into_raw() as jlong"),
            "Cow capsule must become owned before ownership transfer: {content}"
        );
        assert!(
            content.contains("Some(inner) => inner.into_owned().into_raw() as jlong"),
            "optional Cow capsule must own Some before ownership transfer: {content}"
        );
        syn::parse_file(&content).expect("generated JNI crate parses");
    }

    /// `into_raw()` already yields `*const {into_raw_type}`, so an intermediate `as *const T`
    /// is a same-type cast that fails a consumer's `clippy::unnecessary_cast` under `-D warnings`.
    /// The `as jlong` stays: any pointer casts to an integer, so it remains correct for a capsule
    /// whose `into_raw()` returns some other pointer type. ~keep
    #[test]
    fn capsule_returns_transfer_the_pointer_without_a_redundant_cast() {
        let plain = capsule_method("plain_language", TypeRef::Named("Language".into()), true);
        let optional_plain = capsule_method(
            "optional_plain_language",
            TypeRef::Optional(Box::new(TypeRef::Named("Language".into()))),
            false,
        );
        let mut borrowed = capsule_method("borrowed_language", TypeRef::Named("Language".into()), true);
        borrowed.returns_ref = true;
        let mut optional_borrowed = capsule_method(
            "optional_borrowed_language",
            TypeRef::Optional(Box::new(TypeRef::Named("Language".into()))),
            false,
        );
        optional_borrowed.returns_ref = true;
        let mut cow = capsule_method("cow_language", TypeRef::Named("Language".into()), false);
        cow.returns_ref = true;
        cow.returns_cow = true;
        let mut optional_cow = capsule_method(
            "optional_cow_language",
            TypeRef::Optional(Box::new(TypeRef::Named("Language".into()))),
            false,
        );
        optional_cow.returns_ref = true;
        optional_cow.returns_cow = true;

        let content = emit_lib_rs(
            &api_with_client_methods(vec![
                plain,
                optional_plain,
                borrowed,
                optional_borrowed,
                cow,
                optional_cow,
            ]),
            &capsule_fixture_config(),
        );

        let transfers: Vec<&str> = content
            .lines()
            .filter(|line| line.contains(".into_raw()") && line.contains("as jlong"))
            .collect();
        assert_eq!(
            transfers.len(),
            6,
            "every capsule variant must emit exactly one raw-pointer transfer: {content}"
        );
        for transfer in transfers {
            assert!(
                !transfer.contains("as *const"),
                "capsule transfer must not cast the pointer to its own type before `as jlong`: {transfer}"
            );
        }
        syn::parse_file(&content).expect("generated JNI crate parses");
    }

    fn capsule_method(name: &str, return_type: TypeRef, fallible: bool) -> crate::core::ir::MethodDef {
        crate::core::ir::MethodDef {
            name: name.into(),
            return_type,
            error_type: fallible.then(|| "LanguageError".into()),
            ..Default::default()
        }
    }

    #[test]
    fn opaque_receiver_is_rejected_before_reference_construction() {
        let method = crate::core::ir::MethodDef {
            name: "status".into(),
            return_type: TypeRef::String,
            receiver: Some(crate::core::ir::ReceiverKind::Ref),
            cfg: None,
            ..Default::default()
        };
        let content = emit_lib_rs(&api_with_client_methods(vec![method]), &btree_fixture_config());
        syn::parse_file(&content).expect("generated JNI crate must parse as Rust");
        let method_body = content
            .split("nativeLoaderStatus")
            .nth(1)
            .expect("nativeLoaderStatus shim");
        let zero_check = method_body.find("if handle == 0").expect("zero-handle check");
        let reference = method_body.find("&*(handle as *const").expect("receiver reference");

        assert!(method_body.contains("run_or_throw(env, |env|"), "{method_body}");
        assert!(
            zero_check < reference,
            "zero check must precede reference construction: {method_body}"
        );
    }

    fn config_with_trait_bridge(trait_name: &str) -> crate::core::config::ResolvedCrateConfig {
        use crate::core::config::NewAlefConfig;
        let source = format!(
            r#"
[workspace]
languages = ["kotlin_android", "jni"]

[[crates]]
name = "demo"
sources = ["src/lib.rs"]

[crates.kotlin_android]
package = "dev.sample_crate"
namespace = "dev.sample_crate"

[[crates.trait_bridges]]
trait_name = "{trait_name}"
register_fn = "register_backend"
"#
        );
        let raw: NewAlefConfig = toml::from_str(&source).unwrap();
        raw.resolve().unwrap().remove(0)
    }

    fn api_with_types(types: Vec<crate::core::ir::TypeDef>) -> crate::core::ir::ApiSurface {
        crate::core::ir::ApiSurface {
            docs_only: Default::default(),
            unresolved_modules: Vec::new(),
            crate_name: "demo".into(),
            version: "0.1.0".into(),
            types,
            functions: vec![],
            enums: vec![],
            errors: vec![],
            excluded_type_paths: Default::default(),
            excluded_trait_names: ::std::collections::HashSet::new(),
            services: vec![],
            handler_contracts: vec![],
            unsupported_public_items: Vec::new(),
        }
    }

    /// Regression pin for the trait-registration no-op shim: when `register_fn` is
    /// configured but the trait cannot be resolved in the API surface (or resolves
    /// with no own methods), generation must fail loudly rather than emit a
    /// `nativeRegister*` shim that accepts the JNI call and silently never invokes
    /// `register_fn`. No shim text is produced because the call never returns a value.
    #[test]
    #[should_panic(expected = "cannot bridge it")]
    fn jni_trait_register_shim_panics_when_trait_not_resolvable() {
        let config = config_with_trait_bridge("OcrBackend");
        let api = api_with_types(vec![]);
        emit_lib_rs(&api, &config);
    }

    /// Sibling positive control: when the configured trait IS resolvable with a
    /// non-empty method set, generation succeeds and routes through the real
    /// `gen_plugin_trait_bridge` generator, which actually calls `register_fn`.
    #[test]
    fn jni_trait_register_shim_uses_real_bridge_when_trait_resolvable() {
        let method = crate::core::ir::MethodDef {
            name: "process".into(),
            params: vec![],
            return_type: TypeRef::Unit,
            receiver: Some(crate::core::ir::ReceiverKind::Ref),
            cfg: None,
            ..Default::default()
        };
        let trait_def = crate::core::ir::TypeDef {
            name: "OcrBackend".into(),
            rust_path: "demo::OcrBackend".into(),
            is_trait: true,
            methods: vec![method],
            ..Default::default()
        };
        let config = config_with_trait_bridge("OcrBackend");
        let api = api_with_types(vec![trait_def]);

        let content = emit_lib_rs(&api, &config);

        assert!(
            content.contains("nativeRegisterOcrBackend"),
            "expected a real nativeRegister shim symbol: {content}"
        );
        assert!(
            content.contains("core_crate::register_backend(backend"),
            "expected the real bridge to actually call register_fn: {content}"
        );
    }

    /// Every sync method (the plugin lifecycle hooks included) routes through `__alef_dispatch`,
    /// which must attach the JVM off the async worker rather than on it.
    #[test]
    fn jni_sync_trait_dispatch_attaches_off_the_async_worker() {
        let method = crate::core::ir::MethodDef {
            name: "process".into(),
            params: vec![],
            return_type: TypeRef::Unit,
            receiver: Some(crate::core::ir::ReceiverKind::Ref),
            ..Default::default()
        };
        let trait_def = crate::core::ir::TypeDef {
            name: "OcrBackend".into(),
            rust_path: "demo::OcrBackend".into(),
            is_trait: true,
            methods: vec![method],
            ..Default::default()
        };
        let config = config_with_trait_bridge("OcrBackend");
        let api = api_with_types(vec![trait_def]);

        let content = emit_lib_rs(&api, &config);

        assert!(
            content.contains("fn alef_run_off_worker<F, R>"),
            "a trait-bridge crate must emit the shared off-worker helper: {content}"
        );
        assert!(
            content.contains("crate::alef_run_off_worker(||"),
            "sync dispatch must attach the JVM through the helper: {content}"
        );
        assert!(
            content.contains(
                "fn __alef_dispatch(&self, method: &str, args_json: &str) -> std::result::Result<String, String> {\n        crate::alef_run_off_worker(|| {"
            ),
            "the dispatch helper must wrap the attach itself: {content}"
        );
    }

    /// A suspend trait method must await the blocking dispatch helper. Calling `__alef_dispatch`
    /// from the generated async fn would attach the JVM and run the host callback on an async
    /// worker, parking that worker for the whole call (#1052).
    #[test]
    fn jni_async_trait_dispatch_runs_the_host_call_on_the_blocking_pool() {
        let method = MethodDef {
            name: "process_image".into(),
            params: vec![ParamDef {
                name: "image_bytes".into(),
                ty: TypeRef::Bytes,
                is_ref: true,
                ..Default::default()
            }],
            return_type: TypeRef::String,
            is_async: true,
            receiver: Some(crate::core::ir::ReceiverKind::Ref),
            error_type: Some("Error".into()),
            ..Default::default()
        };
        let trait_def = TypeDef {
            name: "OcrBackend".into(),
            rust_path: "demo::OcrBackend".into(),
            is_trait: true,
            methods: vec![method],
            ..Default::default()
        };
        let config = config_with_trait_bridge("OcrBackend");
        let api = api_with_types(vec![trait_def]);

        let content = emit_lib_rs(&api, &config);

        assert!(
            content.contains("self.__alef_dispatch_async(\"process_image\", &args_json).await"),
            "an async trait method must await the blocking dispatch helper: {content}"
        );
        assert!(
            !content.contains("self.__alef_dispatch(\"process_image\", &args_json)"),
            "an async trait method must not call the sync dispatch helper: {content}"
        );

        let helper = {
            let start = content
                .find("async fn __alef_dispatch_async")
                .unwrap_or_else(|| panic!("bridge must define the async dispatch helper:\n{content}"));
            let rest = &content[start..];
            let end = rest.find("fn __alef_dispatch(").unwrap_or(rest.len());
            &rest[..end]
        };
        let spawn = helper
            .find("tokio::task::spawn_blocking(move ||")
            .unwrap_or_else(|| panic!("async dispatch must run on the blocking pool:\n{helper}"));
        let attach = helper
            .find("jvm.attach_current_thread(|env|")
            .unwrap_or_else(|| panic!("the JVM must be attached inside the blocking closure:\n{helper}"));
        assert!(
            attach > spawn,
            "the JVM attach must sit inside the spawn_blocking closure:\n{helper}"
        );
        assert!(
            helper.contains("jni_dispatch_json(env, &obj, &method_name, &args_json)"),
            "the host dispatch must run under the blocking thread's attach guard:\n{helper}"
        );
    }

    #[test]
    fn jni_trait_bridge_preserves_host_exceptions_through_core_errors() {
        let mut config = config_with_trait_bridge("OcrBackend");
        let mut bridge = config
            .trait_bridges_for(Language::KotlinAndroid)
            .next()
            .unwrap()
            .clone();
        bridge.unregister_fn = Some("unregister_backend".into());
        bridge.clear_fn = Some("clear_backends".into());
        config.replace_trait_bridges(vec![bridge]);
        config.error_constructor = Some("demo::Error::new({msg}, {source})".to_owned());
        let api = api_with_types(vec![TypeDef {
            name: "OcrBackend".into(),
            rust_path: "demo::OcrBackend".into(),
            is_trait: true,
            methods: vec![MethodDef {
                name: "process".into(),
                receiver: Some(crate::core::ir::ReceiverKind::Ref),
                error_type: Some("Error".into()),
                ..Default::default()
            }],
            ..Default::default()
        }]);
        let content = emit_lib_rs(&api, &config);
        assert!(content.contains("env.exception_occurred()"), "{content}");
        assert!(
            content.contains("let __alef_error_source = e.into_host_source();"),
            "{content}"
        );
        assert!(
            content.contains("demo::Error::new(__alef_error_message, __alef_error_source)"),
            "{content}"
        );
        assert!(content.contains("env.throw(&exception.0)"), "{content}");
        assert_eq!(content.matches("if throw_jni_host_exception(env, &e)").count(), 3);
        assert!(!content.contains("{source}"), "{content}");
    }

    #[test]
    fn opted_in_desktop_jni_uses_kotlin_trait_bridge_projection() {
        let mut config =
            config_with_trait_bridge("Worker").with_kotlin_ffi_style(crate::core::config::KotlinFfiStyle::Jni);
        let mut bridge = config
            .trait_bridges_for(Language::KotlinAndroid)
            .next()
            .unwrap()
            .clone();
        bridge.exclude_languages = vec!["kotlin_android".into()];
        config.replace_trait_bridges(vec![bridge]);
        config.languages = vec![Language::Kotlin, Language::Jni];
        config.error_constructor = Some("demo::Error::new({msg}, {source})".into());
        assert_eq!(
            jni_trait_bridges(&config)
                .map(|b| b.trait_name.as_str())
                .collect::<Vec<_>>(),
            ["Worker"]
        );
        config.error_constructor = None;
        assert_eq!(jni_trait_bridges(&config).count(), 0);
    }

    #[test]
    fn jni_recognizes_a_fully_qualified_boxed_dynamic_error() {
        let mut config = config_with_trait_bridge("Worker");
        config.error_type = Some("std::boxed::Box<dyn std::error::Error + Send + Sync>".into());
        assert!(jni_source_error_paths(&config, "demo", &[]).is_empty());
    }

    #[test]
    fn jni_shim_borrows_tree_without_deserializing_it() {
        let method = MethodDef {
            name: "parse_incremental".into(),
            params: vec![
                ParamDef {
                    name: "source".into(),
                    ty: TypeRef::String,
                    is_ref: true,
                    ..Default::default()
                },
                ParamDef {
                    name: "old_tree".into(),
                    ty: TypeRef::Named("Tree".into()),
                    is_ref: true,
                    ..Default::default()
                },
            ],
            return_type: TypeRef::Optional(Box::new(TypeRef::Named("Tree".into()))),
            ..Default::default()
        };
        let mut out = String::new();
        emit_method_shim(
            &mut out,
            "Java_sample_Bridge_nativeParse",
            &method,
            &MethodShimReceiver {
                type_name: "Parser",
                receiver_is_mut: true,
                receiver_owned: false,
            },
            &std::collections::HashSet::from(["Tree"]),
            &Default::default(),
        );
        assert!(out.contains("alef_borrowed_handle_1: jlong"), "{out}");
        assert!(out.contains("if alef_borrowed_handle_1 == 0"), "{out}");
        assert!(
            out.contains("client.parse_incremental(&source, alef_borrowed_handle_1)"),
            "{out}"
        );
        assert!(!out.contains("req_map.get(\"old_tree\")"), "{out}");
    }

    /// GH#1424: no code can create a handle for an excluded type, so neither side declares its
    /// destructor, however the type would otherwise be reached.
    #[test]
    fn an_excluded_type_gets_no_destructor_in_the_jni_crate_or_the_kotlin_bridge() {
        use crate::core::backend::Backend;
        use crate::core::config::NewAlefConfig;
        use crate::core::ir::{ApiSurface, FunctionDef, MethodDef, ReceiverKind, TypeDef};

        let raw: NewAlefConfig = toml::from_str(
            r#"
[workspace]
languages = ["kotlin_android", "jni"]

[[crates]]
name = "demo"
sources = ["src/lib.rs"]

[crates.kotlin_android]
package = "dev.sample_crate"
namespace = "dev.sample_crate"
exclude_types = ["App", "RouteConfig", "RouteBuilder"]
"#,
        )
        .unwrap();
        let config = raw.resolve().unwrap().remove(0);
        let opaque = |name: &str, methods: Vec<MethodDef>| TypeDef {
            name: name.into(),
            rust_path: format!("demo::{name}"),
            is_opaque: true,
            methods,
            ..Default::default()
        };
        let returns = |name: &str, ty: &str| MethodDef {
            name: name.into(),
            return_type: TypeRef::Named(ty.into()),
            receiver: Some(ReceiverKind::Ref),
            ..Default::default()
        };
        let function = |name: &str, ty: &str| FunctionDef {
            name: name.into(),
            rust_path: format!("demo::{name}"),
            return_type: TypeRef::Named(ty.into()),
            ..Default::default()
        };
        let api = ApiSurface {
            crate_name: "demo".into(),
            types: vec![
                // Excluded, with and without instance methods.
                opaque("App", vec![returns("routes", "RouteConfig")]),
                opaque("RouteConfig", vec![]),
                opaque("RouteBuilder", vec![]),
                opaque("Client", vec![returns("kept", "Kept")]),
                opaque("Kept", vec![]),
            ],
            functions: vec![
                function("app", "App"),
                function("route_config", "RouteConfig"),
                function("route_builder", "RouteBuilder"),
            ],
            ..ApiSurface::default()
        };

        let rust = emit_lib_rs(&api, &config);
        let kotlin: String = crate::backends::kotlin_android::KotlinAndroidBackend
            .generate_bindings(&api, &config)
            .expect("kotlin_android bindings generate")
            .into_iter()
            .map(|file| file.content)
            .collect();

        for output in [&rust, &kotlin] {
            assert!(output.contains("nativeFreeKept"), "{output}");
            for excluded in ["nativeFreeApp", "nativeFreeRouteConfig", "nativeFreeRouteBuilder"] {
                assert!(!output.contains(excluded), "{excluded}: {output}");
            }
        }
    }

    /// GH#1424: the desktop bridge builds from a surface of its own, so every external it declares
    /// must still have an export in the JNI crate.
    #[test]
    fn the_desktop_jni_bridge_declares_nothing_an_exclusion_removed_from_the_jni_crate() {
        use crate::core::backend::Backend;
        use crate::core::config::NewAlefConfig;
        use crate::core::ir::{ApiSurface, MethodDef, ReceiverKind, TypeDef};

        let raw: NewAlefConfig = toml::from_str(
            r#"
[workspace]
languages = ["kotlin", "kotlin_android", "jni", "ffi"]

[[crates]]
name = "demo"
sources = ["src/lib.rs"]

[crates.kotlin]
ffi_style = "jni"
package = "dev.sample_crate"

[crates.ffi]
exclude_types = ["RouteBuilder"]

[workspace.client_constructors.Session]
body = "{source_path}::new()"
"#,
        )
        .unwrap();
        let config = raw.resolve().unwrap().remove(0);
        let opaque = |name: &str, methods: Vec<MethodDef>| TypeDef {
            name: name.into(),
            rust_path: format!("demo::{name}"),
            is_opaque: true,
            methods,
            ..Default::default()
        };
        let returns = |name: &str, ty: &str| MethodDef {
            name: name.into(),
            return_type: TypeRef::Named(ty.into()),
            receiver: Some(ReceiverKind::Ref),
            ..Default::default()
        };
        let api = ApiSurface {
            crate_name: "demo".into(),
            types: vec![
                opaque(
                    "Client",
                    vec![returns("builder", "RouteBuilder"), returns("kept", "Kept")],
                ),
                opaque("RouteBuilder", vec![]),
                opaque("Kept", vec![]),
                // Not a client type once the exclusion removes its only method, yet constructible. ~keep
                opaque("Session", vec![returns("route", "RouteBuilder")]),
            ],
            ..ApiSurface::default()
        };

        let rust = emit_lib_rs(&api, &config);
        let kotlin: String = crate::backends::kotlin::KotlinBackend
            .generate_bindings(&api, &config)
            .expect("kotlin bindings generate")
            .into_iter()
            .map(|file| file.content)
            .collect();

        let declared: Vec<&str> = kotlin
            .split("external fun ")
            .skip(1)
            .filter_map(|rest| rest.split('(').next())
            .collect();
        for name in ["nativeFreeKept", "nativeNewSession", "nativeFreeSession"] {
            assert!(declared.contains(&name), "{name}: {kotlin}");
            assert_eq!(rust.matches(&format!("_{name}(")).count(), 1, "{name}:\n{rust}");
        }
        for name in declared {
            assert!(rust.contains(&format!("_{name}(")), "{name} has no export:\n{rust}");
        }
        assert!(!kotlin.contains("RouteBuilder"), "{kotlin}");
        assert!(!rust.contains("RouteBuilder("), "{rust}");
    }
}
