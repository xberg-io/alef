//! Field-conversion rewrite, default-seed and promoted-parameter coverage, split from tests.rs.

#[allow(unused_imports)]
use super::tests::*;
use super::*;

#[test]
fn field_conversion_replacement_requires_exactly_one_emitted_form() {
    let initializer = "        Self {\n            credential: stale,\n        }\n";
    let replaced = replace_field_conversion(initializer, "credential", "credential", "converted")
        .expect("one initializer must be replaced");
    assert!(replaced.contains("credential: converted,"), "{replaced}");
    assert!(!replaced.contains("credential: stale,"), "{replaced}");

    let assignment = "        let mut __result = Config::default();\n        __result.credential = stale;\n";
    let replaced = replace_field_conversion(assignment, "credential", "credential", "converted")
        .expect("one default-seeded assignment must be replaced");
    assert!(replaced.contains("__result.credential = converted;"), "{replaced}");
    assert!(!replaced.contains("__result.credential = stale;"), "{replaced}");

    assert_eq!(
        replace_field_conversion("Self { other: stale }\n", "credential", "credential", "converted"),
        None
    );
    assert_eq!(
        replace_field_conversion("__result.credential = stale", "credential", "credential", "converted"),
        None
    );
    assert_eq!(
        replace_field_conversion(
            "            credential: first,\n            credential: second,\n",
            "credential",
            "credential",
            "converted",
        ),
        None
    );
    assert_eq!(
        replace_field_conversion(
            "Self::new(val.credential, val.credential,)",
            "credential",
            "credential",
            "converted"
        ),
        None
    );
}

#[test]
fn field_conversion_replacement_respects_expression_boundaries() {
    let cases = [
        (
            "compact initializer",
            "Self { credential: stale, other: keep }",
            "Self { credential: converted, other: keep }",
        ),
        (
            "compact assignment",
            "let mut out = Config::default(); __result.credential = stale; __result.other = keep;",
            "let mut out = Config::default(); __result.credential = converted; __result.other = keep;",
        ),
        (
            "nested delimiters",
            "Self { credential: call((a, b), [c, d], Thing { x: 1, y: 2 }), other: keep }",
            "Self { credential: converted, other: keep }",
        ),
        (
            "quoted terminators",
            r#"Self { credential: call("a,;\"quoted\""), other: keep }"#,
            "Self { credential: converted, other: keep }",
        ),
        (
            "generic comma",
            "Self { credential: values.collect::<HashMap<_, _>>(), other: keep }",
            "Self { credential: converted, other: keep }",
        ),
        (
            "field-name suffix collision",
            "Self { credential: stale, nested_credential: keep }",
            "Self { credential: converted, nested_credential: keep }",
        ),
    ];

    for (case_name, input, expected) in cases {
        assert_eq!(
            replace_field_conversion(input, "credential", "credential", "converted").as_deref(),
            Some(expected),
            "{case_name}"
        );
    }
}

#[test]
fn non_flattened_optional_boxed_wrapper_keeps_shared_conversions() {
    let typ = TypeDef {
        name: "Config".to_string(),
        rust_path: "toolkit::Config".to_string(),
        fields: vec![FieldDef {
            name: "secret".to_string(),
            ty: TypeRef::String,
            optional: true,
            is_boxed: true,
            newtype_wrapper: Some(wrapper_with_operations(
                vec![NewtypeContainer::Optional],
                "new_secret",
                "expose_secret",
            )),
            ..FieldDef::default()
        }],
        ..TypeDef::default()
    };
    let config = crate::codegen::conversions::ConversionConfig::default();
    let shared_to_core = crate::codegen::conversions::gen_from_binding_to_core_cfg(&typ, "toolkit", &config);
    assert_eq!(
        rewrite_binding_to_core_fields(shared_to_core.clone(), &typ, &config, false),
        shared_to_core
    );

    let shared_from_core =
        crate::codegen::conversions::gen_from_core_to_binding_cfg(&typ, "toolkit", &ahash::AHashSet::new(), &config);
    assert_eq!(
        rewrite_core_to_binding_fields(shared_from_core.clone(), &typ, &config),
        shared_from_core
    );
}

#[test]
fn field_rewrite_preserves_default_seed_and_binding_exclusions() {
    let typ = TypeDef {
        name: "Config".to_string(),
        rust_path: "toolkit::Config".to_string(),
        has_default: true,
        fields: vec![
            FieldDef {
                name: "credential".to_string(),
                ty: TypeRef::Optional(Box::new(TypeRef::String)),
                optional: true,
                newtype_wrapper: Some(wrapper(vec![NewtypeContainer::Optional, NewtypeContainer::Optional])),
                ..FieldDef::default()
            },
            FieldDef {
                name: "hidden".to_string(),
                ty: TypeRef::Optional(Box::new(TypeRef::String)),
                optional: true,
                binding_excluded: true,
                newtype_wrapper: Some(wrapper(vec![NewtypeContainer::Optional, NewtypeContainer::Optional])),
                ..FieldDef::default()
            },
            FieldDef {
                name: "timeout".to_string(),
                ty: TypeRef::Duration,
                ..FieldDef::default()
            },
        ],
        ..TypeDef::default()
    };
    let config = crate::codegen::conversions::ConversionConfig {
        option_duration_on_defaults: true,
        ..Default::default()
    };
    let to_core = rewrite_binding_to_core_fields(
        crate::codegen::conversions::gen_from_binding_to_core_cfg(&typ, "toolkit", &config),
        &typ,
        &config,
        false,
    );
    assert!(to_core.contains("__result.credential ="), "{to_core}");
    assert!(to_core.contains(".map(toolkit::SecretString::from)"), "{to_core}");
    assert!(
        to_core.contains("let mut __result = toolkit::Config::default()"),
        "{to_core}"
    );
    assert!(!to_core.contains("(value).map(|value|"), "{to_core}");
    assert!(!to_core.contains("hidden:"), "{to_core}");

    let from_core = rewrite_core_to_binding_fields(
        crate::codegen::conversions::gen_from_core_to_binding_cfg(&typ, "toolkit", &ahash::AHashSet::new(), &config),
        &typ,
        &config,
    );
    assert!(from_core.contains("credential:"), "{from_core}");
    assert!(from_core.contains("into_inner()"), "{from_core}");
    assert!(!from_core.contains("hidden:"), "{from_core}");
}

#[test]
fn scalar_wrapper_param_borrows_the_constructed_value() {
    let param = ParamDef {
        name: "value".to_string(),
        ty: TypeRef::String,
        is_ref: true,
        newtype_wrapper: Some(wrapper(vec![])),
        ..ParamDef::default()
    };
    assert_eq!(
        converted_param(&param, false, 0),
        Some((
            "let __alef_wrapper_arg_0 = toolkit::SecretString::from(value);\n        ".to_string(),
            "&__alef_wrapper_arg_0".to_string()
        ))
    );
}

#[test]
fn promoted_wrapper_param_unwraps_the_required_binding_value() {
    let params = vec![
        ParamDef {
            name: "optional".to_string(),
            ty: TypeRef::String,
            optional: true,
            ..ParamDef::default()
        },
        ParamDef {
            name: "required".to_string(),
            ty: TypeRef::String,
            is_ref: true,
            newtype_wrapper: Some(wrapper(vec![])),
            ..ParamDef::default()
        },
    ];
    let (bindings, args) = converted_call_args(&params, &ahash::AHashSet::new());
    assert!(
        bindings.contains("SecretString::from(required.expect(\"'required' is required\"))"),
        "{bindings}"
    );
    assert_eq!(args, "optional, &__alef_wrapper_arg_1");
}

#[test]
fn adapter_preserves_plain_fallible_and_async_return_handling() {
    let (typ, method) = optional_map_method();
    let plain = adapter(&typ, &method).expect("plain adapter");
    assert!(plain.contains("let __alef_wrapper_arg_0"), "{plain}");
    assert!(plain.ends_with("__alef_wrapper_arg_0.as_ref())"), "{plain}");
    let mut fallible = method.clone();
    fallible.error_type = Some("toolkit::Error".to_string());
    let fallible = adapter(&typ, &fallible).expect("fallible adapter");
    assert!(fallible.contains("PyRuntimeError::new_err"), "{fallible}");
    assert!(fallible.ends_with("Ok(result)"), "{fallible}");
    let mut asynchronous = method;
    asynchronous.is_async = true;
    let asynchronous = adapter(&typ, &asynchronous).expect("async adapter");
    assert!(asynchronous.contains("future_into_py(py, async move"), "{asynchronous}");
    assert!(asynchronous.contains(".await;"), "{asynchronous}");
}

#[test]
fn adapter_unwraps_explicit_wrapper_returns() {
    let (typ, mut method) = optional_map_method();
    method.return_type = TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String));
    method.return_newtype_wrapper = Some(wrapper(vec![NewtypeContainer::MapValue]));
    let output = adapter(&typ, &method).expect("wrapper-return adapter");
    assert!(output.contains("(value).into_inner()"), "{output}");
}

#[test]
fn adapter_materializes_borrowed_wrapper_returns_before_unwrapping() {
    let (typ, mut method) = optional_map_method();
    method.return_type = TypeRef::String;
    method.return_newtype_wrapper = Some(wrapper(vec![]));
    method.returns_ref = true;
    let output = adapter(&typ, &method).expect("borrowed wrapper-return adapter");
    assert!(output.contains("(core_self.optional_secret_map("), "{output}");
    assert!(output.contains(").clone()).into_inner()"), "{output}");
    method.returns_ref = false;
    method.returns_cow = true;
    let output = adapter(&typ, &method).expect("cow wrapper-return adapter");
    assert!(output.contains(").into_owned()).into_inner()"), "{output}");
}

#[test]
fn adapter_uses_the_core_type_path_for_static_methods() {
    let (typ, mut method) = optional_map_method();
    method.is_static = true;
    method.receiver = None;
    let output = adapter(&typ, &method).expect("static adapter");
    assert!(output.contains("toolkit::Segment::optional_secret_map"), "{output}");
    assert!(!output.contains("let core_self"), "{output}");
}

#[test]
fn adapter_rejects_sanitized_methods_and_params() {
    let (typ, mut method) = optional_map_method();
    method.sanitized = true;
    assert_eq!(adapter(&typ, &method), None);
    method.sanitized = false;
    method.params[0].sanitized = true;
    assert_eq!(adapter(&typ, &method), None);
}

#[test]
fn adapter_preserves_non_trait_ref_mut_writeback_with_stable_wrapper_locals() {
    let (typ, mut method) = optional_map_method();
    method.receiver = Some(ReceiverKind::RefMut);
    method.params[0].is_mut = true;
    let output = adapter(&typ, &method).expect("functional ref-mut adapter");
    assert!(output.contains("let mut __alef_wrapper_arg_0"), "{output}");
    assert!(output.contains("__alef_wrapper_arg_0.as_mut()"), "{output}");
    assert!(output.ends_with("core_self.into()"), "{output}");
}

fn byte_map_field(name: &str, ty: TypeRef, optional: bool) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        optional,
        ..Default::default()
    }
}

fn byte_map_type() -> TypeDef {
    let string = || Box::new(TypeRef::String);
    let bytes = || Box::new(TypeRef::Bytes);
    TypeDef {
        name: "OcrConfig".to_string(),
        rust_path: "core::OcrConfig".to_string(),
        has_serde: true,
        fields: vec![
            byte_map_field("plain", TypeRef::Map(string(), bytes()), false),
            byte_map_field("tessdata_bytes", TypeRef::Map(string(), bytes()), true),
            byte_map_field(
                "fallback",
                TypeRef::Map(string(), Box::new(TypeRef::Optional(bytes()))),
                true,
            ),
            byte_map_field(
                "nested",
                TypeRef::Map(string(), Box::new(TypeRef::Map(string(), bytes()))),
                false,
            ),
            byte_map_field("files", TypeRef::Vec(Box::new(TypeRef::Map(string(), bytes()))), false),
        ],
        ..Default::default()
    }
}

/// #1073: every map value is an `AlefPyBytes` in the PyO3 binding, so a raw `v` leaves the core
/// `HashMap<String, Vec<u8>>` unbuildable. The byte decode must happen at every nesting depth,
/// including an optional map value.
#[test]
fn byte_map_values_decode_at_every_nesting_depth() {
    let typ = byte_map_type();
    let field = |name: &str| typ.fields.iter().find(|field| field.name == name).unwrap();

    assert_eq!(
        bytes_field_conversion_expr(field("plain"), "val.plain").as_deref(),
        Some("val.plain.into_iter().map(|(k, v)| (k, v.into())).collect()")
    );
    assert_eq!(
        bytes_field_conversion_expr(field("tessdata_bytes"), "val.tessdata_bytes").as_deref(),
        Some("val.tessdata_bytes.map(|m| m.into_iter().map(|(k, v)| (k, v.into())).collect())")
    );
    assert_eq!(
        bytes_field_conversion_expr(field("fallback"), "val.fallback").as_deref(),
        Some("val.fallback.map(|m| m.into_iter().map(|(k, v)| (k, v.map(Into::into))).collect())")
    );
    assert_eq!(
        bytes_field_conversion_expr(field("nested"), "val.nested").as_deref(),
        Some("val.nested.into_iter().map(|(k, v)| (k, v.into_iter().map(|(k, v)| (k, v.into())).collect())).collect()")
    );
    assert_eq!(
        bytes_field_conversion_expr(field("files"), "val.files").as_deref(),
        Some("val.files.into_iter().map(|v| v.into_iter().map(|(k, v)| (k, v.into())).collect()).collect()")
    );
}

/// The owned `From<Binding>` fallback (`val.x.into_iter().collect()`) and the `From<&Binding>`
/// clone rewrite both go through `rewrite_binding_to_core_fields`; both must decode values.
#[test]
fn from_conversions_rewrite_map_byte_values() {
    let typ = byte_map_type();
    let cfg = crate::codegen::conversions::ConversionConfig::default();
    let owned = "impl From<OcrConfig> for core::OcrConfig {\n    fn from(val: OcrConfig) -> Self {\n        Self {\n            plain: val.plain.into_iter().collect(),\n            tessdata_bytes: val.tessdata_bytes,\n            fallback: val.fallback,\n            nested: val.nested.into_iter().collect(),\n            files: val.files.into_iter().collect(),\n        }\n    }\n}\n";
    let rewritten = rewrite_binding_to_core_fields(owned.to_string(), &typ, &cfg, false);
    assert!(
        rewritten.contains("plain: val.plain.into_iter().map(|(k, v)| (k, v.into())).collect()"),
        "{rewritten}"
    );
    assert!(
        rewritten.contains("tessdata_bytes: val.tessdata_bytes.map(|m| m.into_iter()"),
        "{rewritten}"
    );
    assert!(
        rewritten.contains("fallback: val.fallback.map(|m| m.into_iter()"),
        "{rewritten}"
    );
    assert!(rewritten.contains("v.map(Into::into)"), "{rewritten}");
    assert!(
        !rewritten.contains("tessdata_bytes: val.tessdata_bytes,"),
        "an optional map must not be passed through raw:\n{rewritten}"
    );

    let borrowed = owned.replace("impl From<OcrConfig>", "impl From<&OcrConfig>");
    let by_ref = borrowed
        .replace("val.plain", "val.plain.clone()")
        .replace("val.tessdata_bytes", "val.tessdata_bytes.clone()")
        .replace("val.fallback", "val.fallback.clone()")
        .replace("val.nested", "val.nested.clone()")
        .replace("val.files", "val.files.clone()");
    let rewritten = rewrite_binding_to_core_fields(by_ref, &typ, &cfg, true);
    assert!(
        rewritten.contains("plain: val.plain.clone().into_iter().map(|(k, v)| (k, v.into())).collect()"),
        "{rewritten}"
    );
    assert!(
        rewritten.contains("tessdata_bytes: val.tessdata_bytes.clone().map(|m| m.into_iter()"),
        "{rewritten}"
    );
}

/// Delegated methods rebuild `core_self` from `self` through the lossy helper, which is where the
/// reported `(k.into(), v)` came from. Every delegated block must be rewritten.
#[test]
fn lossy_self_conversions_rewrite_map_byte_values_in_every_method() {
    let typ = byte_map_type();
    let one_method = "let core_self = core::OcrConfig {\n            plain: self.plain.clone().into_iter().map(|(k, v)| (k.into(), v)).collect(),\n            tessdata_bytes: self.tessdata_bytes.clone().map(|m| m.into_iter().map(|(k, v)| (k.into(), v)).collect()),\n            fallback: self.fallback.clone(),\n            nested: self.nested.clone(),\n            files: self.files.clone(),\n        };\n";
    let two_methods = format!("{one_method}\n{one_method}");
    let rewritten = rewrite_lossy_self_bytes_fields(two_methods, &typ);

    assert_eq!(
        rewritten.matches("v.into()").count(),
        8,
        "both methods' map values must be decoded (four per method):\n{rewritten}"
    );
    assert!(
        rewritten.contains("fallback: self.fallback.clone().map(|m| m.into_iter()"),
        "{rewritten}"
    );
    assert!(
        rewritten.contains("files: self.files.clone().into_iter()"),
        "{rewritten}"
    );
    assert!(
        !rewritten.contains("(k.into(), v)"),
        "no raw AlefPyBytes value may survive:\n{rewritten}"
    );
}

/// A field whose core type is `bytes::Bytes` needs the wrapper to pass through `Vec<u8>` at the
/// leaf, not around an already-converted expression: wrapping `val.data.map(Into::into)` left the
/// inner `Into` without a target type (E0282/E0283) in a consumer binding.
#[test]
fn bytes_wrapper_fields_convert_at_the_leaf() {
    use crate::core::ir::{CoreWrapper, FieldDef, TypeRef};

    let bare = FieldDef {
        name: "data".to_string(),
        ty: TypeRef::Bytes,
        core_wrapper: CoreWrapper::Bytes,
        ..Default::default()
    };
    assert_eq!(
        bytes_field_conversion_expr(&bare, "val.data").as_deref(),
        Some("Vec::<u8>::from(val.data).into()"),
    );

    let optional = FieldDef {
        optional: true,
        ..bare.clone()
    };
    assert_eq!(
        bytes_field_conversion_expr(&optional, "val.data").as_deref(),
        Some("val.data.map(|v| Vec::<u8>::from(v).into())"),
    );
    assert!(
        !bytes_field_conversion_expr(&optional, "val.data")
            .unwrap()
            .contains(".map(Into::into))"),
        "the optional byte wrapper must not nest a second conversion",
    );

    let plain = FieldDef {
        name: "data".to_string(),
        ty: TypeRef::Bytes,
        core_wrapper: CoreWrapper::None,
        ..Default::default()
    };
    assert_eq!(
        bytes_field_conversion_expr(&plain, "val.data").as_deref(),
        Some("val.data.into()"),
    );
}
