use super::{
    emit_dto_coercion_section, emit_trait_wire_schema_support, gen_wire_schema_consts,
    gen_wire_schema_consts_with_roots,
};
use crate::core::ir::{ApiSurface, EnumDef, EnumVariant, FieldDef, TypeDef, TypeRef};
use ahash::AHashSet;

fn named_field(name: &str, type_name: &str) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty: TypeRef::Named(type_name.to_string()),
        ..Default::default()
    }
}

fn string_field(name: &str, serde_rename: Option<&str>) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty: TypeRef::String,
        serde_rename: serde_rename.map(str::to_string),
        ..Default::default()
    }
}

fn config_type(name: &str, rename_all: Option<&str>, fields: Vec<FieldDef>) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("crate::{name}"),
        fields,
        has_default: true,
        has_serde: true,
        serde_rename_all: rename_all.map(str::to_string),
        ..Default::default()
    }
}

/// A data enum with one struct variant carrying the given config DTO as its payload — the seed for
/// the reachability walk.
fn enum_with_payload(field_type: &str) -> EnumDef {
    EnumDef {
        name: "ModelType".to_string(),
        rust_path: "crate::ModelType".to_string(),
        has_serde: true,
        variants: vec![EnumVariant {
            name: "Run".to_string(),
            fields: vec![named_field("config", field_type)],
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn surface(types: Vec<TypeDef>, enums: Vec<EnumDef>) -> ApiSurface {
    ApiSurface {
        types,
        enums,
        ..Default::default()
    }
}

#[test]
fn per_field_rename_is_carried_to_wire_name() {
    let cfg = config_type(
        "RunConfig",
        None,
        vec![string_field("max_chars", Some("maxCharacters"))],
    );
    let api = surface(vec![cfg], vec![enum_with_payload("RunConfig")]);
    let coercible: AHashSet<&str> = ["RunConfig"].into_iter().collect();

    let generated = gen_wire_schema_consts(&api, &coercible, "crate");

    assert!(
        generated.contains("const __ALEF_WIRE_RUN_CONFIG: &[__AlefAlias] = &["),
        "{generated}"
    );
    assert!(
        generated.contains(
            r#"__AlefAlias { rust: "max_chars", wire: "maxCharacters", kind: __AlefKind::Leaf, nested: &[] }"#
        ),
        "{generated}"
    );
}

#[test]
fn struct_level_rename_all_is_applied_to_wire_names() {
    let cfg = config_type(
        "RunConfig",
        Some("camelCase"),
        vec![string_field("model_id", None), string_field("region", None)],
    );
    let api = surface(vec![cfg], vec![enum_with_payload("RunConfig")]);
    let coercible: AHashSet<&str> = ["RunConfig"].into_iter().collect();

    let generated = gen_wire_schema_consts(&api, &coercible, "crate");

    assert!(
        generated.contains(r#"__AlefAlias { rust: "model_id", wire: "modelId", kind: __AlefKind::Leaf, nested: &[] }"#),
        "{generated}"
    );
    assert!(!generated.contains(r#"rust: "region""#), "{generated}");
}

#[test]
fn nested_dto_recurses_with_its_own_schema_const() {
    let inner = config_type("InnerConfig", None, vec![string_field("api_key", Some("apiKey"))]);
    let outer = config_type("OuterConfig", None, vec![named_field("inner", "InnerConfig")]);
    let api = surface(vec![outer, inner], vec![enum_with_payload("OuterConfig")]);
    let coercible: AHashSet<&str> = ["OuterConfig", "InnerConfig"].into_iter().collect();

    let generated = gen_wire_schema_consts(&api, &coercible, "crate");

    assert!(
        generated.contains(
            r#"__AlefAlias { rust: "inner", wire: "inner", kind: __AlefKind::Object, nested: __ALEF_WIRE_INNER_CONFIG }"#
        ),
        "{generated}"
    );
    assert!(
        generated.contains("const __ALEF_WIRE_INNER_CONFIG: &[__AlefAlias] = &["),
        "{generated}"
    );
    assert!(
        generated.contains(r#"__AlefAlias { rust: "api_key", wire: "apiKey", kind: __AlefKind::Leaf, nested: &[] }"#),
        "{generated}"
    );
}

#[test]
fn vec_and_optional_of_dto_use_seq_kind() {
    let item = config_type("ItemConfig", None, vec![string_field("item_id", Some("itemId"))]);
    let outer = config_type(
        "OuterConfig",
        None,
        vec![FieldDef {
            name: "items".to_string(),
            ty: TypeRef::Optional(Box::new(TypeRef::Vec(Box::new(TypeRef::Named(
                "ItemConfig".to_string(),
            ))))),
            ..Default::default()
        }],
    );
    let api = surface(vec![outer, item], vec![enum_with_payload("OuterConfig")]);
    let coercible: AHashSet<&str> = ["OuterConfig", "ItemConfig"].into_iter().collect();

    let generated = gen_wire_schema_consts(&api, &coercible, "crate");

    assert!(
        generated.contains(
            r#"__AlefAlias { rust: "items", wire: "items", kind: __AlefKind::Seq, nested: __ALEF_WIRE_ITEM_CONFIG }"#
        ),
        "{generated}"
    );
}

#[test]
fn cyclic_type_graph_breaks_back_edge() {
    let node = config_type(
        "NodeConfig",
        None,
        vec![
            string_field("node_name", Some("nodeName")),
            FieldDef {
                name: "child".to_string(),
                ty: TypeRef::Optional(Box::new(TypeRef::Named("NodeConfig".to_string()))),
                ..Default::default()
            },
        ],
    );
    let api = surface(vec![node], vec![enum_with_payload("NodeConfig")]);
    let coercible: AHashSet<&str> = ["NodeConfig"].into_iter().collect();

    let generated = gen_wire_schema_consts(&api, &coercible, "crate");

    assert_eq!(
        generated.matches("const __ALEF_WIRE_NODE_CONFIG:").count(),
        1,
        "{generated}"
    );
    assert!(
        generated.contains(r#"__AlefAlias { rust: "child", wire: "child", kind: __AlefKind::Object, nested: &[] }"#),
        "{generated}"
    );
    assert!(
        generated
            .contains(r#"__AlefAlias { rust: "node_name", wire: "nodeName", kind: __AlefKind::Leaf, nested: &[] }"#),
        "{generated}"
    );
}

#[test]
fn no_coercible_types_emits_nothing() {
    let api = surface(vec![], vec![]);
    let coercible: AHashSet<&str> = AHashSet::new();
    assert!(gen_wire_schema_consts(&api, &coercible, "crate").is_empty());
}

/// A data enum whose ONLY coercible-payload variant is FOREIGN and cfg-gated: the runtime factory
/// (`gen_pyo3_enum_variant_constructors_content`) drops that constructor unconditionally, so
/// nothing left in the module needs the coercion helper's rename schema. Emitting a schema const
/// for a DTO no reachable constructor ever coerces would be dead code -- not a compile break, but
/// scope creep the reachability check should have caught.
#[test]
fn drops_schema_const_for_foreign_cfg_gated_only_consumer() {
    let cfg = config_type(
        "RunConfig",
        None,
        vec![string_field("max_chars", Some("maxCharacters"))],
    );
    let mut gated = enum_with_payload("RunConfig");
    gated.variants[0].cfg = Some(r#"feature = "extra-shapes""#.to_string());
    let api = surface(vec![cfg], vec![gated]);
    let coercible: AHashSet<&str> = ["RunConfig"].into_iter().collect();

    let generated = gen_wire_schema_consts(&api, &coercible, "host_crate");

    assert!(
        generated.is_empty(),
        "no reachable constructor coerces RunConfig, so no schema const should be emitted: {generated}"
    );
}

/// Control: the identical fixture with a HOST-owned enum keeps emitting the schema const.
#[test]
fn keeps_schema_const_for_host_owned_cfg_gated_consumer() {
    let cfg = config_type(
        "RunConfig",
        None,
        vec![string_field("max_chars", Some("maxCharacters"))],
    );
    let mut gated = enum_with_payload("RunConfig");
    gated.variants[0].cfg = Some(r#"feature = "extra-shapes""#.to_string());
    let api = surface(vec![cfg], vec![gated]);
    let coercible: AHashSet<&str> = ["RunConfig"].into_iter().collect();

    let generated = gen_wire_schema_consts(&api, &coercible, "crate");

    assert!(!generated.is_empty(), "{generated}");
}

/// Regression: a trait callback returning a renamed DTO must get its `__ALEF_WIRE_*` const emitted
/// even when no data-enum variant constructor needs DTO coercion. Without the trait-return root
/// seed, the callback's `dataclasses.asdict` output uses Python/Rust field names while serde
/// expects the `rename_all` wire names, so deserialization fails on renamed fields.
#[test]
fn trait_return_root_emits_renamed_field_schema_without_data_enum() {
    let cfg = config_type(
        "Doc",
        Some("camelCase"),
        vec![string_field("model_id", None), string_field("max_tokens", None)],
    );
    let api = surface(vec![cfg], vec![]);
    let roots: AHashSet<String> = ["Doc".to_string()].into_iter().collect();
    let coercible: AHashSet<&str> = AHashSet::new();

    let section = emit_dto_coercion_section(&api, true, &coercible, &roots, "crate");

    assert!(section.contains("fn __alef_apply_aliases"), "{section}");
    assert!(
        section.contains("const __ALEF_WIRE_DOC: &[__AlefAlias] = &["),
        "{section}"
    );
    assert!(
        section.contains(r#"__AlefAlias { rust: "model_id", wire: "modelId", kind: __AlefKind::Leaf, nested: &[] }"#),
        "{section}"
    );
    assert!(
        section
            .contains(r#"__AlefAlias { rust: "max_tokens", wire: "maxTokens", kind: __AlefKind::Leaf, nested: &[] }"#),
        "{section}"
    );
}

/// Regression: a keyword-escaped field is exposed on the Python dataclass as `global_`, while
/// serde's wire name stays `global`. The emitted schema must map the Python attribute name to the
/// wire name even when no serde rename is involved.
#[test]
fn keyword_escaped_field_maps_python_attr_to_wire_name() {
    let cfg = config_type("Doc", None, vec![string_field("global", None)]);
    let api = surface(vec![cfg], vec![]);
    let coercible: AHashSet<&str> = ["Doc"].into_iter().collect();
    let roots = vec!["Doc".to_string()];

    let generated = gen_wire_schema_consts_with_roots(&api, &coercible, &roots, "crate");

    assert!(
        generated.contains(r#"__AlefAlias { rust: "global_", wire: "global", kind: __AlefKind::Leaf, nested: &[] }"#),
        "{generated}"
    );
}

/// Standalone bridge output carries its own bounded alias helper and schema consts, without the
/// data-enum coercion functions, so it never references unemitted symbols and stays free of
/// unused coercer definitions.
#[test]
fn standalone_trait_wire_schema_support_is_self_contained_and_bounded() {
    let cfg = config_type("Doc", Some("camelCase"), vec![string_field("model_id", None)]);
    let api = surface(vec![cfg], vec![]);
    let roots: AHashSet<String> = ["Doc".to_string()].into_iter().collect();

    let support = emit_trait_wire_schema_support(&api, &roots);

    assert!(support.contains("struct __AlefAlias"), "{support}");
    assert!(support.contains("enum __AlefKind"), "{support}");
    assert!(support.contains("fn __alef_apply_aliases("), "{support}");
    assert!(support.contains("const __ALEF_WIRE_DOC:"), "{support}");
    assert!(
        !support.contains("__alef_coerce_dto"),
        "a bridge-only support section must not carry the data-enum coercers:\n{support}"
    );
}

/// Cyclic DTO roots are seeded in sorted order, so the back-edge broken with `&[]` does not depend
/// on the caller's root ordering (previously an `AHashSet` iteration order).
#[test]
fn cyclic_root_schema_is_deterministic_across_root_order() {
    let a = config_type(
        "AConfig",
        None,
        vec![named_field("b", "BConfig"), string_field("a_name", Some("aName"))],
    );
    let b = config_type(
        "BConfig",
        None,
        vec![named_field("a", "AConfig"), string_field("b_name", Some("bName"))],
    );
    let api = surface(vec![a, b], vec![]);
    let coercible: AHashSet<&str> = ["AConfig", "BConfig"].into_iter().collect();
    let forward = gen_wire_schema_consts_with_roots(
        &api,
        &coercible,
        &["AConfig".to_string(), "BConfig".to_string()],
        "crate",
    );
    let reverse = gen_wire_schema_consts_with_roots(
        &api,
        &coercible,
        &["BConfig".to_string(), "AConfig".to_string()],
        "crate",
    );

    assert_eq!(forward, reverse);
    assert!(
        forward.contains(r#"rust: "b", wire: "b", kind: __AlefKind::Object, nested: __ALEF_WIRE_B_CONFIG"#),
        "{forward}"
    );
    assert!(
        forward.contains(r#"rust: "a", wire: "a", kind: __AlefKind::Object, nested: &[]"#),
        "{forward}"
    );
}
