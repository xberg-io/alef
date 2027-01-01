use super::*;
use crate::core::ir::*;
use ahash::{AHashMap, AHashSet};

fn simple_type() -> TypeDef {
    TypeDef {
        name: "Config".to_string(),
        rust_path: "my_crate::Config".to_string(),
        original_rust_path: String::new(),
        fields: vec![
            FieldDef {
                version: Default::default(),
                name: "name".into(),
                ty: TypeRef::String,
                optional: false,
                default: None,
                doc: String::new(),
                sanitized: false,
                is_boxed: false,
                type_rust_path: None,
                cfg: None,
                typed_default: None,
                core_wrapper: CoreWrapper::None,
                vec_inner_core_wrapper: CoreWrapper::None,
                newtype_wrapper: None,
                is_set: false,
                serde_rename: None,
                serde_flatten: false,
                serde_with: None,
                serde_skip_serializing_if: false,
                serde_skip: false,
                sensitive: false,
                binding_excluded: false,
                binding_exclusion_reason: None,
                original_type: None,
                core_field_wrapper_modeled: false,
                carried_core_eligible: None,
            },
            FieldDef {
                version: Default::default(),
                name: "timeout".into(),
                ty: TypeRef::Primitive(PrimitiveType::U64),
                optional: true,
                default: None,
                doc: String::new(),
                sanitized: false,
                is_boxed: false,
                type_rust_path: None,
                cfg: None,
                typed_default: None,
                core_wrapper: CoreWrapper::None,
                vec_inner_core_wrapper: CoreWrapper::None,
                newtype_wrapper: None,
                is_set: false,
                serde_rename: None,
                serde_flatten: false,
                serde_with: None,
                serde_skip_serializing_if: false,
                serde_skip: false,
                sensitive: false,
                binding_excluded: false,
                binding_exclusion_reason: None,
                original_type: None,
                core_field_wrapper_modeled: false,
                carried_core_eligible: None,
            },
            FieldDef {
                version: Default::default(),
                name: "backend".into(),
                ty: TypeRef::Named("Backend".into()),
                optional: true,
                default: None,
                doc: String::new(),
                sanitized: false,
                is_boxed: false,
                type_rust_path: None,
                cfg: None,
                typed_default: None,
                core_wrapper: CoreWrapper::None,
                vec_inner_core_wrapper: CoreWrapper::None,
                newtype_wrapper: None,
                is_set: false,
                serde_rename: None,
                serde_flatten: false,
                serde_with: None,
                serde_skip_serializing_if: false,
                serde_skip: false,
                sensitive: false,
                binding_excluded: false,
                binding_exclusion_reason: None,
                original_type: None,
                core_field_wrapper_modeled: false,
                carried_core_eligible: None,
            },
        ],
        methods: vec![],
        is_opaque: false,
        is_clone: true,
        is_copy: false,
        is_trait: false,
        has_default: false,
        has_stripped_cfg_fields: false,
        is_return_type: false,
        serde_rename_all: None,
        has_serde: false,
        serde_container_default: false,
        serde_deserialization: Default::default(),
        serde_container_conversion: Default::default(),
        super_traits: vec![],
        doc: String::new(),
        cfg: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_variant_wrapper: false,
        has_lifetime_params: false,
        has_private_fields: false,
        private_fields: Vec::new(),
        version: Default::default(),
    }
}

pub(super) fn simple_enum() -> EnumDef {
    EnumDef {
        serde_deny_unknown_fields: false,
        serde_variant_field_aliases: Default::default(),
        serde_variant_write_only_fields: Default::default(),
        is_non_exhaustive: false,
        name: "Backend".to_string(),
        rust_path: "my_crate::Backend".to_string(),
        original_rust_path: String::new(),
        variants: vec![
            EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: "Cpu".into(),
                fields: vec![],
                doc: String::new(),
                is_default: false,
                serde_rename: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                is_tuple: false,
                sensitive: false,
                originally_had_data_fields: false,
                cfg: None,
                version: Default::default(),
            },
            EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: "Gpu".into(),
                fields: vec![],
                doc: String::new(),
                is_default: false,
                serde_rename: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                is_tuple: false,
                sensitive: false,
                originally_had_data_fields: false,
                cfg: None,
                version: Default::default(),
            },
        ],
        methods: vec![],
        doc: String::new(),
        cfg: None,
        is_copy: false,
        has_serde: false,
        serde_content: None,
        serde_tag: None,
        serde_untagged: false,
        serde_rename_all: None,
        rename_all_fields: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        excluded_variants: vec![],
        version: Default::default(),
        has_default: false,
        is_clone: false,
    }
}

#[test]
fn test_from_binding_to_core() {
    let typ = simple_type();
    let result = gen_from_binding_to_core(&typ, "my_crate");
    assert!(result.contains("impl From<Config> for my_crate::Config"));
    assert!(result.contains("name: val.name"));
    assert!(result.contains("timeout: val.timeout"));
    assert!(result.contains("backend: val.backend.map(Into::into)"));
}

#[test]
fn test_from_core_to_binding() {
    let typ = simple_type();
    let result = gen_from_core_to_binding(&typ, "my_crate", &AHashSet::new());
    assert!(result.contains("impl From<my_crate::Config> for Config"));
}

#[test]
fn test_enum_from_binding_to_core() {
    let enum_def = simple_enum();
    let result = gen_enum_from_binding_to_core(&enum_def, "my_crate");
    assert!(result.contains("impl From<Backend> for my_crate::Backend"));
    assert!(result.contains("Backend::Cpu => Self::Cpu"));
    assert!(result.contains("Backend::Gpu => Self::Gpu"));
}

#[test]
fn enum_struct_variant_boxes_named_field_after_conversion() {
    let mut enum_def = simple_enum();
    enum_def.variants = vec![EnumVariant {
        name: "Remote".into(),
        fields: vec![
            FieldDef {
                name: "settings".into(),
                ty: TypeRef::Named("RemoteSettings".into()),
                is_boxed: true,
                ..FieldDef::default()
            },
            FieldDef {
                name: "fallback".into(),
                ty: TypeRef::Named("RemoteSettings".into()),
                optional: true,
                is_boxed: true,
                ..FieldDef::default()
            },
        ],
        ..EnumVariant::default()
    }];

    let result = gen_enum_from_binding_to_core_cfg(
        &enum_def,
        "my_crate",
        &ConversionConfig {
            binding_enums_have_data: true,
            ..ConversionConfig::default()
        },
    );

    assert!(result.contains("settings: Box::new(settings.into())"), "{result}");
    assert!(
        result.contains("fallback: fallback.map(Into::into).map(Box::new)"),
        "{result}"
    );
}

#[test]
fn enum_struct_variant_dereferences_boxed_named_fields_when_binding_is_boxed() {
    let mut enum_def = simple_enum();
    enum_def.variants = vec![EnumVariant {
        name: "Remote".into(),
        fields: vec![
            FieldDef {
                name: "settings".into(),
                ty: TypeRef::Named("RemoteSettings".into()),
                is_boxed: true,
                ..FieldDef::default()
            },
            FieldDef {
                name: "fallback".into(),
                ty: TypeRef::Named("RemoteSettings".into()),
                optional: true,
                is_boxed: true,
                ..FieldDef::default()
            },
        ],
        ..EnumVariant::default()
    }];
    let config = ConversionConfig {
        binding_enums_have_data: true,
        binding_enum_fields_are_boxed: true,
        ..ConversionConfig::default()
    };

    let binding_to_core = gen_enum_from_binding_to_core_cfg(&enum_def, "my_crate", &config);
    assert!(
        binding_to_core.contains("settings: Box::new((*settings).into())"),
        "{binding_to_core}"
    );
    assert!(
        binding_to_core.contains("fallback: fallback.map(|v| Box::new((*v).into()))"),
        "{binding_to_core}"
    );

    let core_to_binding = gen_enum_from_core_to_binding_cfg(&enum_def, "my_crate", &config);
    assert!(
        core_to_binding.contains("settings: Box::new((*settings).into())"),
        "{core_to_binding}"
    );
    assert!(
        core_to_binding.contains("fallback: fallback.map(|v| Box::new((*v).into()))"),
        "{core_to_binding}"
    );
}

#[test]
fn test_enum_from_core_to_binding() {
    let enum_def = simple_enum();
    let result = gen_enum_from_core_to_binding(&enum_def, "my_crate");
    assert!(result.contains("impl From<my_crate::Backend> for Backend"));
    assert!(result.contains("my_crate::Backend::Cpu => Self::Cpu"));
    assert!(result.contains("my_crate::Backend::Gpu => Self::Gpu"));
}

#[test]
fn test_enum_from_core_to_binding_no_excluded_variants_no_catchall() {
    let enum_def = simple_enum();
    let result = gen_enum_from_core_to_binding(&enum_def, "my_crate");
    assert!(
        !result.contains("_ => Default::default()"),
        "catch-all arm should not be emitted when there are no excluded variants"
    );
}

/// A `#[non_exhaustive]` core enum admits variants the extractor never saw, so the generated
/// `From<core> for Binding` match must end in a catch-all even with no excluded variants.
#[test]
fn test_enum_from_core_to_binding_non_exhaustive_enum_has_catchall() {
    let mut enum_def = simple_enum();
    enum_def.is_non_exhaustive = true;
    let result = gen_enum_from_core_to_binding(&enum_def, "my_crate");
    assert!(
        result.contains("_ => Default::default()"),
        "a non_exhaustive core enum needs a catch-all arm:\n{result}"
    );
}

/// The binding-to-core direction matches the binding's own enum, which alef declares and so
/// keeps exhaustive; `#[non_exhaustive]` on the core type never adds an arm here.
#[test]
fn test_enum_from_binding_to_core_non_exhaustive_enum_has_no_catchall() {
    let mut enum_def = simple_enum();
    enum_def.is_non_exhaustive = true;
    let result = gen_enum_from_binding_to_core(&enum_def, "my_crate");
    assert!(
        !result.contains("_ => Default::default()"),
        "the binding-type match stays exhaustive:\n{result}"
    );
}

#[test]
fn test_enum_from_binding_to_core_no_excluded_variants_no_catchall() {
    let enum_def = simple_enum();
    let result = gen_enum_from_binding_to_core(&enum_def, "my_crate");
    assert!(
        !result.contains("_ => Default::default()"),
        "catch-all arm should not be emitted when there are no excluded variants"
    );
}

#[test]
fn test_enum_from_core_to_binding_with_excluded_variants_has_catchall() {
    let mut enum_def = simple_enum();
    enum_def.excluded_variants.push(EnumVariant {
        is_non_exhaustive: false,
        serde_untagged: false,
        name: "Tpu".into(),
        fields: vec![],
        doc: String::new(),
        is_default: false,
        serde_rename: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_tuple: false,
        sensitive: false,
        originally_had_data_fields: false,
        cfg: None,
        version: Default::default(),
    });
    let result = gen_enum_from_core_to_binding(&enum_def, "my_crate");
    assert!(
        result.contains("_ => Default::default()"),
        "catch-all arm should be emitted when there are excluded variants"
    );
}

#[test]
fn test_enum_from_binding_to_core_with_excluded_variants_no_catchall() {
    let mut enum_def = simple_enum();
    enum_def.excluded_variants.push(EnumVariant {
        is_non_exhaustive: false,
        serde_untagged: false,
        name: "Tpu".into(),
        fields: vec![],
        doc: String::new(),
        is_default: false,
        serde_rename: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_tuple: false,
        sensitive: false,
        originally_had_data_fields: false,
        cfg: None,
        version: Default::default(),
    });
    let result = gen_enum_from_binding_to_core(&enum_def, "my_crate");
    assert!(
        !result.contains("_ => Default::default()"),
        "catch-all arm must not be emitted for From<BindingEnum>→core; the binding match is always exhaustive"
    );
}

#[test]
fn test_enum_from_core_to_binding_unit_only_with_struct_variants_no_catchall() {
    let mut enum_def = simple_enum();
    enum_def.variants.push(EnumVariant {
        is_non_exhaustive: false,
        serde_untagged: false,
        name: "Disconnect".into(),
        fields: vec![FieldDef {
            version: Default::default(),
            name: "code".into(),
            ty: TypeRef::Primitive(crate::core::ir::PrimitiveType::U16),
            optional: false,
            default: None,
            doc: String::new(),
            sanitized: false,
            is_boxed: false,
            type_rust_path: None,
            cfg: None,
            typed_default: None,
            core_wrapper: CoreWrapper::None,
            vec_inner_core_wrapper: CoreWrapper::None,
            newtype_wrapper: None,
            is_set: false,
            serde_rename: None,
            serde_flatten: false,
            serde_with: None,
            serde_skip_serializing_if: false,
            serde_skip: false,
            sensitive: false,
            binding_excluded: false,
            binding_exclusion_reason: None,
            original_type: None,
            core_field_wrapper_modeled: false,
            carried_core_eligible: None,
        }],
        doc: String::new(),
        is_default: false,
        serde_rename: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_tuple: false,
        sensitive: false,
        originally_had_data_fields: false,
        cfg: None,
        version: Default::default(),
    });
    let result = gen_enum_from_core_to_binding(&enum_def, "my_crate");
    assert!(
        !result.contains("_ => Default::default()"),
        "catch-all must not be emitted when all core variants are covered by explicit arms; got:\n{result}"
    );
    assert!(
        result.contains("Backend::Disconnect { .. } => Self::Disconnect"),
        "struct variant must have an explicit arm; got:\n{result}"
    );
}

fn untagged_tuple_enum() -> EnumDef {
    EnumDef {
        serde_deny_unknown_fields: false,
        serde_variant_field_aliases: Default::default(),
        serde_variant_write_only_fields: Default::default(),
        is_non_exhaustive: false,
        name: "UserContent".to_string(),
        rust_path: "my_crate::UserContent".to_string(),
        original_rust_path: String::new(),
        variants: vec![
            EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: "Text".into(),
                sensitive: false,
                fields: vec![FieldDef {
                    version: Default::default(),
                    name: "_0".into(),
                    ty: TypeRef::String,
                    optional: false,
                    default: None,
                    doc: String::new(),
                    sanitized: false,
                    is_boxed: false,
                    type_rust_path: None,
                    cfg: None,
                    typed_default: None,
                    core_wrapper: CoreWrapper::None,
                    vec_inner_core_wrapper: CoreWrapper::None,
                    newtype_wrapper: None,
                    is_set: false,
                    serde_rename: None,
                    serde_flatten: false,
                    serde_with: None,
                    serde_skip_serializing_if: false,
                    serde_skip: false,
                    sensitive: false,
                    binding_excluded: false,
                    binding_exclusion_reason: None,
                    original_type: None,
                    core_field_wrapper_modeled: false,
                    carried_core_eligible: None,
                }],
                is_tuple: true,
                doc: String::new(),
                is_default: false,
                serde_rename: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                originally_had_data_fields: false,
                cfg: None,
                version: Default::default(),
            },
            EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: "Parts".into(),
                sensitive: false,
                fields: vec![FieldDef {
                    version: Default::default(),
                    name: "_0".into(),
                    ty: TypeRef::Vec(Box::new(TypeRef::String)),
                    optional: false,
                    default: None,
                    doc: String::new(),
                    sanitized: false,
                    is_boxed: false,
                    type_rust_path: None,
                    cfg: None,
                    typed_default: None,
                    core_wrapper: CoreWrapper::None,
                    vec_inner_core_wrapper: CoreWrapper::None,
                    newtype_wrapper: None,
                    is_set: false,
                    serde_rename: None,
                    serde_flatten: false,
                    serde_with: None,
                    serde_skip_serializing_if: false,
                    serde_skip: false,
                    sensitive: false,
                    binding_excluded: false,
                    binding_exclusion_reason: None,
                    original_type: None,
                    core_field_wrapper_modeled: false,
                    carried_core_eligible: None,
                }],
                is_tuple: true,
                doc: String::new(),
                is_default: false,
                serde_rename: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                originally_had_data_fields: false,
                cfg: None,
                version: Default::default(),
            },
        ],
        methods: vec![],
        doc: String::new(),
        cfg: None,
        is_copy: false,
        has_serde: true,
        serde_content: None,
        serde_tag: None,
        serde_untagged: true,
        serde_rename_all: None,
        rename_all_fields: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        excluded_variants: vec![],
        version: Default::default(),
        has_default: false,
        is_clone: false,
    }
}

fn adjacent_error_enum() -> EnumDef {
    let mut enum_def = untagged_tuple_enum();
    enum_def.name = "Diagnostic".to_string();
    enum_def.rust_path = "my_crate::Diagnostic".to_string();
    enum_def.serde_untagged = false;
    enum_def.serde_tag = Some("kind".to_string());
    enum_def.serde_content = Some("detail".to_string());
    enum_def.variants = vec![
        EnumVariant {
            name: "Custom".to_string(),
            fields: vec![FieldDef {
                name: "_0".to_string(),
                ty: TypeRef::String,
                ..FieldDef::default()
            }],
            is_tuple: true,
            ..EnumVariant::default()
        },
        EnumVariant {
            name: "Context".to_string(),
            fields: vec![FieldDef {
                name: "message".to_string(),
                ty: TypeRef::String,
                ..FieldDef::default()
            }],
            ..EnumVariant::default()
        },
        EnumVariant {
            name: "Unknown".to_string(),
            ..EnumVariant::default()
        },
    ];
    enum_def
}

#[test]
fn adjacent_error_binding_to_core_preserves_variant_shapes() {
    let result = gen_enum_from_binding_to_core_cfg(
        &adjacent_error_enum(),
        "my_crate",
        &ConversionConfig {
            binding_enums_have_data: true,
            binding_tuple_form_for_variants: true,
            ..ConversionConfig::default()
        },
    );

    assert!(
        result.contains("Diagnostic::Custom(_0) => Self::Custom(_0),"),
        "{result}"
    );
    assert!(!result.contains("Diagnostic::Custom { _0 }"), "{result}");
    assert!(
        result.contains("Diagnostic::Context { message } => Self::Context { message },"),
        "{result}"
    );
    assert!(result.contains("Diagnostic::Unknown => Self::Unknown,"), "{result}");
}

#[test]
fn adjacent_error_core_to_binding_preserves_variant_shapes() {
    let result = gen_enum_from_core_to_binding_cfg(
        &adjacent_error_enum(),
        "my_crate",
        &ConversionConfig {
            binding_enums_have_data: true,
            binding_tuple_form_for_variants: true,
            ..ConversionConfig::default()
        },
    );

    assert!(
        result.contains("my_crate::Diagnostic::Custom(_0) => Self::Custom(_0),"),
        "{result}"
    );
    assert!(!result.contains("Self::Custom { _0:"), "{result}");
    assert!(
        result.contains("my_crate::Diagnostic::Context { message } => Self::Context { message: message.to_string() },"),
        "{result}"
    );
    assert!(
        result.contains("my_crate::Diagnostic::Unknown => Self::Unknown,"),
        "{result}"
    );
}

#[test]
fn test_enum_from_binding_to_core_untagged_tuple_emits_tuple_pattern() {
    let enum_def = untagged_tuple_enum();
    let config = ConversionConfig {
        binding_enums_have_data: true,
        binding_tuple_form_for_variants: true,
        ..ConversionConfig::default()
    };
    let result = gen_enum_from_binding_to_core_cfg(&enum_def, "my_crate", &config);
    assert!(
        result.contains("UserContent::Text(_0)"),
        "expected tuple-form binding pattern, got: {result}"
    );
    assert!(
        !result.contains("UserContent::Text { _0 }"),
        "must NOT use struct-form for untagged enums, got: {result}"
    );
    assert!(result.contains("Self::Text("));
}

#[test]
fn test_enum_from_core_to_binding_untagged_tuple_emits_tuple_constructor() {
    let enum_def = untagged_tuple_enum();
    let config = ConversionConfig {
        binding_enums_have_data: true,
        binding_tuple_form_for_variants: true,
        ..ConversionConfig::default()
    };
    let result = gen_enum_from_core_to_binding_cfg(&enum_def, "my_crate", &config);
    assert!(
        result.contains("my_crate::UserContent::Text(_0) => Self::Text("),
        "expected tuple-form binding constructor, got: {result}"
    );
    assert!(
        !result.contains("Self::Text { _0 }"),
        "must NOT use struct-form constructor for untagged enums, got: {result}"
    );
}

#[test]
fn test_enum_tagged_data_keeps_struct_form_pattern() {
    let mut enum_def = untagged_tuple_enum();
    enum_def.serde_untagged = false;
    enum_def.serde_tag = Some("type".to_string());
    let config = ConversionConfig {
        binding_enums_have_data: true,
        binding_tuple_form_for_variants: true,
        ..ConversionConfig::default()
    };
    let result = gen_enum_from_binding_to_core_cfg(&enum_def, "my_crate", &config);
    assert!(
        result.contains("UserContent::Text { _0 }"),
        "tagged enums must keep struct-form, got: {result}"
    );
}

#[test]
fn test_enum_untagged_keeps_struct_form_when_backend_does_not_opt_in() {
    let enum_def = untagged_tuple_enum();
    let config = ConversionConfig {
        binding_enums_have_data: true,
        binding_tuple_form_for_variants: false,
        ..ConversionConfig::default()
    };
    let result = gen_enum_from_binding_to_core_cfg(&enum_def, "my_crate", &config);
    assert!(
        result.contains("UserContent::Text { _0 }"),
        "backends without the opt-in must keep struct-form, got: {result}"
    );
    let result2 = gen_enum_from_core_to_binding_cfg(&enum_def, "my_crate", &config);
    assert!(
        result2.contains("Self::Text { _0:"),
        "backends without the opt-in must construct struct-form, got: {result2}"
    );
}

#[test]
fn test_from_binding_to_core_with_cfg_gated_field() {
    let mut typ = simple_type();
    typ.has_stripped_cfg_fields = true;
    typ.fields.push(FieldDef {
        version: Default::default(),
        name: "layout".into(),
        ty: TypeRef::String,
        optional: false,
        default: None,
        doc: String::new(),
        sanitized: false,
        is_boxed: false,
        type_rust_path: None,
        cfg: Some("feature = \"layout-detection\"".into()),
        typed_default: None,
        core_wrapper: CoreWrapper::None,
        vec_inner_core_wrapper: CoreWrapper::None,
        newtype_wrapper: None,
        is_set: false,
        serde_rename: None,
        serde_flatten: false,
        serde_with: None,
        serde_skip_serializing_if: false,
        serde_skip: false,
        sensitive: false,
        binding_excluded: false,
        binding_exclusion_reason: None,
        original_type: None,
        core_field_wrapper_modeled: false,
        carried_core_eligible: None,
    });

    let result = gen_from_binding_to_core(&typ, "my_crate");

    assert!(result.contains("impl From<Config> for my_crate::Config"));
    assert!(result.contains("name: val.name"));
    assert!(result.contains("timeout: val.timeout"));
    assert!(result.contains("layout: val.layout"));
}

#[test]
fn test_from_core_to_binding_with_cfg_gated_field() {
    let mut typ = simple_type();
    typ.fields.push(FieldDef {
        version: Default::default(),
        name: "layout".into(),
        ty: TypeRef::String,
        optional: false,
        default: None,
        doc: String::new(),
        sanitized: false,
        is_boxed: false,
        type_rust_path: None,
        cfg: Some("feature = \"layout-detection\"".into()),
        typed_default: None,
        core_wrapper: CoreWrapper::None,
        vec_inner_core_wrapper: CoreWrapper::None,
        newtype_wrapper: None,
        is_set: false,
        serde_rename: None,
        serde_flatten: false,
        serde_with: None,
        serde_skip_serializing_if: false,
        serde_skip: false,
        sensitive: false,
        binding_excluded: false,
        binding_exclusion_reason: None,
        original_type: None,
        core_field_wrapper_modeled: false,
        carried_core_eligible: None,
    });

    let result = gen_from_core_to_binding(&typ, "my_crate", &AHashSet::new());

    assert!(result.contains("impl From<my_crate::Config> for Config"));
    assert!(result.contains("name: val.name"));
    assert!(result.contains("layout: val.layout"));
}

#[test]
fn test_field_conversion_from_core_map_named_non_optional() {
    let result = field_conversion_from_core(
        "tags",
        &TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::Named("Tag".into()))),
        false,
        false,
        &AHashSet::new(),
    );
    assert_eq!(
        result,
        "tags: val.tags.into_iter().map(|(k, v)| (k, v.into())).collect()"
    );
}

#[test]
fn test_field_conversion_from_core_option_map_named() {
    let result = field_conversion_from_core(
        "tags",
        &TypeRef::Optional(Box::new(TypeRef::Map(
            Box::new(TypeRef::String),
            Box::new(TypeRef::Named("Tag".into())),
        ))),
        false,
        false,
        &AHashSet::new(),
    );
    assert_eq!(
        result,
        "tags: val.tags.map(|m| m.into_iter().map(|(k, v)| (k, v.into())).collect())"
    );
}

#[test]
fn test_field_conversion_from_core_vec_named_non_optional() {
    let result = field_conversion_from_core(
        "items",
        &TypeRef::Vec(Box::new(TypeRef::Named("Item".into()))),
        false,
        false,
        &AHashSet::new(),
    );
    assert_eq!(result, "items: val.items.into_iter().map(Into::into).collect()");
}

#[test]
fn test_field_conversion_from_core_option_vec_named() {
    let result = field_conversion_from_core(
        "items",
        &TypeRef::Optional(Box::new(TypeRef::Vec(Box::new(TypeRef::Named("Item".into()))))),
        false,
        false,
        &AHashSet::new(),
    );
    assert_eq!(
        result,
        "items: val.items.map(|v| v.into_iter().map(Into::into).collect())"
    );
}

#[test]
fn test_field_conversion_to_core_option_map_named_applies_per_value_into() {
    let result = field_conversion_to_core(
        "patterns",
        &TypeRef::Map(
            Box::new(TypeRef::String),
            Box::new(TypeRef::Named("ExtractionPattern".into())),
        ),
        true,
    );
    assert!(
        result.contains("m.into_iter().map(|(k, v)| (k.into(), v.into())).collect()"),
        "expected per-value v.into() in optional Map<Named> conversion, got: {result}"
    );
    assert_eq!(
        result,
        "patterns: val.patterns.map(|m| m.into_iter().map(|(k, v)| (k.into(), v.into())).collect())"
    );
}

#[test]
fn test_optionalized_defaultable_struct_uses_core_default_as_base() {
    let mut typ = simple_type();
    typ.has_default = true;
    typ.fields = vec![
        FieldDef {
            version: Default::default(),
            name: "language".into(),
            ty: TypeRef::String,
            optional: false,
            default: None,
            doc: String::new(),
            sanitized: false,
            is_boxed: false,
            type_rust_path: None,
            cfg: None,
            typed_default: None,
            core_wrapper: CoreWrapper::Cow,
            vec_inner_core_wrapper: CoreWrapper::None,
            newtype_wrapper: None,
            is_set: false,
            serde_rename: None,
            serde_flatten: false,
            serde_with: None,
            serde_skip_serializing_if: false,
            serde_skip: false,
            sensitive: false,
            binding_excluded: false,
            binding_exclusion_reason: None,
            original_type: None,
            core_field_wrapper_modeled: false,
            carried_core_eligible: None,
        },
        FieldDef {
            version: Default::default(),
            name: "structure".into(),
            ty: TypeRef::Primitive(PrimitiveType::Bool),
            optional: false,
            default: None,
            doc: String::new(),
            sanitized: false,
            is_boxed: false,
            type_rust_path: None,
            cfg: None,
            typed_default: None,
            core_wrapper: CoreWrapper::None,
            vec_inner_core_wrapper: CoreWrapper::None,
            newtype_wrapper: None,
            is_set: false,
            serde_rename: None,
            serde_flatten: false,
            serde_with: None,
            serde_skip_serializing_if: false,
            serde_skip: false,
            sensitive: false,
            binding_excluded: false,
            binding_exclusion_reason: None,
            original_type: None,
            core_field_wrapper_modeled: false,
            carried_core_eligible: None,
        },
    ];
    let config = ConversionConfig {
        type_name_prefix: "Js",
        optionalize_defaults: true,
        ..ConversionConfig::default()
    };

    let result = gen_from_binding_to_core_cfg(&typ, "my_crate", &config);

    assert!(result.contains("let mut __result = my_crate::Config::default();"));
    assert!(result.contains("if let Some(__v) = val.language { __result.language = __v.into(); }"));
    assert!(result.contains("if let Some(__v) = val.structure { __result.structure = __v; }"));
    assert!(!result.contains("unwrap_or_default()"));
}

fn arc_field_type(field: FieldDef) -> TypeDef {
    TypeDef {
        name: "State".to_string(),
        rust_path: "my_crate::State".to_string(),
        original_rust_path: String::new(),
        fields: vec![field],
        methods: vec![],
        is_opaque: false,
        is_clone: true,
        is_copy: false,
        is_trait: false,
        has_default: false,
        has_stripped_cfg_fields: false,
        is_return_type: false,
        serde_rename_all: None,
        has_serde: false,
        serde_container_default: false,
        serde_deserialization: Default::default(),
        serde_container_conversion: Default::default(),
        super_traits: vec![],
        doc: String::new(),
        cfg: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_variant_wrapper: false,
        has_lifetime_params: false,
        has_private_fields: false,
        private_fields: Vec::new(),
        version: Default::default(),
    }
}

fn arc_field(name: &str, ty: TypeRef, optional: bool) -> FieldDef {
    FieldDef {
        version: Default::default(),
        name: name.into(),
        ty,
        optional,
        default: None,
        doc: String::new(),
        sanitized: false,
        is_boxed: false,
        type_rust_path: None,
        cfg: None,
        typed_default: None,
        core_wrapper: CoreWrapper::Arc,
        vec_inner_core_wrapper: CoreWrapper::None,
        newtype_wrapper: None,
        is_set: false,
        serde_rename: None,
        serde_flatten: false,
        serde_with: None,
        serde_skip_serializing_if: false,
        serde_skip: false,
        sensitive: false,
        binding_excluded: false,
        binding_exclusion_reason: None,
        original_type: None,
        core_field_wrapper_modeled: false,
        carried_core_eligible: None,
    }
}

/// Regression: Option<Arc<serde_json::Value>> must not chain `(*v).clone().into()` on top of
/// `as_ref().map(ToString::to_string)`, which would emit invalid `(*String).clone()` (str: !Clone).
#[test]
fn test_arc_json_option_field_no_double_chain() {
    let typ = arc_field_type(arc_field("registered_spec", TypeRef::Json, true));
    let result = gen_from_core_to_binding(&typ, "my_crate", &AHashSet::new());
    assert!(
        result.contains("val.registered_spec.as_ref().map(ToString::to_string)"),
        "expected as_ref().map(ToString::to_string) for Option<Arc<Value>>, got: {result}"
    );
    assert!(
        !result.contains("map(ToString::to_string).map("),
        "must not chain a second map() on top of ToString::to_string, got: {result}"
    );
}

/// Non-optional Arc<Value>: `(*val.X).clone().to_string()` is valid (Value: Clone).
#[test]
fn test_arc_json_non_optional_field() {
    let typ = arc_field_type(arc_field("spec", TypeRef::Json, false));
    let result = gen_from_core_to_binding(&typ, "my_crate", &AHashSet::new());
    assert!(
        result.contains("(*val.spec).clone().to_string()"),
        "expected (*val.spec).clone().to_string() for Arc<Value>, got: {result}"
    );
}

/// Option<Arc<String>>: the base string conversion already handles Arc via Deref/Display.
/// Verifies the Arc wrapper does not append a second map over the converted String.
#[test]
fn test_arc_string_option_field_passthrough() {
    let typ = arc_field_type(arc_field("label", TypeRef::String, true));
    let result = gen_from_core_to_binding(&typ, "my_crate", &AHashSet::new());
    assert!(
        result.contains("val.label.map(|v| v.to_string())"),
        "expected single .map(|v| v.to_string()) for Option<Arc<String>>, got: {result}"
    );
    assert!(
        !result.contains("map(|v| v.to_string()).map("),
        "must not chain a second map() after string conversion, got: {result}"
    );
}

/// Regression: `Arc<HashMap<String, String>>` field — synthetic shape representative of structs
/// that share an immutable map via Arc for zero-copy FFI. The plain `Arc` CoreWrapper must
/// transparently unwrap the inner `val.<name>` reference via `(*val.<name>).clone()` so the
/// downstream map iteration sees the owned `HashMap`, and the binding side reconstructs an `Arc`.
#[test]
fn test_arc_hashmap_string_string_field_transparent() {
    let field = arc_field(
        "headers",
        TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
        false,
    );
    let typ = arc_field_type(field);
    let to_binding = gen_from_core_to_binding(&typ, "my_crate", &AHashSet::new());
    assert!(
        to_binding.contains("(*val.headers).clone()"),
        "expected (*val.headers).clone() deref-clone for Arc<HashMap<...>>, got: {to_binding}"
    );
    let to_core = gen_from_binding_to_core(&typ, "my_crate");
    assert!(
        to_core.contains("headers:"),
        "expected headers field in binding→core conversion, got: {to_core}"
    );
}

/// Regression: `Arc<Vec<String>>` field — plain Arc unwraps via deref-clone, just like HashMap.
#[test]
fn test_arc_vec_string_field_transparent() {
    let field = arc_field("tags", TypeRef::Vec(Box::new(TypeRef::String)), false);
    let typ = arc_field_type(field);
    let to_binding = gen_from_core_to_binding(&typ, "my_crate", &AHashSet::new());
    assert!(
        to_binding.contains("(*val.tags).clone()"),
        "expected (*val.tags).clone() deref-clone for Arc<Vec<...>>, got: {to_binding}"
    );
    let to_core = gen_from_binding_to_core(&typ, "my_crate");
    assert!(
        to_core.contains("tags:"),
        "expected tags field in binding→core conversion, got: {to_core}"
    );
}

/// Regression: `Arc<Mutex<String>>` field — the `ArcMutex` CoreWrapper drives
/// codegen to emit `.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()` on the read path (core→binding) and
/// `Arc::new(Mutex::new(...))` on the write path (binding→core). Verifies the
/// ArcMutex branch is wired end-to-end.
#[test]
fn test_arc_mutex_string_field_transparent() {
    let mut field = arc_field("state", TypeRef::String, false);
    field.core_wrapper = CoreWrapper::ArcMutex;
    let typ = arc_field_type(field);
    let to_binding = gen_from_core_to_binding(&typ, "my_crate", &AHashSet::new());
    assert!(
        to_binding.contains("val.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone().into()"),
        "expected .lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone().into() for Arc<Mutex<String>>, got: {to_binding}"
    );
    let to_core = gen_from_binding_to_core(&typ, "my_crate");
    assert!(
        to_core.contains("std::sync::Arc::new(std::sync::Mutex::new(val.state.into()))"),
        "expected Arc::new(Mutex::new(...)) construction for Arc<Mutex<String>>, got: {to_core}"
    );
}

/// Regression: an enum data-variant field whose core type is `Map(String, String)` but whose
/// binding-layer DTO field is a flattened `String` (e.g. Magnus/Ruby, which collapses `Map`
/// fields on enum variants to JSON-string via `field_type_for_serde`'s catch-all arm — see
/// `my_crate::cache::CacheBackend::OpenDal { scheme: String, config: HashMap<String,
/// String> }`). With `map_flatten_to_string` set, both directions must use a `serde_json`
/// round trip (`from_str`/`to_string`) instead of the `.into_iter().map(|(k, v)| ...)` map
/// template, which does not compile against a `String` field (E0599 / E0277).
fn cache_backend_like_enum() -> EnumDef {
    EnumDef {
        serde_deny_unknown_fields: false,
        serde_variant_field_aliases: Default::default(),
        serde_variant_write_only_fields: Default::default(),
        is_non_exhaustive: false,
        name: "CacheBackend".to_string(),
        rust_path: "my_crate::CacheBackend".to_string(),
        original_rust_path: String::new(),
        variants: vec![
            EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: "Memory".into(),
                fields: vec![],
                doc: String::new(),
                is_default: true,
                serde_rename: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                is_tuple: false,
                sensitive: false,
                originally_had_data_fields: false,
                cfg: None,
                version: Default::default(),
            },
            EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: "OpenDal".into(),
                fields: vec![
                    FieldDef {
                        version: Default::default(),
                        name: "scheme".into(),
                        ty: TypeRef::String,
                        optional: false,
                        default: None,
                        doc: String::new(),
                        sanitized: false,
                        is_boxed: false,
                        type_rust_path: None,
                        cfg: None,
                        typed_default: None,
                        core_wrapper: CoreWrapper::None,
                        vec_inner_core_wrapper: CoreWrapper::None,
                        newtype_wrapper: None,
                        is_set: false,
                        serde_rename: None,
                        serde_flatten: false,
                        serde_with: None,
                        serde_skip_serializing_if: false,
                        serde_skip: false,
                        sensitive: false,
                        binding_excluded: false,
                        binding_exclusion_reason: None,
                        original_type: None,
                        core_field_wrapper_modeled: false,
                        carried_core_eligible: None,
                    },
                    FieldDef {
                        version: Default::default(),
                        name: "config".into(),
                        ty: TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
                        optional: false,
                        default: None,
                        doc: String::new(),
                        sanitized: false,
                        is_boxed: false,
                        type_rust_path: None,
                        cfg: None,
                        typed_default: None,
                        core_wrapper: CoreWrapper::None,
                        vec_inner_core_wrapper: CoreWrapper::None,
                        newtype_wrapper: None,
                        is_set: false,
                        serde_rename: None,
                        serde_flatten: false,
                        serde_with: None,
                        serde_skip_serializing_if: false,
                        serde_skip: false,
                        sensitive: false,
                        binding_excluded: false,
                        binding_exclusion_reason: None,
                        original_type: None,
                        core_field_wrapper_modeled: false,
                        carried_core_eligible: None,
                    },
                ],
                doc: String::new(),
                is_default: false,
                serde_rename: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                is_tuple: false,
                sensitive: false,
                originally_had_data_fields: false,
                cfg: None,
                version: Default::default(),
            },
        ],
        methods: vec![],
        doc: String::new(),
        cfg: None,
        is_copy: false,
        has_serde: true,
        serde_content: None,
        serde_tag: Some("type".to_string()),
        serde_untagged: false,
        serde_rename_all: Some("snake_case".to_string()),
        rename_all_fields: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        excluded_variants: vec![],
        version: Default::default(),
        has_default: true,
        is_clone: false,
    }
}

#[test]
fn test_enum_map_field_flattened_to_string_binding_to_core_uses_json_round_trip() {
    let enum_def = cache_backend_like_enum();
    let config = ConversionConfig {
        binding_enums_have_data: true,
        map_flatten_to_string: true,
        ..ConversionConfig::default()
    };
    let result = gen_enum_from_binding_to_core_cfg(&enum_def, "my_crate", &config);
    assert!(
        result.contains("serde_json::from_str(&config).unwrap_or_default()")
            || result.contains("config: serde_json::from_str(&config).unwrap_or_default()"),
        "expected a serde_json::from_str round trip for the flattened `config` field, got: {result}"
    );
    assert!(
        !result.contains(".into_iter().map(|(k, v)|"),
        "must NOT emit the map-iterator template for a String-flattened field, got: {result}"
    );
}

#[test]
fn test_enum_map_field_flattened_to_string_core_to_binding_uses_json_round_trip() {
    let enum_def = cache_backend_like_enum();
    let config = ConversionConfig {
        binding_enums_have_data: true,
        map_flatten_to_string: true,
        ..ConversionConfig::default()
    };
    let result = gen_enum_from_core_to_binding_cfg(&enum_def, "my_crate", &config);
    assert!(
        result.contains("serde_json::to_string(&config).unwrap_or_default()"),
        "expected a serde_json::to_string round trip for the flattened `config` field, got: {result}"
    );
    assert!(
        !result.contains(".into_iter().map(|(k, v)|"),
        "must NOT emit the map-iterator template for a String-flattened field, got: {result}"
    );
}

/// Sanity check: without `map_flatten_to_string`, the pre-existing map-iterator template is
/// still emitted (this is correct for backends like Rustler/Elixir, whose enum-variant `Map`
/// fields stay as a native `HashMap` in the binding struct rather than a flattened `String`).
#[test]
fn test_enum_map_field_without_flatten_flag_keeps_iterator_template() {
    let enum_def = cache_backend_like_enum();
    let config = ConversionConfig {
        binding_enums_have_data: true,
        map_flatten_to_string: false,
        ..ConversionConfig::default()
    };
    let result = gen_enum_from_binding_to_core_cfg(&enum_def, "my_crate", &config);
    assert!(
        result.contains(".into_iter().map(|(k, v)|"),
        "expected the map-iterator template when map_flatten_to_string is off, got: {result}"
    );
}

mod arc_fields;
mod boxed_fields;
mod nested_maps;
mod nested_vec_named;
mod owned_bytes;
mod vec_element_preservation;

fn transparent_secret_field(name: &str, ty: TypeRef, containers: Vec<NewtypeContainer>) -> FieldDef {
    transparent_secret_field_paths(name, ty, false, &[containers])
}

fn transparent_secret_field_paths(
    name: &str,
    ty: TypeRef,
    optional: bool,
    paths: &[Vec<NewtypeContainer>],
) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        optional,
        newtype_wrapper: Some(NewtypeWrapper::encode_explicit(
            &paths
                .iter()
                .map(|containers| {
                    NewtypeWrapperMetadata::transparent_string(
                        "my_crate::SecretString",
                        "from",
                        "into_inner",
                        containers.clone(),
                    )
                })
                .collect::<Vec<_>>(),
        )),
        ..FieldDef::default()
    }
}

#[test]
fn transparent_string_struct_fields_wrap_and_consume_without_display() {
    let typ = TypeDef {
        name: "Credentials".to_string(),
        rust_path: "my_crate::Credentials".to_string(),
        fields: vec![
            transparent_secret_field("token", TypeRef::String, vec![]),
            transparent_secret_field_paths("optional", TypeRef::String, true, &[vec![NewtypeContainer::Optional]]),
            transparent_secret_field(
                "headers",
                TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
                vec![NewtypeContainer::MapValue],
            ),
            transparent_secret_field(
                "nested",
                TypeRef::Vec(Box::new(TypeRef::Optional(Box::new(TypeRef::String)))),
                vec![NewtypeContainer::Vec, NewtypeContainer::Optional],
            ),
            transparent_secret_field_paths(
                "pairs",
                TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
                false,
                &[vec![NewtypeContainer::MapKey], vec![NewtypeContainer::MapValue]],
            ),
        ],
        ..TypeDef::default()
    };

    let to_core = gen_from_binding_to_core(&typ, "my_crate");
    assert!(to_core.contains("my_crate::SecretString::from(val.token)"), "{to_core}");
    assert!(
        to_core.contains("map(|value| my_crate::SecretString::from(value))"),
        "{to_core}"
    );
    assert!(
        to_core.contains("(key, my_crate::SecretString::from(value))"),
        "{to_core}"
    );
    assert!(
        to_core.contains("map(|value| (value).map(|value| my_crate::SecretString::from(value)))"),
        "{to_core}"
    );
    assert!(to_core.contains("my_crate::SecretString::from(key)"), "{to_core}");
    assert!(
        to_core.contains("(my_crate::SecretString::from(key), my_crate::SecretString::from(value))"),
        "{to_core}"
    );
    assert_eq!(
        to_core.matches("val.pairs).into_iter()").count(),
        1,
        "map key and value conversions must share one traversal: {to_core}"
    );

    let from_core = gen_from_core_to_binding(&typ, "my_crate", &AHashSet::new());
    assert!(from_core.contains("(val.token).into_inner()"), "{from_core}");
    assert!(from_core.contains("map(|value| (value).into_inner())"), "{from_core}");
    assert!(from_core.contains("(key, (value).into_inner())"), "{from_core}");
    assert!(
        from_core.contains("collect::<std::collections::HashMap<_, _>>()"),
        "{from_core}"
    );
    assert!(from_core.contains("(key).into_inner()"), "{from_core}");
    assert!(
        from_core.contains("((key).into_inner(), (value).into_inner())"),
        "{from_core}"
    );
    assert_eq!(
        from_core.matches("val.pairs).into_iter()").count(),
        1,
        "map key and value conversions must share one traversal: {from_core}"
    );
    assert!(!from_core.contains("token.to_string()"), "{from_core}");
}

#[test]
fn transparent_map_key_composes_with_named_dto_value_conversion() {
    let typ = TypeDef {
        name: "SecretSegments".to_string(),
        rust_path: "my_crate::SecretSegments".to_string(),
        fields: vec![transparent_secret_field(
            "values",
            TypeRef::Map(
                Box::new(TypeRef::String),
                Box::new(TypeRef::Named("Segment".to_string())),
            ),
            vec![NewtypeContainer::MapKey],
        )],
        ..TypeDef::default()
    };
    let config = ConversionConfig {
        type_name_prefix: "Js",
        ..ConversionConfig::default()
    };

    let to_core = gen_from_binding_to_core_cfg(&typ, "my_crate", &config);
    assert!(to_core.contains("my_crate::SecretString::from(key)"), "{to_core}");
    assert!(to_core.contains("(k.into(), v.into())"), "{to_core}");
    assert!(!to_core.contains("serde_json"), "{to_core}");

    let from_core = gen_from_core_to_binding_cfg(&typ, "my_crate", &AHashSet::new(), &config);
    assert!(from_core.contains("(key).into_inner()"), "{from_core}");
    assert!(from_core.contains("(k, v.into())"), "{from_core}");
    assert!(!from_core.contains("serde_json"), "{from_core}");
}

#[test]
fn transparent_btree_param_uses_an_explicit_btree_collection() {
    let param = ParamDef {
        name: "values".to_string(),
        ty: TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
        newtype_wrapper: Some(NewtypeWrapper::encode_explicit(&[
            NewtypeWrapperMetadata::transparent_string(
                "my_crate::SecretString",
                "from",
                "into_inner",
                vec![NewtypeContainer::MapKey],
            ),
        ])),
        map_is_btree: true,
        ..ParamDef::default()
    };

    let converted = crate::codegen::conversions::helpers::apply_param_newtype_to_core("values", &param)
        .expect("transparent wrapper conversion");

    assert!(
        converted.contains("collect::<std::collections::BTreeMap<_, _>>()"),
        "{converted}"
    );
    assert!(
        !converted.contains("collect::<std::collections::HashMap<_, _>>()"),
        "{converted}"
    );
}

#[test]
fn explicit_vec_newtype_types_an_intermediate_collect_before_iterating_again() {
    let wrapper = NewtypeWrapper::encode_explicit(&[NewtypeWrapperMetadata::transparent_string(
        "my_crate::NodeIndex",
        "from",
        "into_inner",
        vec![NewtypeContainer::Vec],
    )]);

    let converted = crate::codegen::conversions::helpers::apply_field_newtype_to_core(
        "(val.children.into_iter().collect())",
        &TypeRef::Vec(Box::new(TypeRef::Primitive(PrimitiveType::Usize))),
        false,
        &wrapper,
    );

    assert!(
        converted.contains("val.children.into_iter().collect::<Vec<_>>()"),
        "the intermediate collection must be typed before a second into_iter(): {converted}"
    );
}

#[test]
fn wasm_complex_wrapper_serializes_only_the_resolved_container() {
    let core_type_paths = AHashMap::from_iter([("Segment".to_string(), "override_core::models::Segment".to_string())]);
    let typ = TypeDef {
        name: "Secrets".to_string(),
        rust_path: "my_crate::Secrets".to_string(),
        fields: vec![
            transparent_secret_field(
                "values",
                TypeRef::Vec(Box::new(TypeRef::Optional(Box::new(TypeRef::String)))),
                vec![NewtypeContainer::Vec, NewtypeContainer::Optional],
            ),
            transparent_secret_field(
                "segments",
                TypeRef::Map(
                    Box::new(TypeRef::String),
                    Box::new(TypeRef::Named("Segment".to_string())),
                ),
                vec![NewtypeContainer::MapKey],
            ),
        ],
        ..TypeDef::default()
    };
    let config = ConversionConfig {
        type_name_prefix: "Wasm",
        wasm_explicit_newtype_containers_use_jsvalue: true,
        core_type_paths: Some(&core_type_paths),
        ..ConversionConfig::default()
    };

    let to_core = gen_from_binding_to_core_cfg(&typ, "my_crate", &config);
    let deserialize = to_core
        .find("serde_wasm_bindgen::from_value::<Vec<Option<String>>>(val.values)")
        .expect("resolved container must deserialize from JsValue");
    let wrap = to_core
        .find("my_crate::SecretString::from(value)")
        .expect("wrapper conversion must run after serde");
    assert!(deserialize < wrap, "{to_core}");
    assert!(to_core.contains("wasm_bindgen::throw_val"), "{to_core}");
    assert!(
        to_core
            .contains("serde_wasm_bindgen::from_value::<std::collections::HashMap<String, override_core::models::Segment>>(val.segments)"),
        "{to_core}"
    );
    assert!(!to_core.contains("my_crate::Segment"), "{to_core}");
    assert!(!to_core.contains("WasmSegment"), "{to_core}");

    let from_core = gen_from_core_to_binding_cfg(&typ, "my_crate", &AHashSet::new(), &config);
    assert!(from_core.contains("serde_wasm_bindgen::to_value"), "{from_core}");
    assert!(from_core.contains("(value).into_inner()"), "{from_core}");
    assert!(!from_core.contains("to_value(&val.values)"), "{from_core}");
    assert!(!from_core.contains("to_value(&val.segments)"), "{from_core}");
    assert!(!from_core.contains("WasmSegment"), "{from_core}");
    assert!(from_core.contains("wasm_bindgen::throw_val"), "{from_core}");
}

#[test]
fn transparent_string_enum_payloads_use_the_same_explicit_conversions() {
    let enum_def = EnumDef {
        name: "Auth".to_string(),
        rust_path: "my_crate::Auth".to_string(),
        variants: vec![
            EnumVariant {
                name: "Bearer".to_string(),
                fields: vec![transparent_secret_field("_0", TypeRef::String, vec![])],
                is_tuple: true,
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Headers".to_string(),
                fields: vec![transparent_secret_field(
                    "values",
                    TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
                    vec![NewtypeContainer::MapValue],
                )],
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Optional".to_string(),
                fields: vec![transparent_secret_field_paths(
                    "value",
                    TypeRef::String,
                    true,
                    &[vec![NewtypeContainer::Optional]],
                )],
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Pairs".to_string(),
                fields: vec![transparent_secret_field_paths(
                    "pairs",
                    TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
                    false,
                    &[vec![NewtypeContainer::MapKey], vec![NewtypeContainer::MapValue]],
                )],
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    };
    let config = ConversionConfig {
        binding_enums_have_data: true,
        binding_tuple_form_for_variants: true,
        ..ConversionConfig::default()
    };

    let to_core = gen_enum_from_binding_to_core_cfg(&enum_def, "my_crate", &config);
    assert!(to_core.contains("my_crate::SecretString::from(_0)"), "{to_core}");
    assert!(
        to_core.contains("(my_crate::SecretString::from(key), my_crate::SecretString::from(value))"),
        "{to_core}"
    );
    assert_eq!(to_core.matches("(pairs).into_iter()").count(), 1, "{to_core}");
    let from_core = gen_enum_from_core_to_binding_cfg(&enum_def, "my_crate", &config);
    assert!(from_core.contains("(_0).into_inner()"), "{from_core}");
    assert!(from_core.contains("map(|value| (value).into_inner())"), "{from_core}");
    assert!(
        from_core.contains("((key).into_inner(), (value).into_inner())"),
        "{from_core}"
    );
    assert_eq!(from_core.matches("(pairs).into_iter()").count(), 1, "{from_core}");
    assert!(!from_core.contains("_0.to_string()"), "{from_core}");

    let flattened_config = ConversionConfig {
        binding_enums_have_data: true,
        binding_tuple_form_for_variants: true,
        map_flatten_to_string: true,
        ..ConversionConfig::default()
    };
    let to_core = gen_enum_from_binding_to_core_cfg(&enum_def, "my_crate", &flattened_config);
    assert!(to_core.contains("serde_json::from_str(&values)"), "{to_core}");
    assert!(to_core.contains("my_crate::SecretString::from(value)"), "{to_core}");
    let from_core = gen_enum_from_core_to_binding_cfg(&enum_def, "my_crate", &flattened_config);
    assert!(from_core.contains("serde_json::to_string"), "{from_core}");
    assert!(from_core.contains("(value).into_inner()"), "{from_core}");
}

/// With `json_as_value` (NAPI) the binding keeps `serde_json::Value`, so a
/// `Vec<Map<String, Json>>` field only changes its map container; the stringify/reparse
/// round trip used by string-typed backends would not type-check.
#[test]
fn json_as_value_vec_of_json_maps_converts_containers_only() {
    let ty = TypeRef::Vec(Box::new(TypeRef::Map(
        Box::new(TypeRef::String),
        Box::new(TypeRef::Json),
    )));
    let config = ConversionConfig {
        json_as_value: true,
        ..Default::default()
    };

    let to_core = field_conversion_to_core_cfg("fallbacks", &ty, false, &config);
    assert_eq!(
        to_core,
        "fallbacks: val.fallbacks.into_iter().map(|m| m.into_iter().collect()).collect()"
    );

    let from_core = field_conversion_from_core_cfg("fallbacks", &ty, false, false, &AHashSet::new(), &config);
    assert_eq!(
        from_core,
        "fallbacks: val.fallbacks.into_iter().map(|m| m.into_iter().collect()).collect()"
    );

    let stringly = ConversionConfig::default();
    assert!(
        field_conversion_to_core_cfg("fallbacks", &ty, false, &stringly).contains("serde_json::from_str"),
        "string-typed backends keep the reparse"
    );
}

/// WASM declares a `Vec<Map<..>>` field as `JsValue` (like a nested `Vec`), so both directions go
/// through `serde_wasm_bindgen` instead of iterating the `JsValue`.
#[test]
fn map_uses_jsvalue_vec_of_maps_converts_through_serde_wasm_bindgen() {
    let ty = TypeRef::Vec(Box::new(TypeRef::Map(
        Box::new(TypeRef::String),
        Box::new(TypeRef::Json),
    )));
    let config = ConversionConfig {
        map_uses_jsvalue: true,
        ..Default::default()
    };

    let to_core = field_conversion_to_core_cfg("fallbacks", &ty, false, &config);
    assert_eq!(
        to_core,
        "fallbacks: serde_wasm_bindgen::from_value(val.fallbacks.clone()).unwrap_or_default()"
    );

    let from_core = field_conversion_from_core_cfg("fallbacks", &ty, false, false, &AHashSet::new(), &config);
    assert_eq!(
        from_core,
        "fallbacks: serde_wasm_bindgen::to_value(&val.fallbacks).unwrap_or(JsValue::NULL)"
    );
}

/// `Vec<bool>` is declared as `JsValue` for WASM (wasm-bindgen has no `bool` vector ABI), so it
/// converts through `serde_wasm_bindgen` like a nested `Vec`.
#[test]
fn map_uses_jsvalue_vec_of_bool_converts_through_serde_wasm_bindgen() {
    let ty = TypeRef::Vec(Box::new(TypeRef::Primitive(PrimitiveType::Bool)));
    let config = ConversionConfig {
        map_uses_jsvalue: true,
        ..Default::default()
    };

    let to_core = field_conversion_to_core_cfg("allowed", &ty, false, &config);
    assert_eq!(
        to_core,
        "allowed: serde_wasm_bindgen::from_value(val.allowed.clone()).unwrap_or_default()"
    );

    let from_core = field_conversion_from_core_cfg("allowed", &ty, false, false, &AHashSet::new(), &config);
    assert_eq!(
        from_core,
        "allowed: serde_wasm_bindgen::to_value(&val.allowed).unwrap_or(JsValue::NULL)"
    );
}

/// With `json_as_value` (NAPI), an `Option<Vec<Map<String, Json>>>` field takes the same
/// container-only conversion as the bare `Vec`, mapped over the outer Option; otherwise the
/// field bypasses the override and falls back to re-parsing values that are already
/// `serde_json::Value`, which does not compile.
#[test]
fn json_as_value_optional_vec_of_json_maps_converts_containers_only() {
    let ty = TypeRef::Optional(Box::new(TypeRef::Vec(Box::new(TypeRef::Map(
        Box::new(TypeRef::String),
        Box::new(TypeRef::Json),
    )))));
    let config = ConversionConfig {
        json_as_value: true,
        ..Default::default()
    };

    let to_core = field_conversion_to_core_cfg("fallbacks", &ty, false, &config);
    assert_eq!(
        to_core,
        "fallbacks: val.fallbacks.map(|items| items.into_iter().map(|m| m.into_iter().collect()).collect())"
    );

    let from_core = field_conversion_from_core_cfg("fallbacks", &ty, false, false, &AHashSet::new(), &config);
    assert_eq!(
        from_core,
        "fallbacks: val.fallbacks.map(|items| items.into_iter().map(|m| m.into_iter().collect()).collect())"
    );
}

/// The generated `From<Core>` consumes the core value, so an owned `String` field must move.
/// `to_string()` copies the whole string, which for a document/page/chunk `content` is a full
/// extra allocation per node; a `Cow` field still needs the conversion. ~keep
#[test]
fn owned_string_fields_move_out_of_the_consumed_core_value() {
    let typ = TypeDef {
        name: "Content".to_string(),
        rust_path: "my_crate::Content".to_string(),
        fields: vec![
            FieldDef {
                name: "content".to_string(),
                ty: TypeRef::String,
                ..FieldDef::default()
            },
            FieldDef {
                name: "title".to_string(),
                ty: TypeRef::String,
                core_wrapper: crate::core::ir::CoreWrapper::Cow,
                ..FieldDef::default()
            },
        ],
        ..TypeDef::default()
    };
    let from_core = gen_from_core_to_binding_cfg(&typ, "my_crate", &AHashSet::new(), &ConversionConfig::default());

    assert!(
        from_core.contains("content: val.content,"),
        "an owned String field must move, got:\n{from_core}"
    );
    assert!(
        !from_core.contains("content: val.content.to_string()"),
        "an owned String field must not copy, got:\n{from_core}"
    );
    assert!(
        from_core.contains("title: val.title.to_string()"),
        "a Cow field still needs the string conversion, got:\n{from_core}"
    );
}

/// The consumed core value's owned `Vec<u8>` moves into the binding's byte payload; only a
/// `bytes::Bytes` field keeps `to_vec()`, because its allocation may be shared. ~keep
#[test]
fn owned_byte_fields_move_out_of_the_consumed_core_value() {
    let typ = TypeDef {
        name: "Attachment".to_string(),
        rust_path: "my_crate::Attachment".to_string(),
        fields: vec![
            FieldDef {
                name: "data".to_string(),
                ty: TypeRef::Bytes,
                ..FieldDef::default()
            },
            FieldDef {
                name: "preview".to_string(),
                ty: TypeRef::Optional(Box::new(TypeRef::Bytes)),
                optional: true,
                ..FieldDef::default()
            },
            FieldDef {
                name: "shared".to_string(),
                ty: TypeRef::Bytes,
                core_wrapper: crate::core::ir::CoreWrapper::Bytes,
                ..FieldDef::default()
            },
        ],
        ..TypeDef::default()
    };
    let from_core = gen_from_core_to_binding_cfg(&typ, "my_crate", &AHashSet::new(), &ConversionConfig::default());

    assert!(
        from_core.contains("data: val.data.into()"),
        "an owned Vec<u8> field must move, got:\n{from_core}"
    );
    assert!(
        !from_core.contains("data: val.data.to_vec().into()"),
        "an owned Vec<u8> field must not copy, got:\n{from_core}"
    );
    assert!(
        !from_core.contains("preview: val.preview.map(|v| v.to_vec().into())"),
        "an optional owned Vec<u8> field must move too, got:\n{from_core}"
    );
    assert!(
        from_core.contains("shared: val.shared.to_vec().into()"),
        "a bytes::Bytes field keeps the copy, got:\n{from_core}"
    );
}

#[test]
fn skipped_public_fields_are_carried_through_private_storage_both_ways() {
    let typ = TypeDef {
        name: "ExtractionConfig".to_string(),
        rust_path: "my_crate::ExtractionConfig".to_string(),
        has_default: true,
        fields: vec![
            FieldDef {
                name: "ocr_mode".to_string(),
                ty: TypeRef::Named("OcrMode".to_string()),
                ..FieldDef::default()
            },
            FieldDef {
                name: "ocr_switches".to_string(),
                ty: TypeRef::Named("OcrSwitches".to_string()),
                optional: true,
                binding_excluded: true,
                binding_exclusion_reason: Some("alef(skip)".to_string()),
                carried_core_eligible: Some(true),
                ..FieldDef::default()
            },
        ],
        ..TypeDef::default()
    };

    let from_core = gen_from_core_to_binding(&typ, "my_crate", &AHashSet::new());
    assert!(
        from_core.contains("__alef_carried_ocr_switches: Some(val.ocr_switches.clone())"),
        "core-to-binding must fill the private skipped-field storage, got:\n{from_core}"
    );
    assert!(
        from_core.contains("ocr_mode: val.ocr_mode.into()"),
        "the visible field must stay a normal public binding field, got:\n{from_core}"
    );

    let to_core = gen_from_binding_to_core(&typ, "my_crate");
    assert!(
        to_core.contains(
            "if let Some(__alef_carried_value) = val.__alef_carried_ocr_switches { __result.ocr_switches = __alef_carried_value; }"
        ),
        "binding-to-core must restore the carried skipped field, got:\n{to_core}"
    );
    assert!(
        !to_core.contains("ocr_switches: Default::default()"),
        "the carried skipped field must not fall back to the field default when the value was carried, got:\n{to_core}"
    );
}

#[test]
fn explicit_doc_hidden_field_is_carried_like_alef_skip() {
    let typ = TypeDef {
        name: "Settings".to_string(),
        rust_path: "my_crate::Settings".to_string(),
        has_default: true,
        fields: vec![FieldDef {
            name: "internal".to_string(),
            ty: TypeRef::String,
            optional: true,
            binding_excluded: true,
            binding_exclusion_reason: Some("doc(hidden)".to_string()),
            carried_core_eligible: Some(true),
            ..FieldDef::default()
        }],
        ..TypeDef::default()
    };

    let from_core = gen_from_core_to_binding(&typ, "my_crate", &AHashSet::new());
    let to_core = gen_from_binding_to_core(&typ, "my_crate");
    assert!(
        from_core.contains("__alef_carried_internal: Some(val.internal.clone())"),
        "got:\n{from_core}"
    );
    assert!(
        to_core.contains("__result.internal = __alef_carried_value;"),
        "the carried optional String is assigned back directly, got:\n{to_core}"
    );
}
