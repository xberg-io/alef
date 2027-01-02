#[test]
fn should_route_php_free_function_failures_through_the_typed_converter() {
    use super::{
        PhpFunctionTarget, PhpParamTypeSets, gen_async_function_as_static_method, gen_function_as_static_method,
    };
    use crate::backends::php::type_map::PhpMapper;
    use crate::core::ir::{FunctionDef, TypeRef};
    use ahash::AHashSet;

    let empty = AHashSet::new();
    let mapper = PhpMapper {
        enum_names: empty.clone(),
        data_enum_names: empty.clone(),
        untagged_data_enum_names: empty.clone(),
        json_string_enum_names: empty.clone(),
        debug_enum_names: Default::default(),
        checked_return_names: Default::default(),
    };
    let mut function = FunctionDef {
        name: "request".into(),
        rust_path: "sample::request".into(),
        return_type: TypeRef::String,
        error_type: Some("ConversionError".into()),
        ..Default::default()
    };
    let sets = || PhpParamTypeSets {
        opaque: &empty,
        default: &empty,
        enums: &empty,
        type_paths: None,
    };
    let sync = gen_function_as_static_method(
        &function,
        &mapper,
        sets(),
        PhpFunctionTarget {
            core_import: "sample",
            error_converter: Some("conversion_error_to_php_err"),
        },
        &[],
        false,
        &empty,
    );
    function.is_async = true;
    let asynchronous = gen_async_function_as_static_method(
        &function,
        &mapper,
        sets(),
        PhpFunctionTarget {
            core_import: "sample",
            error_converter: Some("conversion_error_to_php_err"),
        },
        &[],
        &empty,
    );
    for output in [sync, asynchronous] {
        assert!(output.contains(".map_err(conversion_error_to_php_err)?"), "{output}");
    }
}

/// A JSON-typed parameter that does not parse is refused with an error that names the parameter.
/// It never reaches the core call as a default value.
#[test]
fn should_refuse_invalid_json_in_php_free_function_params() {
    use super::{PhpFunctionTarget, PhpParamTypeSets, gen_function_as_static_method};
    use crate::backends::php::type_map::PhpMapper;
    use crate::core::ir::{FunctionDef, ParamDef, TypeRef};
    use ahash::AHashSet;

    let empty = AHashSet::new();
    let mapper = PhpMapper {
        enum_names: empty.clone(),
        data_enum_names: empty.clone(),
        untagged_data_enum_names: empty.clone(),
        json_string_enum_names: empty.clone(),
        debug_enum_names: Default::default(),
        checked_return_names: Default::default(),
    };
    for optional in [false, true] {
        let function = FunctionDef {
            name: "send".into(),
            rust_path: "sample::send".into(),
            return_type: TypeRef::String,
            params: vec![ParamDef {
                name: "payload".into(),
                ty: TypeRef::Json,
                optional,
                ..Default::default()
            }],
            ..Default::default()
        };
        let output = gen_function_as_static_method(
            &function,
            &mapper,
            PhpParamTypeSets {
                opaque: &empty,
                default: &empty,
                enums: &empty,
                type_paths: None,
            },
            PhpFunctionTarget {
                core_import: "sample",
                error_converter: None,
            },
            &[],
            false,
            &empty,
        );
        assert!(
            output.contains("from_str"),
            "positive control, optional={optional}: {output}"
        );
        assert!(
            !output.contains("unwrap_or_default()") && !output.contains(".ok()"),
            "optional={optional}: {output}"
        );
        assert!(
            output.contains("invalid JSON in `payload`"),
            "optional={optional}: {output}"
        );
    }
}

/// Same rule for a static method: the wrapper returns a result so the refusal can reach PHP.
#[test]
fn should_refuse_invalid_json_in_php_static_method_params() {
    use super::gen_static_method;
    use crate::backends::php::type_map::PhpMapper;
    use crate::core::ir::{MethodDef, ParamDef, TypeDef, TypeRef};
    use ahash::AHashSet;

    let empty = AHashSet::new();
    let mapper = PhpMapper {
        enum_names: empty.clone(),
        data_enum_names: empty.clone(),
        untagged_data_enum_names: empty.clone(),
        json_string_enum_names: empty.clone(),
        debug_enum_names: Default::default(),
        checked_return_names: Default::default(),
    };
    let typ = TypeDef {
        name: "Sample".into(),
        rust_path: "sample::Sample".into(),
        ..Default::default()
    };
    let method = MethodDef {
        name: "from_value".into(),
        return_type: TypeRef::String,
        params: vec![ParamDef {
            name: "payload".into(),
            ty: TypeRef::Json,
            ..Default::default()
        }],
        ..Default::default()
    };
    let output = gen_static_method(&method, &mapper, &empty, &typ, &empty, "test_lib");
    assert!(output.contains("from_str"), "positive control: {output}");
    assert!(
        !output.contains("unwrap_or_default()") && !output.contains(".ok()"),
        "{output}"
    );
    assert!(output.contains("invalid JSON in `payload`"), "{output}");
    assert!(output.contains("PhpResult<String>"), "{output}");
}

/// A borrowed struct argument selects the serde bindings. An enum beside it is a string in PHP and has no
/// `From<String>`, so it is decoded as it is without the struct, and an unknown value is refused.
#[test]
fn an_enum_beside_a_borrowed_struct_is_decoded_instead_of_converted() {
    use super::{PhpFunctionTarget, PhpParamTypeSets, gen_function_as_static_method};
    use crate::backends::php::type_map::PhpMapper;
    use crate::core::ir::{FunctionDef, ParamDef, TypeRef};
    use ahash::AHashSet;

    let empty = AHashSet::new();
    let enums: AHashSet<String> = ["Role".to_string()].into_iter().collect();
    let mapper = PhpMapper {
        enum_names: enums.clone(),
        data_enum_names: empty.clone(),
        untagged_data_enum_names: empty.clone(),
        json_string_enum_names: empty.clone(),
        debug_enum_names: Default::default(),
        checked_return_names: Default::default(),
    };
    let role = |name: &str, optional: bool, is_ref: bool| ParamDef {
        name: name.into(),
        ty: TypeRef::Named("Role".into()),
        optional,
        is_ref,
        ..Default::default()
    };
    let function = FunctionDef {
        name: "embed".into(),
        rust_path: "sample::embed".into(),
        params: vec![
            ParamDef {
                name: "config".into(),
                ty: TypeRef::Named("Config".into()),
                is_ref: true,
                ..Default::default()
            },
            role("role", false, false),
            role("fallback", true, false),
            role("borrowed", false, true),
            ParamDef {
                is_mut: true,
                ..role("changed", false, true)
            },
            ParamDef {
                is_mut: true,
                ..role("cleared", true, true)
            },
        ],
        return_type: TypeRef::String,
        error_type: Some("SampleError".into()),
        ..Default::default()
    };
    let output = gen_function_as_static_method(
        &function,
        &mapper,
        PhpParamTypeSets {
            opaque: &empty,
            default: &empty,
            enums: &enums,
            type_paths: None,
        },
        PhpFunctionTarget {
            core_import: "sample",
            error_converter: None,
        },
        &[],
        true,
        &empty,
    );
    for name in ["role", "fallback", "borrowed", "changed", "cleared"] {
        assert!(!output.contains(&format!("{name}.clone().into()")), "{output}");
        assert!(output.contains(&format!("invalid `{name}`")), "{output}");
    }
    assert!(
        output.contains("let role_core: sample::Role = serde_json::from_str"),
        "{output}"
    );
    assert!(
        output.contains("let fallback_core: Option<sample::Role> = "),
        "{output}"
    );
    assert!(output.contains("config_core"), "{output}");
    for binding in [
        "let mut changed_core: sample::Role = ",
        "&mut changed_core",
        "let mut cleared_core: Option<sample::Role> = ",
        "cleared_core.as_mut()",
    ] {
        assert!(output.contains(binding), "{binding} is missing from {output}");
    }
}
