use super::*;
use crate::core::ir::FieldDef;
use std::collections::HashMap;

fn mapper() -> WasmMapper {
    WasmMapper::new(HashMap::new(), "Wasm".to_string())
}

fn enum_names(names: &[&str]) -> AHashSet<String> {
    names.iter().map(|s| (*s).to_string()).collect()
}

fn no_untagged_ts_types() -> ahash::AHashMap<String, String> {
    ahash::AHashMap::default()
}

fn class_names(names: &[&str]) -> AHashSet<String> {
    names.iter().map(|s| (*s).to_string()).collect()
}

fn class_field(name: &str, type_name: &str, optional: bool) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty: TypeRef::Named(type_name.to_string()),
        optional,
        ..Default::default()
    }
}

fn nested_optional_secret_field() -> FieldDef {
    FieldDef {
        name: "nested_optional_credential".to_string(),
        ty: TypeRef::Optional(Box::new(TypeRef::String)),
        optional: true,
        newtype_wrapper: Some(crate::core::ir::NewtypeWrapper::encode_explicit(&[
            crate::core::ir::NewtypeWrapperMetadata::transparent_string(
                "fixture::Credential",
                "from_secret",
                "expose_secret",
                vec![
                    crate::core::ir::NewtypeContainer::Optional,
                    crate::core::ir::NewtypeContainer::Optional,
                ],
            ),
        ])),
        ..Default::default()
    }
}

fn nested_optional_segments_field() -> FieldDef {
    FieldDef {
        name: "nested_optional_segments".to_string(),
        ty: TypeRef::Vec(Box::new(TypeRef::Map(
            Box::new(TypeRef::String),
            Box::new(TypeRef::Named("Segment".to_string())),
        ))),
        optional: true,
        newtype_wrapper: Some(crate::core::ir::NewtypeWrapper::encode_explicit(&[
            crate::core::ir::NewtypeWrapperMetadata::transparent_string(
                "fixture::SecretString",
                "from_key",
                "expose_key",
                vec![
                    crate::core::ir::NewtypeContainer::Optional,
                    crate::core::ir::NewtypeContainer::Vec,
                    crate::core::ir::NewtypeContainer::MapKey,
                ],
            ),
        ])),
        ..Default::default()
    }
}

#[test]
fn nested_optional_jsvalue_constructor_matches_storage_without_core_default() {
    let typ = TypeDef {
        name: "Options".to_string(),
        fields: vec![nested_optional_secret_field(), nested_optional_segments_field()],
        ..Default::default()
    };

    let declaration = gen_struct(
        &typ,
        &mapper(),
        &[],
        "fixture",
        "Wasm",
        &AHashSet::new(),
        &[],
        true,
        "AlefTestData",
        &ahash::AHashMap::new(),
    );
    let constructor = gen_new_method(
        &typ,
        &mapper(),
        &[],
        "Wasm",
        &AHashSet::new(),
        &AHashSet::new(),
        "AlefTestData",
    );
    let getter = gen_getter(
        &typ.fields[0],
        &AccessorEnv {
            mapper: &mapper(),
            enum_names: &AHashSet::new(),
            tagged_data_enum_names: &AHashSet::new(),
            untagged_ts_value_types: &AHashMap::new(),
            class_type_names: &AHashSet::new(),
        },
        false,
    );
    let setter = gen_setter(
        &typ.fields[0],
        &AccessorEnv {
            mapper: &mapper(),
            enum_names: &AHashSet::new(),
            tagged_data_enum_names: &AHashSet::new(),
            untagged_ts_value_types: &AHashMap::new(),
            class_type_names: &AHashSet::new(),
        },
        false,
    );
    let segments_getter = gen_getter(
        &typ.fields[1],
        &AccessorEnv {
            mapper: &mapper(),
            enum_names: &AHashSet::new(),
            tagged_data_enum_names: &AHashSet::new(),
            untagged_ts_value_types: &AHashMap::new(),
            class_type_names: &AHashSet::new(),
        },
        false,
    );
    let segments_setter = gen_setter(
        &typ.fields[1],
        &AccessorEnv {
            mapper: &mapper(),
            enum_names: &AHashSet::new(),
            tagged_data_enum_names: &AHashSet::new(),
            untagged_ts_value_types: &AHashMap::new(),
            class_type_names: &AHashSet::new(),
        },
        false,
    );

    assert!(
        declaration.contains("nested_optional_credential: Option<JsValue>"),
        "nested optional storage must remain nullable: {declaration}"
    );
    assert!(
        constructor.contains("nestedOptionalCredential: Option<JsValue>"),
        "constructor parameter must match the stored field: {constructor}"
    );
    assert!(
        getter.contains("-> Option<JsValue>"),
        "getter must preserve nullability: {getter}"
    );
    assert!(
        setter.contains("value: Option<JsValue>"),
        "setter must preserve nullability: {setter}"
    );
    assert!(
        declaration.contains("nested_optional_segments: Option<JsValue>"),
        "nested container storage must remain nullable: {declaration}"
    );
    assert!(
        constructor.contains("nestedOptionalSegments: Option<JsValue>"),
        "nested container constructor parameter must match storage: {constructor}"
    );
    assert!(
        segments_getter.contains("-> Option<JsValue>"),
        "nested container getter must preserve nullability: {segments_getter}"
    );
    assert!(
        segments_setter.contains("value: Option<JsValue>"),
        "nested container setter must preserve nullability: {segments_setter}"
    );
}

#[test]
fn nested_optional_jsvalue_constructor_matches_storage_with_core_default() {
    let typ = TypeDef {
        name: "Options".to_string(),
        rust_path: "fixture::Options".to_string(),
        fields: vec![nested_optional_secret_field(), nested_optional_segments_field()],
        has_default: true,
        ..Default::default()
    };

    let constructor = gen_new_method(
        &typ,
        &mapper(),
        &[],
        "Wasm",
        &AHashSet::new(),
        &AHashSet::new(),
        "AlefTestData",
    );

    assert!(
        constructor.contains("nestedOptionalCredential: Option<JsValue>"),
        "defaultable constructor parameter must still match the stored field: {constructor}"
    );
    assert!(
        constructor
            .contains("nested_optional_credential: nestedOptionalCredential.or(defaults.nested_optional_credential)"),
        "omission must preserve the core default: {constructor}"
    );
    assert!(
        constructor.contains("nested_optional_segments: nestedOptionalSegments.or(defaults.nested_optional_segments)"),
        "nested container omission must preserve the core default: {constructor}"
    );
    // The fields live on the copy-on-write mirror, so `defaults` must be the mirror itself: a
    // `defaults.<field>` access through the `Deref` on the wrapper cannot be moved out of (#1044).
    assert!(
        constructor.contains("::std::rc::Rc::try_unwrap(WasmOptions::default().__alef_inner)"),
        "the constructor must unwrap the default wrapper's mirror before moving fields: {constructor}"
    );
    assert!(
        !constructor.contains("let defaults = WasmOptions::default();"),
        "reading a field through the wrapper's Deref emits E0507: {constructor}"
    );
}

#[test]
fn complex_wrapper_does_not_change_ordinary_sibling_with_same_type() {
    let ordinary = FieldDef {
        name: "ordinary_nested".to_string(),
        ty: TypeRef::Optional(Box::new(TypeRef::String)),
        optional: true,
        ..Default::default()
    };
    let typ = TypeDef {
        name: "Options".to_string(),
        fields: vec![nested_optional_secret_field(), ordinary.clone()],
        ..Default::default()
    };

    let declaration = gen_struct(
        &typ,
        &mapper(),
        &[],
        "fixture",
        "Wasm",
        &AHashSet::new(),
        &[],
        true,
        "AlefTestData",
        &ahash::AHashMap::new(),
    );
    let constructor = gen_new_method(
        &typ,
        &mapper(),
        &[],
        "Wasm",
        &AHashSet::new(),
        &AHashSet::new(),
        "AlefTestData",
    );
    let ordinary_getter = gen_getter(
        &ordinary,
        &AccessorEnv {
            mapper: &mapper(),
            enum_names: &AHashSet::new(),
            tagged_data_enum_names: &AHashSet::new(),
            untagged_ts_value_types: &AHashMap::new(),
            class_type_names: &AHashSet::new(),
        },
        false,
    );
    let ordinary_setter = gen_setter(
        &ordinary,
        &AccessorEnv {
            mapper: &mapper(),
            enum_names: &AHashSet::new(),
            tagged_data_enum_names: &AHashSet::new(),
            untagged_ts_value_types: &AHashMap::new(),
            class_type_names: &AHashSet::new(),
        },
        false,
    );

    assert!(
        declaration.contains("nested_optional_credential: Option<JsValue>"),
        "{declaration}"
    );
    assert!(declaration.contains("ordinary_nested: Option<String>"), "{declaration}");
    assert!(
        constructor.contains("nestedOptionalCredential: Option<JsValue>"),
        "{constructor}"
    );
    assert!(constructor.contains("ordinaryNested: Option<String>"), "{constructor}");
    assert!(ordinary_getter.contains("-> Option<String>"), "{ordinary_getter}");
    assert!(ordinary_setter.contains("value: Option<String>"), "{ordinary_setter}");
}

#[test]
fn excluded_complex_wrapper_does_not_change_included_sibling_with_same_type() {
    let mut excluded = nested_optional_secret_field();
    excluded.name = "excluded_nested".to_string();
    excluded.binding_excluded = true;
    let ordinary = FieldDef {
        name: "ordinary_nested".to_string(),
        ty: TypeRef::Optional(Box::new(TypeRef::String)),
        optional: true,
        ..Default::default()
    };
    let typ = TypeDef {
        name: "Options".to_string(),
        fields: vec![excluded, ordinary.clone()],
        ..Default::default()
    };

    let declaration = gen_struct(
        &typ,
        &mapper(),
        &[],
        "fixture",
        "Wasm",
        &AHashSet::new(),
        &[],
        true,
        "AlefTestData",
        &ahash::AHashMap::new(),
    );
    let constructor = gen_new_method(
        &typ,
        &mapper(),
        &[],
        "Wasm",
        &AHashSet::new(),
        &AHashSet::new(),
        "AlefTestData",
    );
    let ordinary_getter = gen_getter(
        &ordinary,
        &AccessorEnv {
            mapper: &mapper(),
            enum_names: &AHashSet::new(),
            tagged_data_enum_names: &AHashSet::new(),
            untagged_ts_value_types: &AHashMap::new(),
            class_type_names: &AHashSet::new(),
        },
        false,
    );
    let ordinary_setter = gen_setter(
        &ordinary,
        &AccessorEnv {
            mapper: &mapper(),
            enum_names: &AHashSet::new(),
            tagged_data_enum_names: &AHashSet::new(),
            untagged_ts_value_types: &AHashMap::new(),
            class_type_names: &AHashSet::new(),
        },
        false,
    );

    assert!(!declaration.contains("excluded_nested"), "{declaration}");
    assert!(!constructor.contains("excludedNested"), "{constructor}");
    assert!(declaration.contains("ordinary_nested: Option<String>"), "{declaration}");
    assert!(constructor.contains("ordinaryNested: Option<String>"), "{constructor}");
    assert!(ordinary_getter.contains("-> Option<String>"), "{ordinary_getter}");
    assert!(ordinary_setter.contains("value: Option<String>"), "{ordinary_setter}");
}

#[test]
fn opaque_static_async_methods_await_core_calls_and_preserve_fallibility() {
    let secret = TypeRef::String;
    let wrapper = crate::core::ir::NewtypeWrapper::encode_explicit(&[
        crate::core::ir::NewtypeWrapperMetadata::transparent_string(
            "fixture::SecretString",
            "from",
            "into_inner",
            vec![],
        ),
    ]);
    let param = crate::core::ir::ParamDef {
        name: "value".to_string(),
        ty: secret.clone(),
        newtype_wrapper: Some(wrapper.clone()),
        ..Default::default()
    };
    let make_method = |name: &str, error_type: Option<&str>| MethodDef {
        name: name.to_string(),
        params: vec![param.clone()],
        return_type: secret.clone(),
        return_newtype_wrapper: Some(wrapper.clone()),
        is_async: true,
        is_static: true,
        error_type: error_type.map(str::to_string),
        ..Default::default()
    };
    let typ = TypeDef {
        name: "Session".to_string(),
        rust_path: "fixture::nested::Session".to_string(),
        methods: vec![
            make_method("static_async_secret", None),
            make_method("static_fallible_secret", Some("Error")),
            MethodDef {
                name: "refresh".to_string(),
                is_async: true,
                receiver: Some(ReceiverKind::Ref),
                return_type: TypeRef::String,
                ..Default::default()
            },
        ],
        is_opaque: true,
        ..Default::default()
    };
    let type_paths = ahash::AHashMap::from_iter([("Session".to_string(), "fixture::nested::Session".to_string())]);

    let out = gen_opaque_struct_methods(
        &typ,
        &mapper(),
        &AHashSet::from_iter(["Session".to_string()]),
        "fixture",
        &[],
        &type_paths,
        "Wasm",
        &Default::default(),
        (&Default::default(), &Default::default()),
        &Default::default(),
        &Default::default(),
        &[],
    );

    assert!(out.contains("pub async fn static_async_secret"), "{out}");
    assert!(
        out.contains("fixture::nested::Session::static_async_secret") && out.contains(".await;"),
        "{out}"
    );
    assert!(out.contains("pub async fn static_fallible_secret"), "{out}");
    assert!(out.contains(".await.map_err(alef_wasm_err)"), "{out}");
    assert!(out.contains("pub async fn refresh(&self"), "{out}");
    assert!(out.contains("let result = self.inner.refresh().await;"), "{out}");
    assert!(
        !out.contains("Ok(result)"),
        "infallible async method must return its declared value: {out}"
    );
}

#[test]
fn gen_getter_option_vec_unit_enum_flattens_option() {
    let field = FieldDef {
        name: "modalities".to_string(),
        ty: TypeRef::Vec(Box::new(TypeRef::Named("Modality".to_string()))),
        optional: true,
        ..Default::default()
    };
    let enums = enum_names(&["Modality"]);
    let tagged: AHashSet<String> = AHashSet::new();
    let out = gen_getter(
        &field,
        &AccessorEnv {
            mapper: &mapper(),
            enum_names: &enums,
            tagged_data_enum_names: &tagged,
            untagged_ts_value_types: &no_untagged_ts_types(),
            class_type_names: &AHashSet::new(),
        },
        false,
    );
    assert!(
        out.contains("-> Option<Vec<String>>"),
        "getter must return Option<Vec<String>>: {out}"
    );
    assert!(
        out.contains("self.modalities.as_ref().map(|v| v.iter()"),
        "getter must flatten the Option via as_ref().map(...): {out}"
    );
    assert!(
        out.contains("x.to_api_str().to_owned()"),
        "getter must call to_api_str() on each element: {out}"
    );
}

#[test]
fn gen_setter_option_vec_unit_enum_wraps_some() {
    let field = FieldDef {
        name: "modalities".to_string(),
        ty: TypeRef::Vec(Box::new(TypeRef::Named("Modality".to_string()))),
        optional: true,
        ..Default::default()
    };
    let enums = enum_names(&["Modality"]);
    let tagged: AHashSet<String> = AHashSet::new();
    let out = gen_setter(
        &field,
        &AccessorEnv {
            mapper: &mapper(),
            enum_names: &enums,
            tagged_data_enum_names: &tagged,
            untagged_ts_value_types: &no_untagged_ts_types(),
            class_type_names: &AHashSet::new(),
        },
        false,
    );
    assert!(
        out.contains("value: Option<Vec<String>>"),
        "setter must take Option<Vec<String>>: {out}"
    );
    assert!(
        out.contains("value.map(|v| v.into_iter().filter_map(|s| WasmModality::from_api_str(&s)).collect())"),
        "setter must map the Option and collect into the inner Vec: {out}"
    );
}

#[test]
fn gen_getter_setter_required_vec_unit_enum_unchanged() {
    let field = FieldDef {
        name: "tags".to_string(),
        ty: TypeRef::Vec(Box::new(TypeRef::Named("Modality".to_string()))),
        optional: false,
        ..Default::default()
    };
    let enums = enum_names(&["Modality"]);
    let tagged: AHashSet<String> = AHashSet::new();
    let getter = gen_getter(
        &field,
        &AccessorEnv {
            mapper: &mapper(),
            enum_names: &enums,
            tagged_data_enum_names: &tagged,
            untagged_ts_value_types: &no_untagged_ts_types(),
            class_type_names: &AHashSet::new(),
        },
        false,
    );
    assert!(
        getter.contains("-> Vec<String>"),
        "getter must return Vec<String>: {getter}"
    );
    assert!(
        getter.contains("self.tags.iter().map(|v| v.to_api_str().to_owned()).collect()"),
        "getter must iterate the Vec directly: {getter}"
    );
    let setter = gen_setter(
        &field,
        &AccessorEnv {
            mapper: &mapper(),
            enum_names: &enums,
            tagged_data_enum_names: &tagged,
            untagged_ts_value_types: &no_untagged_ts_types(),
            class_type_names: &AHashSet::new(),
        },
        false,
    );
    assert!(
        setter.contains("value: Vec<String>"),
        "setter must take Vec<String>: {setter}"
    );
    assert!(
        setter.contains("value.into_iter().filter_map(|s| WasmModality::from_api_str(&s)).collect()"),
        "setter must collect into the inner Vec: {setter}"
    );
    assert!(
        !setter.contains("value.map("),
        "required Vec setter must not Option::map: {setter}"
    );
}

#[test]
fn optional_u64_vec_accessors_keep_the_wasm_bigint_vector_shape() {
    let field = FieldDef {
        name: "values".to_string(),
        ty: TypeRef::Vec(Box::new(TypeRef::Primitive(crate::core::ir::PrimitiveType::U64))),
        optional: true,
        ..Default::default()
    };
    let enums = AHashSet::new();
    let tagged = AHashSet::new();

    let getter = gen_getter(
        &field,
        &AccessorEnv {
            mapper: &mapper(),
            enum_names: &enums,
            tagged_data_enum_names: &tagged,
            untagged_ts_value_types: &no_untagged_ts_types(),
            class_type_names: &AHashSet::new(),
        },
        false,
    );
    let setter = gen_setter(
        &field,
        &AccessorEnv {
            mapper: &mapper(),
            enum_names: &enums,
            tagged_data_enum_names: &tagged,
            untagged_ts_value_types: &no_untagged_ts_types(),
            class_type_names: &AHashSet::new(),
        },
        false,
    );

    assert!(
        getter.contains("-> Option<Vec<u64>>"),
        "the getter must expose wasm-bindgen's optional BigUint64Array source shape: {getter}"
    );
    assert!(
        setter.contains("value: Option<Vec<u64>>"),
        "the setter must expose wasm-bindgen's optional BigUint64Array source shape: {setter}"
    );
}

/// A field and an inherent method sharing the same name each mint `pub fn {name}(&self)`
/// in the generated `#[wasm_bindgen]` impl block. Without a collision guard, both the
/// field-getter emitter and the method-wrapper emitter would define the function, which
/// rustc rejects with `E0592: duplicate definitions with name`. The getter is emitted
/// first and kept; the same-named method wrapper must be skipped.
#[test]
fn gen_struct_methods_skips_method_wrapper_when_field_getter_already_emitted() {
    let typ = TypeDef {
        name: "LlmConfig".to_string(),
        rust_path: "my_lib::LlmConfig".to_string(),
        fields: vec![FieldDef {
            name: "providers".to_string(),
            ty: TypeRef::String,
            optional: false,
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
    };

    let out = gen_struct_methods(
        &typ,
        &mapper(),
        &[],
        "my_lib",
        &AHashSet::default(),
        &[],
        "Wasm",
        &AHashSet::default(),
        &ahash::AHashMap::default(),
        &no_untagged_ts_types(),
        &[],
        &[],
        "AlefTestData",
        &AHashSet::new(),
    );

    let occurrences = out.matches("fn providers(").count();
    assert_eq!(
        occurrences, 1,
        "field/method name collision must emit `providers` exactly once, got {occurrences}:\n{out}"
    );
}

/// Regression coverage for the `clippy::redundant_field_names` fix: a single-word field name
/// (e.g. `provider`) is already valid camelCase, so `to_node_name` maps it to itself. The
/// no-colon branch of `convert_constructor_params_to_camel_case` must keep the assignment as
/// field-init shorthand, not rewrite it to `provider: provider`.
#[test]
fn convert_constructor_params_keeps_shorthand_for_single_word_field() {
    let field_names = vec!["provider".to_string()];

    let (_params, assignments) =
        convert_constructor_params_to_camel_case("provider: String", "provider", &field_names, &AHashSet::default());

    assert_eq!(
        assignments, "provider",
        "single-word field must stay shorthand, not be rewritten to `provider: provider`"
    );
}

/// Same no-colon branch, but for a multi-word field whose camelCase form (`chunkSize`)
/// genuinely differs from the snake_case field name (`chunk_size`) — the real `field: camel`
/// form must still be emitted so the JS-facing local variable is in scope.
#[test]
fn convert_constructor_params_renames_multi_word_field() {
    let field_names = vec!["chunk_size".to_string()];

    let (_params, assignments) =
        convert_constructor_params_to_camel_case("chunk_size: u32", "chunk_size", &field_names, &AHashSet::default());

    assert_eq!(assignments, "chunk_size: chunkSize");
}

#[test]
fn constructor_allows_bare_serde_default_without_optionalizing_required_sibling() {
    let typ = TypeDef {
        name: "CaptioningConfig".to_string(),
        rust_path: "sample_core::CaptioningConfig".to_string(),
        fields: vec![
            class_field("llm", "LlmConfig", false),
            FieldDef {
                name: "alt_text".to_string(),
                ty: TypeRef::Named("CaptionAltTextMode".to_string()),
                default: Some("/* serde(default) */".to_string()),
                typed_default: Some(crate::core::ir::DefaultValue::EnumVariant("Preserve".to_string())),
                ..Default::default()
            },
            class_field("provider", "CaptionProvider", false),
        ],
        ..Default::default()
    };

    let out = gen_new_method(
        &typ,
        &mapper(),
        &[],
        "Wasm",
        &AHashSet::default(),
        &class_names(&["LlmConfig", "CaptionProvider"]),
        "AlefTestData",
    );

    assert!(
        out.contains(
            "pub fn new(llm: &WasmLlmConfig, altText: Option<WasmCaptionAltTextMode>, provider: &WasmCaptionProvider)"
        ),
        "constructor parameters must retain field order: {out}"
    );
    assert!(
        !out.contains("llm: Option<"),
        "required sibling must stay required: {out}"
    );
    assert!(
        out.contains("altText: Option<"),
        "serde-defaulted field must admit omission: {out}"
    );
    assert!(
        out.contains("alt_text: altText.unwrap_or_default()"),
        "omission must invoke the field type's Default: {out}"
    );
}

/// A mapper whose `named` for `Modality` is redirected by a `wasm.type_overrides` entry — the
/// documented way a consumer replaces a generated wrapper with another binding type.
fn mapper_with_override(name: &str, mapped: &str) -> WasmMapper {
    let mut overrides = HashMap::new();
    overrides.insert(name.to_string(), mapped.to_string());
    WasmMapper::new(overrides, "Wasm".to_string())
}

/// `to_api_str` exists only on the generated `Wasm{Enum}`. When the mapper redirects the enum to
/// another binding type, `gen_struct` types the field from that mapper while the getter would
/// still emit the wrapper's inherent call against it — an `E0599` on a field the same backend
/// declared. Only the mapper knows which type the name resolves to, so the enum-shaped getter
/// must be conditional on it.
#[test]
fn gen_getter_named_enum_mapped_to_js_value_skips_to_api_str() {
    let field = FieldDef {
        name: "modality".to_string(),
        ty: TypeRef::Named("Modality".to_string()),
        ..Default::default()
    };
    let enums = enum_names(&["Modality"]);
    let tagged: AHashSet<String> = AHashSet::new();

    let out = gen_getter(
        &field,
        &AccessorEnv {
            mapper: &mapper_with_override("Modality", "JsValue"),
            enum_names: &enums,
            tagged_data_enum_names: &tagged,
            untagged_ts_value_types: &no_untagged_ts_types(),
            class_type_names: &AHashSet::new(),
        },
        false,
    );
    assert!(
        !out.contains("to_api_str"),
        "an overridden enum is not stored as the wrapper, so to_api_str does not exist: {out}"
    );
    assert!(out.contains("-> JsValue"), "getter must return the mapped type: {out}");
    assert!(
        out.contains("self.modality.clone()"),
        "a non-Copy mapped type must be cloned out of &self, not moved: {out}"
    );
}

/// Positive control for the above: with no override the mapper still renders `WasmModality`, so
/// the enum-shaped getter is correct and must be unchanged.
#[test]
fn gen_getter_named_enum_without_override_still_uses_to_api_str() {
    let field = FieldDef {
        name: "modality".to_string(),
        ty: TypeRef::Named("Modality".to_string()),
        ..Default::default()
    };
    let enums = enum_names(&["Modality"]);
    let tagged: AHashSet<String> = AHashSet::new();

    let out = gen_getter(
        &field,
        &AccessorEnv {
            mapper: &mapper(),
            enum_names: &enums,
            tagged_data_enum_names: &tagged,
            untagged_ts_value_types: &no_untagged_ts_types(),
            class_type_names: &AHashSet::new(),
        },
        false,
    );
    assert!(out.contains("-> String"), "getter must expose the wire string: {out}");
    assert!(
        out.contains("self.modality.to_api_str().to_owned()"),
        "wrapper-backed enum getter must keep using to_api_str: {out}"
    );
}

/// The setter's mirror image: `from_api_str` is a `Wasm{Enum}` associated function, and naming
/// `WasmModality` at all is an `E0433` once the mapper resolved `Modality` to something else.
#[test]
fn gen_setter_vec_enum_mapped_to_js_value_skips_from_api_str() {
    let field = FieldDef {
        name: "modalities".to_string(),
        ty: TypeRef::Vec(Box::new(TypeRef::Named("Modality".to_string()))),
        ..Default::default()
    };
    let enums = enum_names(&["Modality"]);
    let tagged: AHashSet<String> = AHashSet::new();

    let out = gen_setter(
        &field,
        &AccessorEnv {
            mapper: &mapper_with_override("Modality", "JsValue"),
            enum_names: &enums,
            tagged_data_enum_names: &tagged,
            untagged_ts_value_types: &no_untagged_ts_types(),
            class_type_names: &AHashSet::new(),
        },
        false,
    );
    assert!(
        !out.contains("from_api_str") && !out.contains("WasmModality"),
        "an overridden enum has no generated wrapper to parse into: {out}"
    );

    let control = gen_setter(
        &field,
        &AccessorEnv {
            mapper: &mapper(),
            enum_names: &enums,
            tagged_data_enum_names: &tagged,
            untagged_ts_value_types: &no_untagged_ts_types(),
            class_type_names: &AHashSet::new(),
        },
        false,
    );
    assert!(
        control.contains("WasmModality::from_api_str"),
        "wrapper-backed enum setter must keep parsing wire strings: {control}"
    );
}

#[test]
fn gen_struct_never_derives_serde_even_with_container_conversion() {
    // The wasm binding struct is bridged to JS via #[wasm_bindgen] getters/setters, not serde:
    // every JSON/JsValue decode path (the serde_*.jinja parameter templates and the trait-bridge
    // return path in gen_{a,}sync_method_body.jinja) targets the *core* type directly and only
    // `.into()`s into this struct afterward, so it never needs (and must never gain) its own
    // Deserialize. If a future edit to gen_struct.jinja adds a serde derive here, it must also
    // wire `crate::codegen::generators::gen_delegating_deserialize_impl` the way pyo3/extendr do,
    // or the same core->binding wire-shape defect that mechanism fixes elsewhere reappears here
    // silently. ~keep
    let typ = TypeDef {
        name: "Point".to_string(),
        rust_path: "sample_core::Point".to_string(),
        fields: vec![
            FieldDef {
                name: "x".into(),
                ty: TypeRef::Primitive(crate::core::ir::PrimitiveType::F64),
                ..Default::default()
            },
            FieldDef {
                name: "y".into(),
                ty: TypeRef::Primitive(crate::core::ir::PrimitiveType::F64),
                ..Default::default()
            },
        ],
        serde_container_conversion: crate::core::ir::SerdeContainerConversion {
            from: Some("(f64, f64)".to_string()),
            into: Some("(f64, f64)".to_string()),
            ..Default::default()
        },
        has_serde: true,
        ..Default::default()
    };
    let out = gen_struct(
        &typ,
        &mapper(),
        &[],
        "sample_core",
        "Wasm",
        &AHashSet::new(),
        &[],
        true,
        "AlefTestData",
        &ahash::AHashMap::new(),
    );
    assert!(
        !out.contains("Serialize"),
        "wasm binding struct must not derive Serialize: {out}"
    );
    assert!(
        !out.contains("Deserialize"),
        "wasm binding struct must not derive Deserialize: {out}"
    );
}

/// wasm-bindgen lowers a by-value exported-struct argument through `__destroy_into_raw()`, so a
/// by-value setter kills the handle the caller assigned. Proven against wasm-bindgen 0.2.121:
/// `set legacy(value) { ... ptr0 = value.__destroy_into_raw(); }` for `Option<Inner>` versus
/// `set req(value) { ... wasm.holder_set_req(this.__wbg_ptr, value.__wbg_ptr); }` for `&Inner`.
/// See alef#470. ~keep
#[test]
fn gen_setter_required_class_field_takes_a_borrow() {
    let field = class_field("palette", "Palette", false);
    let out = gen_setter(
        &field,
        &AccessorEnv {
            mapper: &mapper(),
            enum_names: &AHashSet::new(),
            tagged_data_enum_names: &AHashSet::new(),
            untagged_ts_value_types: &no_untagged_ts_types(),
            class_type_names: &class_names(&["Palette"]),
        },
        false,
    );
    assert!(
        out.contains("value: &WasmPalette"),
        "class-typed setter must borrow so the caller keeps its handle: {out}"
    );
    assert!(
        out.contains("self.palette = value.clone();"),
        "class-typed setter must store a clone of the borrowed value: {out}"
    );
}

/// `Option<&T>` has no `OptionFromWasmAbi` impl -- rustc rejects it with E0277 against
/// wasm-bindgen 0.2.129 -- so the optional case borrows the same way and wraps in `Some`
/// rather than exposing a nullable parameter. ~keep
#[test]
fn gen_setter_optional_class_field_takes_a_borrow_and_wraps_in_some() {
    let field = class_field("renderer", "RendererHandle", true);
    let out = gen_setter(
        &field,
        &AccessorEnv {
            mapper: &mapper(),
            enum_names: &AHashSet::new(),
            tagged_data_enum_names: &AHashSet::new(),
            untagged_ts_value_types: &no_untagged_ts_types(),
            class_type_names: &class_names(&["RendererHandle"]),
        },
        false,
    );
    assert!(
        out.contains("value: &WasmRendererHandle"),
        "optional class-typed setter must borrow: {out}"
    );
    assert!(
        out.contains("self.renderer = Some(value.clone());"),
        "optional class-typed setter must wrap the clone in Some: {out}"
    );
    assert!(
        !out.contains("Option<WasmRendererHandle>"),
        "an Option of an exported struct is exactly the shape that destroys the handle: {out}"
    );
}

#[test]
fn gen_setter_overridden_class_name_keeps_the_mapped_type() {
    let field = class_field("palette", "Palette", false);
    let out = gen_setter(
        &field,
        &AccessorEnv {
            mapper: &mapper_with_override("Palette", "JsValue"),
            enum_names: &AHashSet::new(),
            tagged_data_enum_names: &AHashSet::new(),
            untagged_ts_value_types: &no_untagged_ts_types(),
            class_type_names: &class_names(&["Palette"]),
        },
        false,
    );
    assert!(
        out.contains("value: JsValue"),
        "an overridden name resolves to no generated class, so there is nothing to borrow: {out}"
    );
}

#[test]
fn gen_setter_non_class_named_field_keeps_the_mapped_type() {
    let field = class_field("palette", "Palette", false);
    let out = gen_setter(
        &field,
        &AccessorEnv {
            mapper: &mapper(),
            enum_names: &AHashSet::new(),
            tagged_data_enum_names: &AHashSet::new(),
            untagged_ts_value_types: &no_untagged_ts_types(),
            class_type_names: &AHashSet::new(),
        },
        false,
    );
    assert!(
        out.contains("value: WasmPalette") && !out.contains("&WasmPalette"),
        "the borrow is gated on the name actually being emitted as a class: {out}"
    );
}

fn message_with_text_union() -> TypeDef {
    TypeDef {
        name: "Message".to_string(),
        rust_path: "my_lib::Message".to_string(),
        fields: vec![
            FieldDef {
                name: "content".to_string(),
                ty: TypeRef::Named("Content".to_string()),
                optional: true,
                ..Default::default()
            },
            FieldDef {
                name: "name".to_string(),
                ty: TypeRef::String,
                ..Default::default()
            },
        ],
        ..Default::default()
    }
}

/// A mapper that renders the `Content` union as display text and keeps its lossless companion,
/// the way `untagged_union_text_types` configures it.
fn text_union_mapper() -> WasmMapper {
    WasmMapper::new(
        HashMap::from([("Content".to_string(), "String".to_string())]),
        "Wasm".to_string(),
    )
    .with_text_value_enums(enum_names(&["Content"]))
}

fn text_union_methods(typ: &TypeDef, mapper: &WasmMapper) -> String {
    let methods = gen_struct_methods(
        typ,
        mapper,
        &[],
        "my_lib",
        &AHashSet::default(),
        &[],
        "Wasm",
        &AHashSet::default(),
        &ahash::AHashMap::default(),
        &no_untagged_ts_types(),
        &[],
        &[],
        "AlefTestData",
        &AHashSet::new(),
    );
    methods.lines().map(str::trim_start).collect::<Vec<_>>().join("\n")
}

/// The defect: `content` returned the display text of the union, so the parts of a list were
/// gone and the generated e2e test had to skip every assertion on them. The struct now keeps
/// the whole union in a second field and a `contentValue` getter returns it.
#[test]
fn a_text_projected_union_field_keeps_a_lossless_companion() {
    let typ = message_with_text_union();
    let mapper = text_union_mapper();
    let declaration = gen_struct(
        &typ,
        &mapper,
        &[],
        "my_lib",
        "Wasm",
        &AHashSet::default(),
        &[],
        true,
        "AlefTestData",
        &ahash::AHashMap::new(),
    );
    assert!(declaration.contains("content: Option<String>,"), "{declaration}");
    assert!(declaration.contains("content_value: Option<JsValue>,"), "{declaration}");
    assert!(!declaration.contains("name_value"), "{declaration}");

    let methods = text_union_methods(&typ, &mapper);
    assert!(
        methods
            .contains("#[wasm_bindgen(getter, js_name = \"contentValue\")]\npub fn content_value(&self) -> JsValue {"),
        "{methods}"
    );
    assert!(
        methods.contains("self.content_value.clone().unwrap_or_else(|| match &self.content {"),
        "the getter falls back to the display text: {methods}"
    );
    assert!(
        methods.contains(
            "pub fn set_content(&mut self, value: Option<String>) {\nself.content = value;\nself.content_value = None;\n}"
        ),
        "assigning text must drop the stale union: {methods}"
    );
    assert!(
        methods.contains("content_value: None"),
        "the constructor starts empty: {methods}"
    );
    assert!(!methods.contains("name_value"), "{methods}");
}

/// Negative control: without the opt-in the struct, getters and constructor are unchanged.
#[test]
fn a_union_without_the_text_opt_in_gets_no_companion() {
    let typ = message_with_text_union();
    let mapper = WasmMapper::new(
        HashMap::from([("Content".to_string(), "String".to_string())]),
        "Wasm".to_string(),
    );
    let declaration = gen_struct(
        &typ,
        &mapper,
        &[],
        "my_lib",
        "Wasm",
        &AHashSet::default(),
        &[],
        true,
        "AlefTestData",
        &ahash::AHashMap::new(),
    );
    let methods = text_union_methods(&typ, &mapper);
    assert!(!declaration.contains("content_value"), "{declaration}");
    assert!(
        !methods.contains("content_value") && !methods.contains("contentValue"),
        "{methods}"
    );
}

/// The core value fills the companion, so a response from the client keeps its parts.
#[test]
fn the_core_conversion_fills_the_companion_with_the_whole_union() {
    use crate::codegen::conversions::{ConversionConfig, gen_from_core_to_binding_cfg};
    let typ = message_with_text_union();
    let texts = enum_names(&["Content"]);
    let config = ConversionConfig {
        type_name_prefix: "Wasm",
        map_uses_jsvalue: true,
        text_field_enum_names: Some(&texts),
        text_value_enum_names: Some(&texts),
        ..Default::default()
    };
    let out = gen_from_core_to_binding_cfg(&typ, "my_lib", &AHashSet::default(), &config);
    assert!(
        out.contains("content: val.content.as_ref().map(|v| v.to_string()),"),
        "{out}"
    );
    assert!(
        out.contains("content_value: val.content.as_ref().and_then(|v| serde_wasm_bindgen::to_value(v).ok()),"),
        "{out}"
    );
    let without = ConversionConfig {
        text_value_enum_names: None,
        ..config
    };
    let out = gen_from_core_to_binding_cfg(&typ, "my_lib", &AHashSet::default(), &without);
    assert!(!out.contains("content_value"), "{out}");
}

/// alef#1044: the exported class stores its fields in a copy-on-write mirror, so a getter's
/// `clone()` is a refcount bump and the resulting handle is independently freeable. The public
/// class shape (`#[wasm_bindgen]` immediately followed by `pub struct Wasm{Name}`) is unchanged.
#[test]
fn gen_struct_emits_a_copy_on_write_handle_with_a_hidden_mirror() {
    let typ = TypeDef {
        name: "Palette".to_string(),
        rust_path: "fixture::Palette".to_string(),
        fields: vec![
            FieldDef {
                name: "label".to_string(),
                ty: TypeRef::String,
                ..Default::default()
            },
            class_field("accent", "Accent", false),
        ],
        ..Default::default()
    };

    let out = gen_struct(
        &typ,
        &mapper(),
        &[],
        "fixture",
        "Wasm",
        &AHashSet::new(),
        &[],
        true,
        "AlefPaletteData",
        &ahash::AHashMap::new(),
    );

    for expected in [
        "#[doc(hidden)]\n#[derive(Clone, Default)]\npub struct WasmAlefPaletteData {",
        "label: String,",
        "accent: WasmAccent,",
        "#[wasm_bindgen]\npub struct WasmPalette {",
        "__alef_inner: ::std::rc::Rc<WasmAlefPaletteData>,",
        "impl ::std::clone::Clone for WasmPalette {",
        "impl ::core::ops::Deref for WasmPalette {",
        "impl ::core::ops::DerefMut for WasmPalette {",
        "::std::rc::Rc::make_mut(&mut self.__alef_inner)",
        "impl ::core::default::Default for WasmPalette {",
    ] {
        assert!(out.contains(expected), "missing `{expected}`;\n{out}");
    }
    let mirror = out.find("pub struct WasmAlefPaletteData").expect("mirror struct");
    let wrapper = out
        .find("#[wasm_bindgen]\npub struct WasmPalette")
        .expect("exported class");
    assert!(
        mirror < wrapper,
        "the mirror must be declared before the class that dereferences to it;\n{out}"
    );
    assert!(
        !out.contains("#[derive(Clone, Default)]\n#[wasm_bindgen]"),
        "the exported class must not derive Clone/Default over the mirror directly;\n{out}"
    );
}

/// A delegating `Default` type must not get the mirror's `Default` impl too: the two would
/// collide, and the delegating one is what builds through `From<core>`.
#[test]
fn gen_struct_leaves_default_to_the_delegating_impl_for_a_convertible_default_type() {
    let typ = TypeDef {
        name: "Palette".to_string(),
        rust_path: "fixture::Palette".to_string(),
        fields: vec![FieldDef {
            name: "label".to_string(),
            ty: TypeRef::String,
            ..Default::default()
        }],
        has_default: true,
        ..Default::default()
    };

    let out = gen_struct(
        &typ,
        &mapper(),
        &[],
        "fixture",
        "Wasm",
        &AHashSet::new(),
        &[],
        true,
        "AlefPaletteData",
        &ahash::AHashMap::new(),
    );

    assert!(
        out.contains("#[doc(hidden)]\n#[derive(Clone)]\npub struct WasmAlefPaletteData {"),
        "the mirror must not derive Default here;\n{out}"
    );
    assert!(
        !out.contains("impl ::core::default::Default for WasmPalette"),
        "the delegating Default impl is emitted by gen_struct, not the mirror wrapper;\n{out}"
    );
}

/// WASM stores tagged-data-enum fields as `JsValue` and complex transparent-newtype fields as
/// `JsValue` for JS callers, but a carried skipped field must keep the core type directly so its
/// private storage, constructor init (`None`), and both conversions agree with no serde bridge.
#[test]
fn carried_skipped_tagged_enum_and_newtype_fields_use_core_types() {
    use crate::codegen::conversions::{ConversionConfig, gen_from_binding_to_core_cfg, gen_from_core_to_binding_cfg};
    use crate::core::ir::{NewtypeWrapper, NewtypeWrapperMetadata};

    let typ = TypeDef {
        name: "Options".to_string(),
        rust_path: "fixture::Options".to_string(),
        fields: vec![
            FieldDef {
                name: "label".to_string(),
                ty: TypeRef::String,
                ..Default::default()
            },
            FieldDef {
                name: "mode".to_string(),
                ty: TypeRef::Named("Mode".to_string()),
                binding_excluded: true,
                binding_exclusion_reason: Some("alef(skip)".to_string()),
                carried_core_eligible: Some(true),
                core_field_wrapper_modeled: true,
                ..Default::default()
            },
            FieldDef {
                name: "secret".to_string(),
                ty: TypeRef::String,
                binding_excluded: true,
                binding_exclusion_reason: Some("alef(skip)".to_string()),
                carried_core_eligible: Some(true),
                core_field_wrapper_modeled: true,
                newtype_wrapper: Some(NewtypeWrapper::encode_explicit(&[
                    NewtypeWrapperMetadata::transparent_string(
                        "fixture::SecretString",
                        "from_secret",
                        "expose_secret",
                        Vec::new(),
                    ),
                ])),
                ..Default::default()
            },
            FieldDef {
                name: "maybe_mode".to_string(),
                ty: TypeRef::Optional(Box::new(TypeRef::Named("Mode".to_string()))),
                binding_excluded: true,
                binding_exclusion_reason: Some("doc(hidden)".to_string()),
                carried_core_eligible: Some(true),
                core_field_wrapper_modeled: true,
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let tagged = enum_names(&["Mode"]);
    let mut core_paths = ahash::AHashMap::new();
    core_paths.insert("Mode".to_string(), "fixture::Mode".to_string());

    let declaration = gen_struct(
        &typ,
        &mapper(),
        &[],
        "fixture",
        "Wasm",
        &tagged,
        &[],
        true,
        "AlefOptionsData",
        &core_paths,
    );
    assert!(
        declaration.contains("__alef_carried_mode: Option<fixture::Mode>,"),
        "tagged enum storage must be the core enum, not JsValue: {declaration}"
    );
    assert!(
        declaration.contains("__alef_carried_secret: Option<fixture::SecretString>,"),
        "newtype storage must be the core newtype, not JsValue: {declaration}"
    );
    assert!(
        declaration.contains("__alef_carried_maybe_mode: Option<Option<fixture::Mode>>,"),
        "optional tagged enum storage must be Option<core Option<enum>>: {declaration}"
    );
    assert!(
        !declaration.contains("__alef_carried_mode: Option<JsValue>"),
        "{declaration}"
    );
    syn::parse_file(&declaration).expect("WASM mirror with carried core fields must parse");

    let constructor = gen_new_method(
        &typ,
        &mapper(),
        &[],
        "Wasm",
        &tagged,
        &AHashSet::new(),
        "AlefOptionsData",
    );
    assert!(constructor.contains("__alef_carried_mode: None"), "{constructor}");
    assert!(constructor.contains("__alef_carried_secret: None"), "{constructor}");
    assert!(constructor.contains("__alef_carried_maybe_mode: None"), "{constructor}");

    let config = ConversionConfig {
        type_name_prefix: "Wasm",
        map_uses_jsvalue: true,
        tagged_data_enum_names: Some(&tagged),
        core_type_paths: Some(&core_paths),
        ..Default::default()
    };
    let opaque = AHashSet::new();
    let from_core = gen_from_core_to_binding_cfg(&typ, "fixture", &opaque, &config);
    assert!(
        from_core.contains("__alef_carried_mode: Some(val.mode.clone())"),
        "{from_core}"
    );
    assert!(
        from_core.contains("__alef_carried_secret: Some(val.secret.clone())"),
        "{from_core}"
    );
    assert!(
        from_core.contains("__alef_carried_maybe_mode: Some(val.maybe_mode.clone())"),
        "{from_core}"
    );
    assert!(!from_core.contains("serde_wasm_bindgen"), "{from_core}");

    let to_core = gen_from_binding_to_core_cfg(&typ, "fixture", &config);
    assert!(
        to_core.contains(
            "if let Some(__alef_carried_value) = val.__alef_carried_mode { __result.mode = __alef_carried_value; }"
        ),
        "{to_core}"
    );
    assert!(
        to_core.contains(
            "if let Some(__alef_carried_value) = val.__alef_carried_secret { __result.secret = __alef_carried_value; }"
        ),
        "{to_core}"
    );
    assert!(!to_core.contains("serde_wasm_bindgen"), "{to_core}");
}

/// The binding types' `Default` is not the core's: an empty tag or string stands in for the variant
/// or value the core `Default` holds (#1538).
#[test]
fn constructor_fills_an_omitted_field_from_the_core_default() {
    let typ = TypeDef {
        name: "Config".to_string(),
        rust_path: "sample_core::Config".to_string(),
        has_default: true,
        fields: vec![
            class_field("ocr_mode", "OcrMode", false),
            FieldDef {
                name: "label".to_string(),
                ty: TypeRef::String,
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    let out = gen_new_method(
        &typ,
        &mapper(),
        &[],
        "Wasm",
        &enum_names(&["OcrMode"]),
        &AHashSet::default(),
        "ConfigData",
    );

    assert!(out.contains("ocr_mode: ocrMode.unwrap_or(defaults.ocr_mode)"), "{out}");
    assert!(out.contains("label: label.unwrap_or(defaults.label)"), "{out}");
    assert!(out.contains("let defaults = "), "{out}");
    assert!(!out.contains("unwrap_or_default()"), "{out}");
}
