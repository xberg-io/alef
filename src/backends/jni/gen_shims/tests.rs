#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jni_return_type_unit() {
        assert_eq!(jni_return_type(&TypeRef::Unit), "()");
    }

    #[test]
    fn jni_return_type_i64() {
        assert_eq!(jni_return_type(&TypeRef::Primitive(PrimitiveType::I64)), "jlong");
    }

    #[test]
    fn jni_return_type_string() {
        assert_eq!(jni_return_type(&TypeRef::String), "jstring");
    }

    #[test]
    fn jni_return_type_vec_u8() {
        assert_eq!(
            jni_return_type(&TypeRef::Vec(Box::new(TypeRef::Primitive(PrimitiveType::U8)))),
            "jbyteArray"
        );
    }

    #[test]
    fn resolved_core_path_uses_real_module_path_for_non_root_type() {
        let type_paths =
            std::collections::HashMap::from([("Input".to_string(), "sample_crate::deep::write::Input".to_string())]);
        let paths = CoreTypePaths {
            crate_prefix: "sample_crate",
            type_paths: &type_paths,
        };
        assert_eq!(
            type_ref_to_core_path_resolved(&TypeRef::Named("Input".to_string()), false, &paths),
            "core_crate::deep::write::Input"
        );
        assert_eq!(
            type_ref_to_core_path_resolved(
                &TypeRef::Vec(Box::new(TypeRef::Named("Unknown".to_string()))),
                false,
                &paths
            ),
            "Vec<core_crate::Unknown>"
        );
    }

    #[test]
    fn type_ref_to_core_path_uses_btree_for_btree_map() {
        let map = TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String));
        assert_eq!(
            type_ref_to_core_path_with_btree(&map, "core_crate", true),
            "std::collections::BTreeMap<String, String>"
        );
        assert_eq!(
            type_ref_to_core_path_with_btree(&map, "core_crate", false),
            "std::collections::HashMap<String, String>"
        );
    }

    #[test]
    fn bytes_call_arg_optional_ref_uses_as_deref() {
        assert_eq!(
            bytes_call_arg("document_bytes", true, true),
            "document_bytes.as_deref()"
        );
        assert_eq!(bytes_call_arg("document_bytes", true, false), "document_bytes");
        assert_eq!(bytes_call_arg("document_bytes", false, true), "&document_bytes");
        assert_eq!(bytes_call_arg("document_bytes", false, false), "document_bytes");
    }

    pub(super) fn btree_fixture_config() -> crate::core::config::ResolvedCrateConfig {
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
"#,
        )
        .unwrap();
        raw.resolve().unwrap().remove(0)
    }

    pub(super) fn api_with_functions(functions: Vec<crate::core::ir::FunctionDef>) -> crate::core::ir::ApiSurface {
        crate::core::ir::ApiSurface {
            docs_only: Default::default(),
            unresolved_modules: Vec::new(),
            crate_name: "demo".into(),
            version: "0.1.0".into(),
            types: vec![],
            functions,
            enums: vec![],
            errors: vec![],
            excluded_type_paths: Default::default(),
            excluded_trait_names: ::std::collections::HashSet::new(),
            services: vec![],
            handler_contracts: vec![],
            unsupported_public_items: Vec::new(),
        }
    }

    /// `analyze_document(..., document_bytes: Option<&[u8]>)` must pass
    /// `document_bytes.as_deref()` (Option<Vec<u8>> -> Option<&[u8]>), not the owned
    /// `Option<Vec<u8>>` which fails with E0308.
    #[test]
    fn optional_byte_slice_param_uses_as_deref_at_call_site() {
        let func = crate::core::ir::FunctionDef {
            name: "analyze_document".into(),
            rust_path: "demo::analyze_document".into(),
            params: vec![crate::core::ir::ParamDef {
                name: "document_bytes".into(),
                ty: TypeRef::Bytes,
                optional: true,
                is_ref: true,
                ..Default::default()
            }],
            return_type: TypeRef::String,
            error_type: Some("DemoError".into()),
            ..Default::default()
        };
        let content = emit_lib_rs(&api_with_functions(vec![func]), &btree_fixture_config());
        assert!(
            content.contains("document_bytes.as_deref()"),
            "optional &[u8] param must be passed via .as_deref(): {content}"
        );
        assert!(
            content.contains("core_crate::analyze_document(document_bytes.as_deref())"),
            "call site must pass document_bytes.as_deref(): {content}"
        );
    }

    /// `resolve(..., context: &BTreeMap<String, String>)` must deserialize into a
    /// `BTreeMap` (not `HashMap`) so the `&context` argument matches the core's
    /// `&BTreeMap<String, String>` slot (E0308 otherwise).
    #[test]
    fn btree_map_param_deserializes_into_btreemap() {
        let func = crate::core::ir::FunctionDef {
            name: "resolve".into(),
            rust_path: "demo::resolve".into(),
            params: vec![crate::core::ir::ParamDef {
                name: "context".into(),
                ty: TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
                optional: false,
                is_ref: true,
                map_is_btree: true,
                ..Default::default()
            }],
            return_type: TypeRef::String,
            error_type: Some("DemoError".into()),
            ..Default::default()
        };
        let content = emit_lib_rs(&api_with_functions(vec![func]), &btree_fixture_config());
        assert!(
            content.contains("let context: std::collections::BTreeMap<String, String>"),
            "BTreeMap param must deserialize into BTreeMap: {content}"
        );
        assert!(
            !content.contains("let context: std::collections::HashMap<String, String>"),
            "BTreeMap param must NOT deserialize into HashMap: {content}"
        );
        assert!(
            content.contains("core_crate::resolve(&context)"),
            "call site must pass &context: {content}"
        );
    }

    /// A free function resolved into a *sibling* workspace crate (rust_path
    /// `<sibling_crate>::<fn>`, where the sibling crate is not the umbrella crate)
    /// must be reached through the umbrella facade by item path
    /// (`core_crate::<fn>`), mirroring how opaque types are referenced. Prefixing
    /// the origin crate — `core_crate::<sibling_crate>::<fn>` — does not resolve
    /// (E0433: cannot find `<sibling_crate>` in `core_crate`).
    #[test]
    fn sibling_crate_function_is_reached_through_umbrella_facade() {
        let func = crate::core::ir::FunctionDef {
            name: "schema_query_only".into(),
            rust_path: "demo_graphql::schema_query_only".into(),
            params: vec![],
            return_type: TypeRef::String,
            error_type: None,
            ..Default::default()
        };
        let content = emit_lib_rs(&api_with_functions(vec![func]), &btree_fixture_config());
        assert!(
            content.contains("core_crate::schema_query_only("),
            "sibling-crate fn must be called as core_crate::schema_query_only(): {content}"
        );
        assert!(
            !content.contains("core_crate::demo_graphql::"),
            "sibling-crate fn must NOT be prefixed with the origin crate: {content}"
        );
    }

    #[test]
    fn disabled_feature_uses_available_fallback_without_referencing_gated_module() {
        let gated = crate::core::ir::FunctionDef {
            name: "decode_sample".into(),
            rust_path: "demo::decoder::decode_sample".into(),
            return_type: TypeRef::String,
            cfg: Some("feature = \"decoder\"".into()),
            ..Default::default()
        };
        let fallback = crate::core::ir::FunctionDef {
            name: "decode_sample".into(),
            rust_path: "demo::decode_sample".into(),
            return_type: TypeRef::String,
            cfg: Some("all(feature = \"mobile\", not(feature = \"decoder\"))".into()),
            ..Default::default()
        };
        let gated_only = crate::core::ir::FunctionDef {
            name: "decoder_details".into(),
            rust_path: "demo::decoder::decoder_details".into(),
            return_type: TypeRef::String,
            cfg: Some("feature = \"decoder\"".into()),
            ..Default::default()
        };
        let mut config = btree_fixture_config();
        config
            .kotlin_android
            .as_mut()
            .expect("fixture has Android config")
            .features = Some(vec!["mobile".into()]);

        let content = emit_lib_rs(&api_with_functions(vec![gated, fallback, gated_only]), &config);

        assert!(
            content.contains("core_crate::decode_sample()"),
            "available fallback must be emitted: {content}"
        );
        assert!(
            !content.contains("core_crate::decoder::decode_sample") && !content.contains("decoder_details"),
            "disabled feature functions must not reference the absent core module: {content}"
        );
    }

    #[test]
    fn target_feature_overrides_gate_real_and_fallback_functions() {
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
features = ["decoder"]

[[crates.jni.target_dep_overrides]]
cfg = 'target_os = "android"'
features = ["mobile"]
"#,
        )
        .expect("fixture config parses");
        let config = raw.resolve().expect("fixture config resolves").remove(0);
        let function = |rust_path: &str, cfg: &str| crate::core::ir::FunctionDef {
            name: "decode_sample".into(),
            rust_path: rust_path.into(),
            return_type: TypeRef::String,
            cfg: Some(cfg.into()),
            ..Default::default()
        };
        let gated_only = crate::core::ir::FunctionDef {
            name: "decoder_details".into(),
            rust_path: "demo::decoder::decoder_details".into(),
            return_type: TypeRef::String,
            cfg: Some("feature = \"decoder\"".into()),
            ..Default::default()
        };

        let content = emit_lib_rs(
            &api_with_functions(vec![
                function("demo::decoder::decode_sample", "feature = \"decoder\""),
                function(
                    "demo::decode_sample",
                    "all(feature = \"mobile\", not(feature = \"decoder\"))",
                ),
                gated_only,
            ]),
            &config,
        );

        assert!(
            content.contains("#[cfg(not(any(target_os = \"android\")))]\n#[unsafe(no_mangle)]"),
            "desktop-only implementations must be target gated: {content}"
        );
        assert!(
            content.contains("#[cfg(target_os = \"android\")]\n#[unsafe(no_mangle)]"),
            "the enabled Android fallback must be emitted behind its target gate: {content}"
        );
        assert!(content.contains("core_crate::decode_sample()"));
        assert!(content.contains("core_crate::decoder::decoder_details()"));
    }

    /// Mirrors a real crate shape: a function defined inside a `pub mod` and ALSO re-exported
    /// by name at the crate root (`pub use the_module::{score_pair, ...}`), e.g. a real crate's
    /// `scoring` module. The extractor preserves both `FunctionDef` entries — one with
    /// a module-nested `rust_path`, one with a crate-root `rust_path` — and since their raw
    /// `cfg` is identical (unconditional here), `dedup_same_name_functions`'s cfg-must-differ
    /// merge guard leaves both alone. With `[[crates.jni.target_dep_overrides]]` configured
    /// (as a real jni consumer's alef.toml is), `emit_lib_rs` used to source `visible_functions`
    /// straight from the raw, un-deduped surface, so both entries resolved to the identical
    /// `#[cfg(not(any(target_os = "android")))]` gate and were emitted as two
    /// `#[unsafe(no_mangle)]` definitions of the same native symbol — E0428.
    #[test]
    fn duplicate_ir_entries_with_matching_target_predicate_emit_one_native_symbol() {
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

[[crates.jni.target_dep_overrides]]
cfg = 'target_os = "android"'
features = ["mobile"]
"#,
        )
        .expect("fixture config parses");
        let config = raw.resolve().expect("fixture config resolves").remove(0);

        let module_definition_entry = crate::core::ir::FunctionDef {
            name: "score_pair".into(),
            rust_path: "demo::scoring::score_pair".into(),
            return_type: TypeRef::String,
            cfg: None,
            ..Default::default()
        };
        let crate_root_reexport_entry = crate::core::ir::FunctionDef {
            name: "score_pair".into(),
            rust_path: "demo::score_pair".into(),
            return_type: TypeRef::String,
            cfg: None,
            ..Default::default()
        };

        let content = emit_lib_rs(
            &api_with_functions(vec![module_definition_entry, crate_root_reexport_entry]),
            &config,
        );

        let native_fn_count = content.matches("nativeScorePair").count();
        assert_eq!(
            native_fn_count, 1,
            "the module-definition and crate-root-reexport entries must collapse to one native symbol: {content}"
        );
    }

    #[test]
    fn streaming_kotlin_declarations_have_matching_jni_exports() {
        use crate::core::config::extras::{AdapterConfig, AdapterParam, AdapterPattern};
        use crate::core::ir::TypeDef;

        let mut config = btree_fixture_config();
        config.adapters.push(AdapterConfig {
            name: "stream_items".to_string(),
            pattern: AdapterPattern::Streaming,
            core_path: "demo::Engine::stream_items".to_string(),
            params: vec![AdapterParam {
                name: "request".to_string(),
                ty: "demo::StreamRequest".to_string(),
                optional: false,
            }],
            returns: None,
            error_type: None,
            owner_type: Some("Engine".to_string()),
            item_type: Some("StreamItem".to_string()),
            gil_release: false,
            trait_name: None,
            trait_method: None,
            detect_async: false,
            request_type: None,
            skip_languages: Vec::new(),
        });
        let api = crate::core::ir::ApiSurface {
            crate_name: "demo".to_string(),
            types: vec![TypeDef {
                name: "Engine".to_string(),
                rust_path: "demo::Engine".to_string(),
                is_opaque: true,
                methods: Vec::new(),
                ..TypeDef::default()
            }],
            ..crate::core::ir::ApiSurface::default()
        };
        let kotlin = crate::backends::kotlin::emit_jni_bridge_object(&api, &config).content;
        let rust = emit_lib_rs(&api, &config);

        let expected_methods = ["Start", "Next", "Free"].map(|suffix| format!("nativeEngineStreamItems{suffix}"));
        for method in &expected_methods {
            assert!(kotlin.contains(&format!("external fun {method}(")), "{kotlin}");
            assert!(
                rust.contains(method.as_str()),
                "missing JNI export for {method}: {rust}"
            );
        }
        for kotlin_method in kotlin
            .lines()
            .filter_map(|line| line.trim().strip_prefix("external fun nativeEngineStreamItems"))
            .filter_map(|tail| {
                tail.split_once('(')
                    .map(|(suffix, _)| format!("nativeEngineStreamItems{suffix}"))
            })
        {
            assert!(
                rust.contains(&kotlin_method),
                "Kotlin declaration lacks Rust export: {kotlin_method}"
            );
        }
        for rust_method in rust
            .split(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
            .filter(|token| token.starts_with("nativeEngineStreamItems"))
        {
            assert!(
                kotlin.contains(&format!("external fun {rust_method}(")),
                "Rust export lacks Kotlin declaration: {rust_method}"
            );
        }
    }

    /// The generated `Next` shim must not hold the stream mutex across the blocking
    /// `block_on(stream.next())`: a slow chunk would otherwise keep `close()` (or any other
    /// consumer) waiting behind the poll, and a producer that never yields deadlocks it.
    #[test]
    fn streaming_next_shim_polls_without_holding_the_stream_lock() {
        use crate::core::config::extras::{AdapterConfig, AdapterParam, AdapterPattern};
        use crate::core::ir::TypeDef;

        let adapter = AdapterConfig {
            name: "stream_items".to_string(),
            pattern: AdapterPattern::Streaming,
            core_path: "demo::Engine::stream_items".to_string(),
            params: vec![AdapterParam {
                name: "request".to_string(),
                ty: "demo::StreamRequest".to_string(),
                optional: false,
            }],
            returns: None,
            error_type: Some("demo::StreamError".to_string()),
            owner_type: Some("Engine".to_string()),
            item_type: Some("StreamItem".to_string()),
            gil_release: false,
            trait_name: None,
            trait_method: None,
            detect_async: false,
            request_type: Some("demo::StreamRequest".to_string()),
            skip_languages: Vec::new(),
        };
        let ty = TypeDef {
            name: "Engine".to_string(),
            rust_path: "demo::Engine".to_string(),
            is_opaque: true,
            ..TypeDef::default()
        };
        let mut out = String::new();
        emit_streaming_shims(&mut out, "start", "next", "free", &ty, &adapter);
        syn::parse_file(&out).expect("the generated streaming shims are valid Rust");

        let next = out
            .split("#[unsafe(no_mangle)]")
            .find(|shim| shim.contains("fn next("))
            .expect("the Next shim is emitted");
        let poll = next.find("alef_block_on(h.rt").expect("the Next shim polls the stream");
        let before = &next[..poll];
        assert!(
            before.contains(".take()"),
            "the stream must be taken out of the mutex before the blocking poll:\n{next}"
        );
        assert!(
            !before.contains(".as_mut()"),
            "no guard may borrow the stream across the blocking poll:\n{next}"
        );
        let after = &next[poll..];
        assert!(
            after.contains("stream.lock()"),
            "the stream must be put back after the poll:\n{next}"
        );
        assert!(
            after.contains("*guard = if open { Some(stream) } else { None }"),
            "the polled stream must be restored only while it is still open:\n{next}"
        );
    }

    /// The generated `throw_jni_error` helper must use `env.throw_new(...).is_err()`
    /// and fall back to `java/lang/RuntimeException` rather than silently discarding
    /// a failed throw (which would leave the Kotlin caller with no exception pending
    /// and a null/zero sentinel that looks like a valid return value).
    #[test]
    fn throw_jni_error_has_runtime_exception_fallback() {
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
"#,
        )
        .unwrap();
        let config = raw.resolve().unwrap().remove(0);
        let api = crate::core::ir::ApiSurface {
            docs_only: Default::default(),
            unresolved_modules: Vec::new(),
            crate_name: "demo".into(),
            version: "0.1.0".into(),
            types: vec![],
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
            !content.contains("let _ = env.throw_new(ERROR_CLASS"),
            "throw_jni_error must not discard the throw_new result: {content}"
        );
        assert!(
            content.contains("if !jni_throw_succeeded(env.throw_new(&class_jni, &msg_jni))"),
            "throw_jni_error must check throw_new result through jni_throw_succeeded: {content}"
        );
        assert!(
            content.contains("jni::strings::JNIString::from(ERROR_CLASS)"),
            "throw_jni_error must wrap ERROR_CLASS in JNIString::from: {content}"
        );
        assert!(
            content.contains("java/lang/RuntimeException"),
            "throw_jni_error must fall back to RuntimeException: {content}"
        );
    }
}
