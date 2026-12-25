use super::{gen_dto_method_fns, gen_opaque_instance_method, gen_static_method, gen_struct, napi_field_is_optional};
use crate::backends::napi::type_map::NapiMapper;
use crate::core::ir::{
    FieldDef, MethodDef, NewtypeWrapper, NewtypeWrapperMetadata, ParamDef, ReceiverKind, SerdeContainerConversion,
    TypeDef, TypeRef,
};

fn transparent_string_wrapper() -> String {
    NewtypeWrapper::encode_explicit(&[NewtypeWrapperMetadata::transparent_string(
        "sample_core::SecretString",
        "from",
        "into_inner",
        Vec::new(),
    )])
}

fn secret_method(name: &str) -> MethodDef {
    let wrapper = transparent_string_wrapper();
    MethodDef {
        name: name.to_owned(),
        params: vec![ParamDef {
            name: "value".to_owned(),
            ty: TypeRef::String,
            newtype_wrapper: Some(wrapper.clone()),
            ..ParamDef::default()
        }],
        return_type: TypeRef::String,
        return_newtype_wrapper: Some(wrapper),
        ..MethodDef::default()
    }
}

fn secret_owner(method: MethodDef, is_opaque: bool) -> TypeDef {
    TypeDef {
        name: "SecretStore".to_owned(),
        rust_path: "sample_core::SecretStore".to_owned(),
        methods: vec![method],
        is_opaque,
        ..TypeDef::default()
    }
}

fn napi_binding_config() -> crate::codegen::generators::RustBindingConfig<'static> {
    use crate::backends::napi::gen_bindings::NapiBackend;

    NapiBackend::binding_config("sample_core", "Js", true)
}

/// gen_struct (pub(super)) is accessible from mod.rs — smoke test via trait.
/// The actual output is tested via the integration test (gen_bindings_test.rs).
#[test]
fn struct_gen_function_exists() {}

#[test]
fn bare_serde_default_is_optional_without_optionalizing_required_sibling() {
    let llm = FieldDef {
        name: "llm".to_string(),
        ty: TypeRef::Named("LlmConfig".to_string()),
        ..Default::default()
    };
    let alt_text = FieldDef {
        name: "alt_text".to_string(),
        ty: TypeRef::Named("CaptionAltTextMode".to_string()),
        default: Some("/* serde(default) */".to_string()),
        typed_default: Some(crate::core::ir::DefaultValue::EnumVariant("Preserve".to_string())),
        ..Default::default()
    };
    let typ = TypeDef {
        name: "CaptioningConfig".to_string(),
        fields: vec![llm.clone(), alt_text.clone()],
        ..Default::default()
    };

    assert!(!napi_field_is_optional(&llm, &typ));
    assert!(napi_field_is_optional(&alt_text, &typ));

    let rendered = gen_struct(
        &typ,
        &NapiMapper::new("Js".to_string()),
        "Js",
        true,
        &ahash::AHashSet::default(),
        &[],
        &[],
        "sample_core",
        &ahash::AHashSet::default(),
        None,
        &[],
    );
    assert!(rendered.contains("pub llm: JsLlmConfig"), "{rendered}");
    assert!(
        rendered.contains("pub alt_text: Option<JsCaptionAltTextMode>"),
        "{rendered}"
    );
}

fn legacy_cell(has_default: bool) -> TypeDef {
    let fields = [
        ("content", TypeRef::String),
        ("row", TypeRef::Primitive(crate::core::ir::PrimitiveType::U32)),
        ("label", TypeRef::Optional(Box::new(TypeRef::String))),
        ("annotations", TypeRef::Vec(Box::new(TypeRef::String))),
    ]
    .into_iter()
    .map(|(name, ty)| FieldDef {
        name: name.into(),
        ty,
        ..Default::default()
    })
    .collect();
    let mut typ = TypeDef {
        name: "GridCell".into(),
        fields,
        has_default,
        ..Default::default()
    };
    typ.version.legacy_constructor_fields = vec!["content".into(), "row".into(), "label".into()];
    typ
}

#[test]
fn legacy_constructor_fields_preserve_required_napi_fields() {
    for has_default in [true, false] {
        let typ = legacy_cell(has_default);
        for (field, expected) in typ.fields.iter().zip([false, false, true, true]) {
            assert_eq!(
                napi_field_is_optional(field, &typ),
                expected,
                "{} default={has_default}",
                field.name
            );
        }
        let rendered = gen_struct(
            &typ,
            &NapiMapper::new("Js".into()),
            "Js",
            true,
            &ahash::AHashSet::default(),
            &[],
            &[],
            "sample_core",
            &ahash::AHashSet::default(),
            None,
            &[],
        );
        for expected in [
            "pub content: String",
            "pub row: u32",
            "pub label: Option<String>",
            "pub annotations: Option<Vec<String>>",
        ] {
            assert!(rendered.contains(expected), "missing {expected}: {rendered}");
        }
    }
}

#[test]
fn legacy_constructor_fields_preserve_required_napi_declarations() {
    for has_default in [true, false] {
        let api = crate::core::ir::ApiSurface {
            types: vec![legacy_cell(has_default)],
            ..Default::default()
        };
        let rendered = super::super::errors::gen_dts(
            &api,
            "Js",
            &Default::default(),
            &[],
            &Default::default(),
            &Default::default(),
            &Default::default(),
            &Default::default(),
            "sample_core",
            None,
        );
        for expected in [
            "readonly content: string",
            "readonly row: number",
            "readonly label?:",
            "readonly annotations?:",
        ] {
            assert!(rendered.contains(expected), "missing {expected}: {rendered}");
        }
    }
}

fn defaulted_legacy_cell(has_default: bool) -> TypeDef {
    let mut typ = legacy_cell(has_default);
    for field in typ.fields.iter_mut().filter(|f| f.name == "content" || f.name == "row") {
        field.default = Some("/* serde(default) */".into());
        field.typed_default = Some(crate::core::ir::DefaultValue::Empty);
    }
    typ
}

/// Recording constructor history must not turn a field that has its own default into a
/// required one; the control (`has_default = false`) keeps the recorded fields required.
#[test]
fn legacy_constructor_fields_with_defaults_stay_optional_in_napi_structs() {
    for (has_default, expected) in [(true, [true, true, true, true]), (false, [false, false, true, true])] {
        let typ = defaulted_legacy_cell(has_default);
        for (field, expected) in typ.fields.iter().zip(expected) {
            assert_eq!(
                napi_field_is_optional(field, &typ),
                expected,
                "{} default={has_default}",
                field.name
            );
        }
        let rendered = gen_struct(
            &typ,
            &NapiMapper::new("Js".into()),
            "Js",
            true,
            &ahash::AHashSet::default(),
            &[],
            &[],
            "sample_core",
            &ahash::AHashSet::default(),
            None,
            &[],
        );
        let content = if expected[0] {
            "pub content: Option<String>"
        } else {
            "pub content: String"
        };
        assert!(rendered.contains(content), "missing {content}: {rendered}");
    }
}

#[test]
fn legacy_constructor_fields_with_defaults_stay_optional_in_napi_declarations() {
    for (has_default, content, row) in [
        (true, "readonly content?:", "readonly row?:"),
        (false, "readonly content: string", "readonly row: number"),
    ] {
        let api = crate::core::ir::ApiSurface {
            types: vec![defaulted_legacy_cell(has_default)],
            ..Default::default()
        };
        let rendered = super::super::errors::gen_dts(
            &api,
            "Js",
            &Default::default(),
            &[],
            &Default::default(),
            &Default::default(),
            &Default::default(),
            &Default::default(),
            "sample_core",
            None,
        );
        for expected in [content, row, "readonly label?:", "readonly annotations?:"] {
            assert!(
                rendered.contains(expected),
                "default={has_default} missing {expected}: {rendered}"
            );
        }
    }
}

#[test]
fn default_without_legacy_constructor_keeps_optional_napi_fields() {
    let field = FieldDef {
        name: "content".into(),
        ty: TypeRef::String,
        ..Default::default()
    };
    for has_default in [false, true] {
        let owner = TypeDef {
            has_default,
            ..Default::default()
        };
        assert_eq!(napi_field_is_optional(&field, &owner), has_default);
    }
}

#[test]
fn non_enum_bare_default_preserves_required_field_shape() {
    let field = FieldDef {
        name: "quality_thresholds".to_string(),
        ty: TypeRef::Named("OcrQualityThresholds".to_string()),
        default: Some("/* serde(default) */".to_string()),
        typed_default: Some(crate::core::ir::DefaultValue::Empty),
        ..Default::default()
    };
    let typ = TypeDef {
        name: "OcrPipelineConfig".to_string(),
        fields: vec![field.clone()],
        ..Default::default()
    };

    assert!(!napi_field_is_optional(&field, &typ));
}

/// A field's `#[napi(js_name = ...)]` must come from casing policy alone, never from
/// `#[serde(rename = ...)]` on the core struct -- the two are separate name surfaces (the
/// public JS identifier vs. the JSON wire key), and `gen_dts` (this backend's `.d.ts`
/// generator) already computes the JS-visible name from casing policy only. Before this
/// fix, a field with an explicit `serde_rename` made the *compiled* binding expose that
/// wire name in JS while the generated `.d.ts` kept the camelCase name for the same field
/// from the same IR -- the artifact and its own tracked declaration disagreed.
#[test]
fn js_name_ignores_serde_rename_but_wire_rename_is_preserved() {
    let typ = TypeDef {
        name: "ChunkerConfig".to_string(),
        fields: vec![FieldDef {
            name: "max_characters".to_string(),
            serde_rename: Some("max_chars".to_string()),
            ..Default::default()
        }],
        ..Default::default()
    };
    let mapper = NapiMapper::new("Js".to_string());
    let opaque_types = ahash::AHashSet::default();
    let never_skip_cfg_field_names: Vec<String> = Vec::new();

    let out = gen_struct(
        &typ,
        &mapper,
        "Js",
        true,
        &opaque_types,
        &never_skip_cfg_field_names,
        &[],
        "sample_core",
        &ahash::AHashSet::default(),
        None,
        &[],
    );

    assert!(
        out.contains("js_name = \"maxCharacters\""),
        "js_name must use casing policy (maxCharacters), matching gen_dts's .d.ts output:\n{out}"
    );
    assert!(
        !out.contains("js_name = \"max_chars\""),
        "js_name must not bleed the wire (serde) rename into the public JS identifier:\n{out}"
    );
    assert!(
        out.contains("serde(rename = \"max_chars\")"),
        "the field's own wire rename must still reach #[serde(rename = ...)] independently:\n{out}"
    );
}

fn f64_field(name: &str) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty: TypeRef::Primitive(crate::core::ir::PrimitiveType::F64),
        ..Default::default()
    }
}

fn container_conversion() -> SerdeContainerConversion {
    SerdeContainerConversion {
        from: Some("WireShape".to_string()),
        into: Some("WireShape".to_string()),
        try_from: None,
        transparent: false,
    }
}

/// Extracts the `#[derive(...)]` line so assertions on delegation don't get fooled by
/// "serde::Deserialize" also appearing inside the delegating impl body text.
fn derive_line(rendered: &str) -> &str {
    rendered
        .lines()
        .find(|line| line.trim_start().starts_with("#[derive("))
        .expect("rendered struct has a derive line")
}

#[test]
fn delegates_deserialize_for_sound_two_field_pair_in_convertible_set() {
    let typ = TypeDef {
        name: "Point".to_string(),
        rust_path: "sample_core::Point".to_string(),
        fields: vec![f64_field("x"), f64_field("y")],
        is_opaque: false,
        has_serde: true,
        serde_container_conversion: container_conversion(),
        ..Default::default()
    };
    let mapper = NapiMapper::new("Js".to_string());
    let opaque_types = ahash::AHashSet::default();
    let never_skip_cfg_field_names: Vec<String> = Vec::new();
    let convertible: ahash::AHashSet<String> = ["Point".to_string()].into_iter().collect();

    let out = gen_struct(
        &typ,
        &mapper,
        "Js",
        true,
        &opaque_types,
        &never_skip_cfg_field_names,
        &[],
        "sample_core",
        &convertible,
        None,
        &[],
    );

    assert!(
        !derive_line(&out).contains("serde::Deserialize"),
        "derive line must drop Deserialize when delegating: {out}"
    );
    assert!(
        out.contains("impl<'de> serde::Deserialize<'de> for JsPoint {"),
        "expected a delegating Deserialize impl in: {out}"
    );
    assert!(
        out.contains("<sample_core::Point as serde::Deserialize>::deserialize(deserializer).map(Into::into)"),
        "delegating impl must read the core type: {out}"
    );
}

#[test]
fn keeps_derive_when_type_not_confirmed_in_convertible_set() {
    // Sound fields and a real container conversion, but the caller never proved a matching
    // `From<core::Type>` impl will exist for this run (empty convertible set) -- must NOT
    // delegate, since `.into()` would call a `From` impl that might not be emitted.
    let typ = TypeDef {
        name: "Point".to_string(),
        rust_path: "sample_core::Point".to_string(),
        fields: vec![f64_field("x"), f64_field("y")],
        is_opaque: false,
        has_serde: true,
        serde_container_conversion: container_conversion(),
        ..Default::default()
    };
    let mapper = NapiMapper::new("Js".to_string());
    let opaque_types = ahash::AHashSet::default();
    let never_skip_cfg_field_names: Vec<String> = Vec::new();

    let out = gen_struct(
        &typ,
        &mapper,
        "Js",
        true,
        &opaque_types,
        &never_skip_cfg_field_names,
        &[],
        "sample_core",
        &ahash::AHashSet::default(),
        None,
        &[],
    );

    assert!(derive_line(&out).contains("serde::Deserialize"));
    assert!(!out.contains("impl<'de> serde::Deserialize<'de> for JsPoint"));
}

#[test]
fn keeps_derive_when_unsound_opaque_field() {
    let typ = TypeDef {
        name: "Wrapper".to_string(),
        rust_path: "sample_core::Wrapper".to_string(),
        fields: vec![FieldDef {
            name: "handle".to_string(),
            ty: TypeRef::Named("OpaqueHandle".to_string()),
            ..Default::default()
        }],
        is_opaque: false,
        has_serde: true,
        serde_container_conversion: container_conversion(),
        ..Default::default()
    };
    let mapper = NapiMapper::new("Js".to_string());
    let opaque_types: ahash::AHashSet<String> = ["OpaqueHandle".to_string()].into_iter().collect();
    let never_skip_cfg_field_names: Vec<String> = Vec::new();
    let convertible: ahash::AHashSet<String> = ["Wrapper".to_string()].into_iter().collect();

    let out = gen_struct(
        &typ,
        &mapper,
        "Js",
        true,
        &opaque_types,
        &never_skip_cfg_field_names,
        &[],
        "sample_core",
        &convertible,
        None,
        &[],
    );

    // Falls back to the derived, field-by-field Deserialize -- the existing
    // SerdeContainerConversionUnsupported diagnostic keeps naming the real gap here.
    assert!(derive_line(&out).contains("serde::Deserialize"));
    assert!(!out.contains("impl<'de> serde::Deserialize<'de> for JsWrapper"));
}

/// The node mirror drops every per-field `#[serde(default)]` the core struct carries, so
/// `JSON.parse`-shaped partial objects that the core type accepts are rejected at the binding.
/// Asserted on the rendered struct, not on the predicate.
#[test]
fn delegates_deserialize_for_field_with_serde_default() {
    let typ = TypeDef {
        name: "ExtractionConfig".to_string(),
        rust_path: "sample_core::ExtractionConfig".to_string(),
        fields: vec![
            f64_field("threshold"),
            FieldDef {
                default: Some("/* serde(default) */".to_string()),
                ..f64_field("timeout")
            },
        ],
        is_opaque: false,
        has_serde: true,
        ..Default::default()
    };
    let mapper = NapiMapper::new("Js".to_string());
    let never_skip_cfg_field_names: Vec<String> = Vec::new();
    let convertible: ahash::AHashSet<String> = ["ExtractionConfig".to_string()].into_iter().collect();

    let out = gen_struct(
        &typ,
        &mapper,
        "Js",
        true,
        &ahash::AHashSet::default(),
        &never_skip_cfg_field_names,
        &[],
        "sample_core",
        &convertible,
        None,
        &[],
    );

    assert!(
        !derive_line(&out).contains("serde::Deserialize"),
        "a derived Deserialize drops the field's serde(default): {out}"
    );
    assert!(
        out.contains("impl<'de> serde::Deserialize<'de> for JsExtractionConfig {"),
        "expected a delegating Deserialize impl in: {out}"
    );
    assert!(
        out.contains(
            "<sample_core::ExtractionConfig as serde::Deserialize>::deserialize(deserializer).map(Into::into)"
        ),
        "delegation must read the core type: {out}"
    );
}

/// Positive control: nothing about this struct disagrees with the derived, field-by-field
/// `Deserialize`, so it must keep deriving and must NOT gain a delegating impl.
#[test]
fn keeps_derive_for_struct_with_no_unreproducible_serde_attrs() {
    let typ = TypeDef {
        name: "Point".to_string(),
        rust_path: "sample_core::Point".to_string(),
        fields: vec![f64_field("x"), f64_field("y")],
        is_opaque: false,
        has_serde: true,
        ..Default::default()
    };
    let mapper = NapiMapper::new("Js".to_string());
    let never_skip_cfg_field_names: Vec<String> = Vec::new();
    let convertible: ahash::AHashSet<String> = ["Point".to_string()].into_iter().collect();

    let out = gen_struct(
        &typ,
        &mapper,
        "Js",
        true,
        &ahash::AHashSet::default(),
        &never_skip_cfg_field_names,
        &[],
        "sample_core",
        &convertible,
        None,
        &[],
    );

    assert!(derive_line(&out).contains("serde::Deserialize"), "{out}");
    assert!(!out.contains("impl<'de> serde::Deserialize<'de> for JsPoint"), "{out}");
}

/// The napi prelude puts its own one-parameter `Result<T> = Result<T, napi::Error>` alias in
/// scope in every generated node binding, so an unqualified `Result<Self, D::Error>` in the
/// delegating impl resolves to `napi::Result` and the signature stops matching
/// `serde::Deserialize`. This produced 174 compile errors (58 delegating impls x E0053/E0277/
/// E0308) in a real consumer the first time this backend emitted the impl at all. The return
/// type must be spelled absolutely. ~keep
#[test]
fn delegating_deserialize_return_type_is_immune_to_the_napi_result_alias() {
    let typ = TypeDef {
        name: "ChatRequest".to_string(),
        rust_path: "sample_core::ChatRequest".to_string(),
        fields: vec![FieldDef {
            default: Some("/* serde(default) */".to_string()),
            ..f64_field("temperature")
        }],
        is_opaque: false,
        has_serde: true,
        ..Default::default()
    };
    let mapper = NapiMapper::new("Js".to_string());
    let never_skip_cfg_field_names: Vec<String> = Vec::new();
    let convertible: ahash::AHashSet<String> = ["ChatRequest".to_string()].into_iter().collect();

    let out = gen_struct(
        &typ,
        &mapper,
        "Js",
        true,
        &ahash::AHashSet::default(),
        &never_skip_cfg_field_names,
        &[],
        "sample_core",
        &convertible,
        None,
        &[],
    );

    assert!(
        out.contains("fn deserialize<D>(deserializer: D) -> ::core::result::Result<Self, D::Error>"),
        "the delegating impl's return type must not be resolvable to napi's `Result` alias: {out}"
    );
}

#[test]
fn napi_instance_transparent_string_method_converts_both_boundaries() {
    let mut method = secret_method("replace_secret");
    method.receiver = Some(ReceiverKind::RefMut);
    let owner = secret_owner(method.clone(), true);
    let mapper = NapiMapper::new("Js".to_owned());
    let opaque_types = [owner.name.clone()].into_iter().collect();

    let output = gen_opaque_instance_method(
        &method,
        &mapper,
        &owner,
        &napi_binding_config(),
        &opaque_types,
        "Js",
        &Default::default(),
        &Default::default(),
        (&Default::default(), &Default::default()),
        &Default::default(),
        &Default::default(),
        None,
    );

    assert!(
        output.contains("replace_secret(sample_core::SecretString::from(value))"),
        "instance input must construct the wrapper:\n{output}"
    );
    assert!(
        output.contains("into_inner()"),
        "instance return must consume the wrapper:\n{output}"
    );
}

#[test]
fn napi_static_async_and_fallible_transparent_string_methods_convert_both_boundaries() {
    let mapper = NapiMapper::new("Js".to_owned());
    let opaque_types = ahash::AHashSet::default();
    let mutex_types = ahash::AHashSet::default();

    for (name, is_async, error_type) in [
        ("replace_async", true, None),
        ("replace_fallible", false, Some("sample_core::Error".to_owned())),
    ] {
        let mut method = secret_method(name);
        method.is_static = true;
        method.is_async = is_async;
        method.error_type = error_type;
        method.params[0].is_ref = name == "replace_fallible";
        let owner = secret_owner(method.clone(), true);
        let output = gen_static_method(
            &method,
            &mapper,
            &owner,
            (&napi_binding_config(), None),
            &opaque_types,
            "Js",
            (&mutex_types, &ahash::AHashSet::new()),
        );

        assert!(
            output.contains("sample_core::SecretString::from(value)"),
            "{name} input must construct the wrapper:\n{output}"
        );
        assert!(
            output.contains("into_inner()"),
            "{name} return must consume the wrapper:\n{output}"
        );
        if method.params[0].is_ref {
            let declaration = output.find("let value_newtype").expect("wrapper local declaration");
            let call = output
                .find("replace_fallible(&value_newtype)")
                .expect("wrapper local borrow");
            assert!(
                declaration < call,
                "static wrapper local must be declared before it is borrowed:\n{output}"
            );
        }
    }
}

#[test]
fn napi_dto_instance_wither_declares_borrowed_wrapper_local_before_use() {
    let mut method = secret_method("with_secret");
    method.receiver = Some(ReceiverKind::Ref);
    method.params[0].is_ref = true;
    method.return_type = TypeRef::Named("SecretStore".to_owned());
    method.return_newtype_wrapper = None;
    let owner = secret_owner(method, false);
    let output = gen_dto_method_fns(
        &owner,
        &NapiMapper::new("Js".to_owned()),
        &napi_binding_config(),
        &ahash::AHashSet::default(),
        "Js",
        &ahash::AHashSet::default(),
        &crate::core::ir::ApiSurface::default(),
    );

    let declaration = output.find("let value_newtype").expect("wrapper local declaration");
    let call = output
        .find("with_secret(&value_newtype)")
        .expect("wrapper local borrow");
    assert!(
        declaration < call,
        "wrapper local must be declared before the wither borrows it:\n{output}"
    );
}

mod legacy_constructor_runtime;

mod container_default_tests;

#[test]
fn napi_instance_method_borrows_an_opaque_class_argument() {
    let mut method = secret_method("use_tree");
    method.receiver = Some(ReceiverKind::RefMut);
    method.params[0].ty = TypeRef::Named("Tree".into());
    method.params[0].is_ref = true;
    method.params[0].newtype_wrapper = None;
    let owner = secret_owner(method.clone(), true);
    let opaque_types = [owner.name.clone(), "Tree".into()].into_iter().collect();

    let output = gen_opaque_instance_method(
        &method,
        &NapiMapper::new("Js".into()),
        &owner,
        &napi_binding_config(),
        &opaque_types,
        "Js",
        &Default::default(),
        &Default::default(),
        (&Default::default(), &Default::default()),
        &Default::default(),
        &Default::default(),
        None,
    );

    assert!(output.contains("value: &JsTree"), "{output}");
    assert!(output.contains("use_tree(value.inner.as_ref())"), "{output}");
}

/// `napi::bindgen_prelude::Float32Array` is neither `Clone`, `Default` nor serde, so a struct
/// with a `Vec<f32>` field must not derive those traits: it needs hand-written `Clone`/`Default`
/// and a serde adapter per field shape. Before this change the field was `Vec<f64>`, which derived
/// all three, and the generated `.d.ts` declared `Array<number>`.
#[test]
fn float32_vec_fields_get_manual_clone_default_and_serde_adapters() {
    let f32_vec = || TypeRef::Vec(Box::new(TypeRef::Primitive(crate::core::ir::PrimitiveType::F32)));
    let typ = TypeDef {
        name: "Floats".to_string(),
        fields: vec![
            FieldDef {
                name: "embedding".to_string(),
                ty: f32_vec(),
                ..Default::default()
            },
            FieldDef {
                name: "maybe_embedding".to_string(),
                ty: f32_vec(),
                optional: true,
                ..Default::default()
            },
            FieldDef {
                name: "batched".to_string(),
                ty: TypeRef::Vec(Box::new(f32_vec())),
                ..Default::default()
            },
            FieldDef {
                name: "maybe_batched".to_string(),
                ty: TypeRef::Vec(Box::new(f32_vec())),
                optional: true,
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    let rendered = gen_struct(
        &typ,
        &NapiMapper::new("Js".to_string()),
        "Js",
        true,
        &ahash::AHashSet::default(),
        &[],
        &[],
        "sample_core",
        &ahash::AHashSet::default(),
        None,
        &[],
    );

    assert!(
        rendered.contains("pub embedding: napi::bindgen_prelude::Float32Array"),
        "the required field must be a Float32Array:\n{rendered}"
    );
    assert!(
        rendered.contains("pub maybe_embedding: Option<napi::bindgen_prelude::Float32Array>"),
        "the optional field must be Option<Float32Array>:\n{rendered}"
    );
    assert!(
        rendered.contains("pub batched: Vec<napi::bindgen_prelude::Float32Array>"),
        "the nested field must be Vec<Float32Array>:\n{rendered}"
    );
    assert!(
        rendered.contains("pub maybe_batched: Option<Vec<napi::bindgen_prelude::Float32Array>>"),
        "an optional nested field must be Option<Vec<Float32Array>>:\n{rendered}"
    );
    assert!(
        !rendered.contains("derive(Clone, Default"),
        "Float32Array cannot be derived Clone/Default:\n{rendered}"
    );
    assert!(
        rendered.contains("impl Clone for JsFloats")
            && rendered.contains("embedding: napi::bindgen_prelude::Float32Array::new(self.embedding.to_vec())"),
        "a manual Clone must copy the typed array's elements:\n{rendered}"
    );
    assert!(
        rendered.contains("impl Default for JsFloats")
            && rendered.contains("embedding: napi::bindgen_prelude::Float32Array::new(Vec::new())"),
        "a manual Default must build an empty typed array:\n{rendered}"
    );
    assert!(
        rendered.contains(r#"#[serde(with = "crate::alef_float32_array_serde")]"#),
        "a required Float32Array field needs the direct serde adapter:\n{rendered}"
    );
    assert!(
        rendered.contains(r#"#[serde(with = "crate::alef_optional_float32_array_serde")]"#),
        "an optional Float32Array field needs the optional serde adapter:\n{rendered}"
    );
    assert!(
        rendered.contains(r#"#[serde(with = "crate::alef_vec_float32_array_serde")]"#),
        "a Vec<Float32Array> field needs the vec serde adapter:\n{rendered}"
    );
    assert!(
        rendered.contains(r#"#[serde(with = "crate::alef_optional_vec_float32_array_serde")]"#),
        "an optional Vec<Float32Array> field needs the optional-vec serde adapter:\n{rendered}"
    );
}

/// NAPI normally rewrites 64-bit integers into validating wrappers and tagged data enums into
/// `JsValue`/binding conversions. A carried skipped field stores the core type directly, so it
/// must bypass those bindings: its private storage uses the core `u64`/`i64`/core-enum type and
/// both conversions move the value without casts or serde wrappers.
#[test]
fn carried_skipped_fields_use_core_types_not_napi_boundary_rewrites() {
    use crate::backends::napi::gen_bindings::containers::ContainerContext;
    use crate::codegen::conversions::ConversionConfig;
    use crate::core::ir::{ApiSurface, EnumDef, EnumVariant, PrimitiveType};

    let mode = EnumDef {
        name: "Mode".to_string(),
        rust_path: "sample_core::Mode".to_string(),
        serde_tag: Some("kind".to_string()),
        is_clone: true,
        variants: vec![EnumVariant {
            name: "Text".to_string(),
            fields: vec![FieldDef {
                name: "text".to_string(),
                ty: TypeRef::String,
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    };
    let typ = TypeDef {
        name: "Options".to_string(),
        rust_path: "sample_core::Options".to_string(),
        is_clone: true,
        fields: vec![
            FieldDef {
                name: "label".to_string(),
                ty: TypeRef::String,
                ..Default::default()
            },
            FieldDef {
                name: "limit".to_string(),
                ty: TypeRef::Primitive(PrimitiveType::U64),
                binding_excluded: true,
                binding_exclusion_reason: Some("alef(skip)".to_string()),
                carried_core_eligible: Some(true),
                core_field_wrapper_modeled: true,
                ..Default::default()
            },
            FieldDef {
                name: "offset".to_string(),
                ty: TypeRef::Primitive(PrimitiveType::I64),
                binding_excluded: true,
                binding_exclusion_reason: Some("alef(skip)".to_string()),
                carried_core_eligible: Some(true),
                core_field_wrapper_modeled: true,
                ..Default::default()
            },
            FieldDef {
                name: "mode".to_string(),
                ty: TypeRef::Named("Mode".to_string()),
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
    let api = ApiSurface {
        types: vec![typ.clone()],
        enums: vec![mode],
        ..Default::default()
    };
    let containers = ContainerContext::new(&api, "sample_core");
    let binding_type = containers.binding_type(&typ);
    let limit = binding_type
        .fields
        .iter()
        .find(|field| field.name == "limit")
        .expect("limit field");
    assert!(
        matches!(limit.ty, TypeRef::Primitive(PrimitiveType::U64)),
        "ContainerContext::binding_type must not rewrite carried fields into NAPI wrappers: {:?}",
        limit.ty
    );

    let rendered = gen_struct(
        &binding_type,
        &NapiMapper::new("Js".to_string()),
        "Js",
        true,
        &ahash::AHashSet::default(),
        &[],
        &api.enums,
        "sample_core",
        &ahash::AHashSet::default(),
        None,
        &api.types,
    );
    assert!(rendered.contains("__alef_carried_limit: Option<u64>,"), "{rendered}");
    assert!(rendered.contains("__alef_carried_offset: Option<i64>,"), "{rendered}");
    assert!(
        rendered.contains("__alef_carried_mode: Option<Option<sample_core::Mode>>,"),
        "{rendered}"
    );
    assert!(!rendered.contains("AlefNapiUint64"), "{rendered}");
    assert!(!rendered.contains("AlefNapiInt64"), "{rendered}");
    assert!(!rendered.contains("JsMode"), "{rendered}");
    assert!(
        rendered.contains("impl napi::bindgen_prelude::ToNapiValue for JsOptions"),
        "carried struct must use the manual NAPI object bridge:\n{rendered}"
    );
    assert!(
        rendered.contains("impl napi::bindgen_prelude::FromNapiValue for JsOptions"),
        "{rendered}"
    );
    assert!(
        rendered.contains("__alef_carried_limit: None,"),
        "JS-constructed bindings must initialize private carry storage to None:\n{rendered}"
    );
    assert!(
        rendered.contains("__alef_carried_state_JsOptions")
            && rendered.contains(
                "<napi::bindgen_prelude::External<__AlefCarriedJsOptions> as napi::bindgen_prelude::ToNapiValue>"
            )
            && rendered.contains("napi::sys::napi_define_properties")
            && rendered.contains(
                "<napi::bindgen_prelude::ExternalRef<__AlefCarriedJsOptions> as napi::bindgen_prelude::FromNapiValue>"
            ),
        "carried state must travel through a hidden external property keyed by binding identity:\n{rendered}"
    );
    syn::parse_file(&rendered).expect("NAPI struct with carried fields must be valid Rust");

    let config = ConversionConfig {
        type_name_prefix: "Js",
        cast_large_ints_to_i64: true,
        optionalize_defaults: true,
        optionalize_bare_field_defaults: true,
        json_as_value: true,
        ..Default::default()
    };
    let opaque_types = ahash::AHashSet::default();
    let from_core = containers.gen_from_core_to_binding(&typ, "sample_core", &opaque_types, &config);
    assert!(
        from_core.contains("__alef_carried_limit: Some(val.limit.clone())"),
        "{from_core}"
    );
    assert!(
        from_core.contains("__alef_carried_offset: Some(val.offset.clone())"),
        "{from_core}"
    );
    assert!(
        from_core.contains("__alef_carried_mode: Some(val.mode.clone())"),
        "{from_core}"
    );
    assert!(!from_core.contains("AlefNapiUint64"), "{from_core}");
    assert!(!from_core.contains("AlefNapiInt64"), "{from_core}");
    assert!(!from_core.contains("serde_json"), "{from_core}");

    let to_core = containers.gen_from_binding_to_core(&typ, "sample_core", &config);
    assert!(
        to_core.contains(
            "if let Some(__alef_carried_value) = val.__alef_carried_limit { __result.limit = __alef_carried_value; }"
        ),
        "{to_core}"
    );
    assert!(
        to_core.contains(
            "if let Some(__alef_carried_value) = val.__alef_carried_mode { __result.mode = __alef_carried_value; }"
        ),
        "{to_core}"
    );
    assert!(!to_core.contains("AlefNapiUint64"), "{to_core}");
    assert!(!to_core.contains("serde_json"), "{to_core}");
}

#[test]
fn carried_state_property_name_is_a_c_string_literal() {
    let rendered = super::gen_napi_manual_object_impls(
        &TypeDef {
            name: "Options".to_string(),
            ..TypeDef::default()
        },
        "Js",
        "__AlefDtoJsOptions",
        &[],
        &[("__alef_carried_limit".to_string(), "Option<u64>".to_string())],
    );

    assert!(
        rendered.contains("c\"__alef_carried_state_JsOptions\".as_ptr()"),
        "{rendered}"
    );
    assert!(!rendered.contains("\\0\""), "{rendered}");
}
