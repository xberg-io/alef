use super::mirror_conversions::{emit_from_impl_for_struct, emit_from_mirror_to_core_struct};
use crate::core::ir::{FieldDef, NewtypeContainer, NewtypeWrapper, NewtypeWrapperMetadata, TypeDef, TypeRef};

fn field(name: &str, binding_excluded: bool) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty: TypeRef::String,
        optional: false,
        binding_excluded,
        ..Default::default()
    }
}

fn typ(name: &str, has_default: bool, has_stripped_cfg_fields: bool, fields: Vec<FieldDef>) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("source::{name}"),
        fields,
        is_clone: true,
        has_default,
        has_stripped_cfg_fields,
        ..Default::default()
    }
}

#[test]
fn mirror_to_core_binding_excluded_with_default_uses_spread() {
    let ty = typ(
        "DefaultedWithExcluded",
        true,
        true,
        vec![field("name", false), field("internal", true)],
    );
    let mut out = String::new();
    emit_from_mirror_to_core_struct(&mut out, &ty, "source");

    assert!(
        out.contains("..Default::default()"),
        "spread should be emitted when has_default && has_stripped_cfg_fields; got:\n{out}"
    );
    assert!(
        out.contains("#[allow(clippy::needless_update)]"),
        "needless_update allow should accompany the emitted spread; got:\n{out}"
    );
    assert!(
        !out.contains("internal: Default::default()"),
        "binding-excluded field should be skipped when has_default is true; got:\n{out}"
    );
}

#[test]
fn mirror_to_core_stripped_cfg_without_default_omits_spread() {
    let ty = typ("NoDefaultStripped", false, true, vec![field("name", false)]);
    let mut out = String::new();
    emit_from_mirror_to_core_struct(&mut out, &ty, "source");

    assert!(
        !out.contains("..Default::default()"),
        "spread must NOT be emitted when has_default is false; got:\n{out}"
    );
    assert!(
        !out.contains("#[allow(clippy::needless_update)]"),
        "needless_update allow must NOT be emitted when no spread; got:\n{out}"
    );
}

#[test]
fn mirror_to_core_binding_excluded_without_default_emits_explicit_only() {
    let ty = typ(
        "NoDefaultExcluded",
        false,
        false,
        vec![field("name", false), field("internal", true)],
    );
    let mut out = String::new();
    emit_from_mirror_to_core_struct(&mut out, &ty, "source");

    assert!(
        !out.contains("..Default::default()"),
        "spread must NOT be emitted when has_default is false; got:\n{out}"
    );
    assert!(
        out.contains("internal: Default::default()"),
        "binding-excluded field must be explicitly defaulted; got:\n{out}"
    );
}

#[test]
fn mirror_to_core_fully_mirrored_with_default_emits_spread() {
    let ty = typ("Plain", true, false, vec![field("name", false), field("value", false)]);
    let mut out = String::new();
    emit_from_mirror_to_core_struct(&mut out, &ty, "source");

    assert!(
        out.contains("..Default::default()"),
        "has_default core type must always get the spread trailer; got:\n{out}"
    );
    assert!(
        out.contains("#[allow(clippy::needless_update)]"),
        "needless_update allow should accompany the emitted spread; got:\n{out}"
    );
}

#[test]
fn mirror_round_trip_carries_explicitly_skipped_field() {
    let mut internal = field("internal", true);
    internal.binding_exclusion_reason = Some("alef(skip)".to_string());
    internal.carried_core_eligible = Some(true);
    let ty = typ("Carried", true, false, vec![field("name", false), internal]);

    let mut from_core = String::new();
    emit_from_impl_for_struct(&mut from_core, &ty, "source");
    assert!(
        from_core.contains("__alef_carried_internal: Some(v.internal.clone())"),
        "core-to-mirror must fill private skipped-field storage with the core value:\n{from_core}"
    );

    let mut to_core = String::new();
    emit_from_mirror_to_core_struct(&mut to_core, &ty, "source");
    assert!(
        to_core.contains(
            "if let Some(__alef_carried_value) = v.__alef_carried_internal { __result.internal = __alef_carried_value; }"
        ),
        "mirror-to-core must restore the carried skipped field:\n{to_core}"
    );
}

#[test]
fn optional_skipped_field_uses_frb_safe_storage_and_three_state_round_trip() {
    let mut hidden = field("hidden", true);
    hidden.optional = true;
    hidden.binding_exclusion_reason = Some("alef(skip)".to_string());
    hidden.carried_core_eligible = Some(true);
    hidden.core_field_wrapper_modeled = true;
    let ty = typ("CarriedOption", true, false, vec![field("name", false), hidden]);

    let mut mirror = String::new();
    super::mirror::emit_mirror_struct(&mut mirror, &ty, "source", &std::collections::HashMap::new());
    assert!(
        mirror.contains("#[frb(name = \"alefCarriedHidden\")]"),
        "the carried storage must use a public Dart identifier accessible from frb_generated.dart:\n{mirror}"
    );
    assert!(
        mirror.contains("__alef_carried_hidden: Option<Vec<String>>,"),
        "FRB cannot parse Option<Option<T>>; optional carries must use Option<Vec<T>>:\n{mirror}"
    );
    assert!(
        !mirror.contains("__alef_carried_hidden: Option<Option<String>>"),
        "no nested optional storage may reach FRB:\n{mirror}"
    );

    let mut from_core = String::new();
    emit_from_impl_for_struct(&mut from_core, &ty, "source");
    assert!(
        from_core.contains("__alef_carried_hidden: Some(v.hidden.clone().into_iter().collect())"),
        "core-to-mirror must encode unset/None/Some into the three states:\n{from_core}"
    );

    let mut to_core = String::new();
    emit_from_mirror_to_core_struct(&mut to_core, &ty, "source");
    assert!(
        to_core.contains(
            "if let Some(__alef_carried_value) = v.__alef_carried_hidden { __result.hidden = __alef_carried_value.into_iter().next(); }"
        ),
        "mirror-to-core must distinguish unset from carried None:\n{to_core}"
    );

    syn::parse_file(&format!("{mirror}\n{from_core}\n{to_core}"))
        .expect("generated FRB-safe mirror and conversions must be valid Rust");
}

/// The regression this task fixes: a struct wholly gated behind a Cargo feature (e.g. a type
/// nested in a `#[cfg(feature = "thumbnails")]` module) carries that gate on `TypeDef::cfg`.
/// `emit_from_impl_for_struct`'s `impl From<core_ty> for Mirror` names `core_ty` -- the host
/// path -- directly, so leaving the impl unconditional emits a reference to a path that does
/// not exist in a build excluding that feature (E0433 `cannot find` in the real failure this
/// mirrors). Before the fix, `source_cfg` was passed to the template but the template never
/// used it, so this impl was always emitted with no `#[cfg(...)]` at all.
#[test]
fn from_core_impl_carries_whole_type_cfg_gate() {
    let ty = TypeDef {
        name: "OcrResult".to_string(),
        rust_path: "sample_lib::thumbnails::OcrResult".to_string(),
        cfg: Some(r#"feature = "thumbnails""#.to_string()),
        fields: vec![field("text", false)],
        ..Default::default()
    };
    let mut out = String::new();
    emit_from_impl_for_struct(&mut out, &ty, "sample_lib");

    assert!(
        out.contains("sample_lib::thumbnails::OcrResult"),
        "expected the gated host path to still be referenced in the impl, got:\n{out}"
    );
    assert_eq!(
        out.matches("#[cfg(feature = \"thumbnails\")]").count(),
        1,
        "the whole-type gate must land on the From<core_ty> impl exactly once, got:\n{out}"
    );
}

/// Same regression, the mirror-to-core direction: `emit_from_mirror_to_core_struct`'s
/// `impl From<Mirror> for core_ty` also names the host path directly and must carry the same
/// whole-type gate.
#[test]
fn from_mirror_impl_carries_whole_type_cfg_gate() {
    let ty = TypeDef {
        name: "OcrResult".to_string(),
        rust_path: "sample_lib::thumbnails::OcrResult".to_string(),
        cfg: Some(r#"feature = "thumbnails""#.to_string()),
        fields: vec![field("text", false)],
        ..Default::default()
    };
    let mut out = String::new();
    emit_from_mirror_to_core_struct(&mut out, &ty, "sample_lib");

    assert_eq!(
        out.matches("#[cfg(feature = \"thumbnails\")]").count(),
        1,
        "the whole-type gate must land on the From<Mirror> impl exactly once, got:\n{out}"
    );
}

/// Negative control: an ungated type (`TypeDef::cfg` is `None`) must emit no `#[cfg(...)]` at
/// all on either impl -- the fix must not gate unconditionally.
#[test]
fn ungated_type_emits_no_cfg_on_either_impl() {
    let ty = typ("PlainResult", false, false, vec![field("text", false)]);

    let mut out_core = String::new();
    emit_from_impl_for_struct(&mut out_core, &ty, "sample_lib");
    assert!(
        !out_core.contains("#[cfg("),
        "ungated type must not emit #[cfg(...)] in From<core_ty> impl, got:\n{out_core}"
    );

    let mut out_mirror = String::new();
    emit_from_mirror_to_core_struct(&mut out_mirror, &ty, "sample_lib");
    assert!(
        !out_mirror.contains("#[cfg("),
        "ungated type must not emit #[cfg(...)] in From<Mirror> impl, got:\n{out_mirror}"
    );
}

#[test]
fn transparent_string_wrappers_use_explicit_operations_in_both_directions() {
    let wrapper = |paths: Vec<Vec<NewtypeContainer>>| {
        Some(NewtypeWrapper::encode_explicit(
            &paths
                .into_iter()
                .map(|containers| {
                    NewtypeWrapperMetadata::transparent_string("source::SecretString", "from", "into_inner", containers)
                })
                .collect::<Vec<_>>(),
        ))
    };
    let ty = typ(
        "Credentials",
        false,
        false,
        vec![
            FieldDef {
                name: "token".to_string(),
                ty: TypeRef::String,
                newtype_wrapper: wrapper(vec![vec![]]),
                ..Default::default()
            },
            FieldDef {
                name: "optional".to_string(),
                ty: TypeRef::String,
                optional: true,
                newtype_wrapper: wrapper(vec![vec![NewtypeContainer::Optional]]),
                ..Default::default()
            },
            FieldDef {
                name: "headers".to_string(),
                ty: TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
                newtype_wrapper: wrapper(vec![vec![NewtypeContainer::MapValue]]),
                ..Default::default()
            },
            FieldDef {
                name: "pairs".to_string(),
                ty: TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
                newtype_wrapper: wrapper(vec![vec![NewtypeContainer::MapKey], vec![NewtypeContainer::MapValue]]),
                ..Default::default()
            },
            FieldDef {
                name: "mixed".to_string(),
                ty: TypeRef::Vec(Box::new(TypeRef::Map(
                    Box::new(TypeRef::String),
                    Box::new(TypeRef::Named("Segment".to_string())),
                ))),
                newtype_wrapper: wrapper(vec![vec![NewtypeContainer::Vec, NewtypeContainer::MapKey]]),
                ..Default::default()
            },
            FieldDef {
                name: "full_nested".to_string(),
                ty: TypeRef::Optional(Box::new(TypeRef::String)),
                optional: true,
                newtype_wrapper: wrapper(vec![vec![NewtypeContainer::Optional, NewtypeContainer::Optional]]),
                ..Default::default()
            },
            FieldDef {
                name: "partial_nested".to_string(),
                ty: TypeRef::Optional(Box::new(TypeRef::Vec(Box::new(TypeRef::Map(
                    Box::new(TypeRef::String),
                    Box::new(TypeRef::Named("Segment".to_string())),
                ))))),
                optional: true,
                newtype_wrapper: wrapper(vec![vec![
                    NewtypeContainer::Optional,
                    NewtypeContainer::Optional,
                    NewtypeContainer::Vec,
                    NewtypeContainer::MapKey,
                ]]),
                ..Default::default()
            },
        ],
    );

    let mut from_core = String::new();
    emit_from_impl_for_struct(&mut from_core, &ty, "source");
    assert!(from_core.contains("token: (v.token).into_inner()"), "got:\n{from_core}");
    assert!(
        from_core.contains("(v.optional).map(|value| (value).into_inner())"),
        "got:\n{from_core}"
    );
    assert!(
        from_core.contains("map(|(key, value)| (key, (value).into_inner()))"),
        "got:\n{from_core}"
    );
    assert!(
        from_core.contains("((key).into_inner(), (value).into_inner())"),
        "got:\n{from_core}"
    );
    assert_eq!(
        from_core.matches("v.pairs).into_iter()").count(),
        1,
        "map key and value conversions must share one traversal:\n{from_core}"
    );
    assert!(
        from_core.contains("((key).into_inner(), Segment::from(value))"),
        "mixed wrapper and named conversions must share one traversal:\n{from_core}"
    );
    assert_eq!(
        from_core.matches("v.mixed).into_iter()").count(),
        1,
        "got:\n{from_core}"
    );
    assert!(
        from_core.contains("(v.full_nested).flatten().map(|value| (value).into_inner())"),
        "nested optional wrapper must flatten to the mirror's single Option:\n{from_core}"
    );
    assert!(
        from_core.contains("(v.partial_nested).flatten().map(|value|")
            && from_core.contains("((key).into_inner(), Segment::from(value))"),
        "partial nested conversion must flatten once and preserve the named conversion:\n{from_core}"
    );
    assert!(!from_core.contains("to_string()"), "got:\n{from_core}");

    let mut to_core = String::new();
    emit_from_mirror_to_core_struct(&mut to_core, &ty, "source");
    assert!(
        to_core.contains("token: source::SecretString::from(v.token)"),
        "got:\n{to_core}"
    );
    assert!(
        to_core.contains("map(|value| source::SecretString::from(value))"),
        "got:\n{to_core}"
    );
    assert!(
        to_core.contains("map(|(key, value)| (key, source::SecretString::from(value)))"),
        "got:\n{to_core}"
    );
    assert!(to_core.contains("source::SecretString::from(key)"), "got:\n{to_core}");
    assert!(
        to_core.contains("(source::SecretString::from(key), source::SecretString::from(value))"),
        "got:\n{to_core}"
    );
    assert_eq!(
        to_core.matches("v.pairs).into_iter()").count(),
        1,
        "map key and value conversions must share one traversal:\n{to_core}"
    );
    assert!(
        to_core.contains("(source::SecretString::from(key), (value).into())"),
        "mixed wrapper and named conversions must share one traversal:\n{to_core}"
    );
    assert_eq!(to_core.matches("v.mixed).into_iter()").count(), 1, "got:\n{to_core}");
    assert!(
        to_core.contains("(v.full_nested).map(|value| source::SecretString::from(value)).map(Some)"),
        "nested optional wrapper must reconstruct the core's outer Option:\n{to_core}"
    );
    assert!(
        to_core.contains("(v.partial_nested).map(|value|")
            && to_core.contains("(source::SecretString::from(key), (value).into())")
            && to_core.contains(".map(Some)"),
        "partial nested conversion must reconstruct the outer Option in one traversal:\n{to_core}"
    );
}

fn vec_field(name: &str, inner: TypeRef, optional: bool) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty: TypeRef::Vec(Box::new(inner)),
        optional,
        ..Default::default()
    }
}

#[test]
fn mirror_to_core_vec_of_unwidened_primitives_moves_without_element_cast() {
    use crate::core::ir::PrimitiveType;
    let ty = typ(
        "Usage",
        false,
        false,
        vec![
            vec_field("ids", TypeRef::Primitive(PrimitiveType::U64), false),
            vec_field("maybe_ids", TypeRef::Primitive(PrimitiveType::U64), true),
            vec_field("scores", TypeRef::Primitive(PrimitiveType::F64), false),
            vec_field(
                "grid",
                TypeRef::Vec(Box::new(TypeRef::Primitive(PrimitiveType::I64))),
                false,
            ),
            vec_field("counts", TypeRef::Primitive(PrimitiveType::U32), false),
        ],
    );
    let mut out = String::new();
    emit_from_mirror_to_core_struct(&mut out, &ty, "source");

    assert!(out.contains("ids: v.ids,"), "got:\n{out}");
    assert!(out.contains("maybe_ids: v.maybe_ids,"), "got:\n{out}");
    assert!(out.contains("scores: v.scores,"), "got:\n{out}");
    assert!(out.contains("grid: v.grid,"), "got:\n{out}");
    assert!(
        out.contains("counts: v.counts.into_iter().map(|x| x as u32).collect::<Vec<_>>(),"),
        "widened u32 elements must keep their narrowing cast; got:\n{out}"
    );
    for same in ["as u64", "as f64", "as i64"] {
        assert!(!out.contains(same), "no-op `{same}` cast emitted; got:\n{out}");
    }
}

/// A nested struct referenced ONLY by a skipped field must still be part of the Dart
/// conversion-eligibility traversal, and the carried storage/conversions must use the core
/// type directly without requiring a mirror `From` conversion call in the generated impl.
#[test]
fn nested_type_only_in_carried_skipped_field_is_eligible_and_moved_directly() {
    use super::mirror_conversions::compute_types_needing_from_impl;
    use crate::core::ir::ApiSurface;
    use std::collections::HashSet;

    let nested = typ("Nested", true, false, vec![field("label", false)]);
    let mut hidden = field("nested", true);
    hidden.ty = TypeRef::Named("Nested".to_string());
    hidden.binding_exclusion_reason = Some("alef(skip)".to_string());
    hidden.carried_core_eligible = Some(true);
    hidden.core_field_wrapper_modeled = true;
    let parent = typ("Parent", true, false, vec![field("name", false), hidden]);
    let api = ApiSurface {
        types: vec![nested, parent.clone()],
        ..Default::default()
    };
    let seed: HashSet<String> = HashSet::from(["Parent".to_string()]);
    let needing = compute_types_needing_from_impl(&api, &seed, &HashSet::new());
    assert!(
        needing.contains("Nested"),
        "nested type referenced only by a skipped field must be traversed: {needing:?}"
    );

    let mut from_core = String::new();
    emit_from_impl_for_struct(&mut from_core, &parent, "source");
    assert!(
        from_core.contains("__alef_carried_nested: Some(v.nested.clone())"),
        "core-to-mirror must move the core nested value directly:\n{from_core}"
    );
    assert!(
        !from_core.contains("v.nested.into()"),
        "carried core storage must not call a mirror conversion:\n{from_core}"
    );

    let mut to_core = String::new();
    emit_from_mirror_to_core_struct(&mut to_core, &parent, "source");
    assert!(
        to_core.contains(
            "if let Some(__alef_carried_value) = v.__alef_carried_nested { __result.nested = __alef_carried_value; }"
        ),
        "mirror-to-core must restore direct core storage:\n{to_core}"
    );

    let paths = crate::codegen::generators::type_paths::build_type_path_lookup(&api);
    let mut mirror = String::new();
    super::mirror::emit_mirror_struct(&mut mirror, &parent, "source", &paths);
    assert!(
        mirror.contains("__alef_carried_nested: Option<source::Nested>,"),
        "mirror storage must use the core nested type:\n{mirror}"
    );
    syn::parse_file(&format!("{mirror}\n{from_core}\n{to_core}"))
        .expect("generated mirror and conversions must be valid Rust");
}
