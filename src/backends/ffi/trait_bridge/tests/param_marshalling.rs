use super::*;
use std::collections::{HashMap, HashSet};

fn make_simple_trait_spec<'a>(trait_def: &'a TypeDef, bridge_cfg: &'a TraitBridgeConfig) -> TraitBridgeSpec<'a> {
    TraitBridgeSpec {
        trait_def,
        bridge_config: bridge_cfg,
        core_import: "my_lib",
        wrapper_prefix: "Ml",
        type_paths: HashMap::new(),
        lifetime_type_names: HashSet::new(),
        error_type: "MyError".to_string(),
        error_constructor: "MyError::from({msg})".to_string(),
    }
}

fn make_generator() -> FfiBridgeGenerator {
    FfiBridgeGenerator {
        prefix: "ml".to_string(),
        core_import: "my_lib".to_string(),
        type_paths: HashMap::new(),
        error_type: "MyError".to_string(),
        plugin_error_constructor: None,
        lifetime_type_names: Default::default(),
    }
}

fn make_param(name: &str, ty: TypeRef, optional: bool) -> ParamDef {
    ParamDef {
        name: name.to_string(),
        ty,
        optional,
        default: None,
        sanitized: false,
        typed_default: None,
        is_ref: false,
        is_mut: false,
        newtype_wrapper: None,
        original_type: None,
        map_is_ahash: false,
        map_key_is_cow: false,
        vec_inner_is_ref: false,
        map_is_btree: false,
        core_wrapper: CoreWrapper::None,
    }
}

#[test]
fn call_body_optional_primitive_params_convert_to_c_sentinels() {
    let generator = make_generator();
    let bridge_cfg = sample_bridge_cfg("TestTrait");
    let method = MethodDef {
        name: "configure".to_string(),
        params: vec![
            make_param(
                "count",
                TypeRef::Optional(Box::new(TypeRef::Primitive(PrimitiveType::U32))),
                false,
            ),
            make_param(
                "flag",
                TypeRef::Optional(Box::new(TypeRef::Primitive(PrimitiveType::Bool))),
                false,
            ),
            make_param(
                "ratio",
                TypeRef::Optional(Box::new(TypeRef::Primitive(PrimitiveType::F64))),
                false,
            ),
            make_param("limit", TypeRef::Primitive(PrimitiveType::I64), true),
        ],
        return_type: TypeRef::Unit,
        original_return_type: None,
        is_async: false,
        is_static: false,
        error_type: None,
        doc: String::new(),
        receiver: Some(ReceiverKind::Ref),
        cfg: None,
        sanitized: false,
        trait_source: None,
        returns_ref: false,
        returns_cow: false,
        return_newtype_wrapper: None,
        has_default_impl: false,
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    };
    let trait_def = make_trait_def("TestTrait", vec![method.clone()]);
    let spec = make_simple_trait_spec(&trait_def, &bridge_cfg);

    let body = generator.gen_vtable_call_body(&method, &spec, false);
    assert!(
        body.contains("count.unwrap_or(u32::MAX)"),
        "Option<u32> param must unwrap with u32::MAX sentinel;\nactual:\n{body}"
    );
    assert!(
        body.contains("flag.map_or(-1, i32::from)"),
        "Option<bool> param must map_or(-1, i32::from);\nactual:\n{body}"
    );
    assert!(
        body.contains("ratio.unwrap_or(f64::NAN)"),
        "Option<f64> param must unwrap with f64::NAN sentinel;\nactual:\n{body}"
    );
    assert!(
        body.contains("limit.unwrap_or(i64::MAX)"),
        "optional i64 param must unwrap with i64::MAX sentinel;\nactual:\n{body}"
    );
}

#[test]
fn call_body_duration_params_convert_to_millis() {
    let generator = make_generator();
    let bridge_cfg = sample_bridge_cfg("TestTrait");
    let method = MethodDef {
        name: "wait".to_string(),
        params: vec![
            make_param("timeout", TypeRef::Duration, false),
            make_param("retry_after", TypeRef::Optional(Box::new(TypeRef::Duration)), false),
        ],
        return_type: TypeRef::Unit,
        original_return_type: None,
        is_async: false,
        is_static: false,
        error_type: None,
        doc: String::new(),
        receiver: Some(ReceiverKind::Ref),
        cfg: None,
        sanitized: false,
        trait_source: None,
        returns_ref: false,
        returns_cow: false,
        return_newtype_wrapper: None,
        has_default_impl: false,
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    };
    let trait_def = make_trait_def("TestTrait", vec![method.clone()]);
    let spec = make_simple_trait_spec(&trait_def, &bridge_cfg);

    assert_eq!(
        FfiBridgeGenerator::c_param_type(&TypeRef::Optional(Box::new(TypeRef::Duration))),
        "u64"
    );

    let body = generator.gen_vtable_call_body(&method, &spec, false);
    assert!(
        body.contains("timeout.as_millis() as u64"),
        "Duration param must convert via .as_millis() as u64;\nactual:\n{body}"
    );
    assert!(
        body.contains("retry_after.map_or(u64::MAX, |d| d.as_millis() as u64)"),
        "Option<Duration> param must map_or(u64::MAX, |d| d.as_millis() as u64);\nactual:\n{body}"
    );
}
