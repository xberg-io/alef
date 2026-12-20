//! Structural parity gate between the Swift *binding* emitter's first-class/opaque classifier
//! (`backends::swift::gen_bindings::dto::compute_first_class_dto_names`, which feeds
//! `first_class_types` in `gen_bindings::mod.rs`) and the Swift *e2e* generator's own copy
//! (`e2e::codegen::swift::values::build_swift_first_class_map`'s `first_class_types`).
//!
//! A peer report proved these two can silently diverge: `alef e2e generate` regenerated 34 files
//! and exited 0, byte-identical, across a binding regen that promoted three types (`DataNode`,
//! `StructureItem`, `ProcessResult`) from opaque to first-class. Nothing failed loudly because
//! nothing ever asked whether the two fixed points still agreed -- the e2e side's
//! `known_dto_names` loop (`values.rs`) lacked the `is_self_reference_through_indirection`
//! bootstrap the binding side's loop (`dto.rs::compute_first_class_dto_names`) has always had, so
//! a `struct Node { children: Vec<Node> }` shape (and anything that CASCADES from one, like a
//! container reaching it only through `Option<Named>`) silently classified opposite ways on the
//! two sides.
//!
//! The per-field fix (`values.rs` now calls `dto::first_class_field_emitted` directly, the same
//! predicate the binding classifier and emitter call, rather than a second copy of the rule)
//! closes the specific gap. This
//! file is the structural gate the report asked for on top of that: it runs BOTH classifiers over
//! several IR shapes -- plain, opaque, self-referential via `Vec`, self-referential via `Map`,
//! a cascading container, a mutual (two-hop) self-reference, and the one shape that must stay
//! opaque on both sides (a bare, non-indirected `Optional<Named(self)>`, which Swift's value-type
//! `Optional` cannot represent recursively) -- and asserts the two `first_class_types` SETS are
//! identical for each. Unlike `self_referential_first_class_tests.rs` and
//! `cascading_self_reference_promotion_tests.rs`, which each assert one type's membership by
//! name, this asserts full-set equality: any future asymmetry between the two fixed points, in
//! either direction and on any shape, fails this test even if no one thinks to add a case for it
//! by name.
use crate::backends::swift::gen_bindings::dto::compute_first_class_dto_names;
use crate::core::ir::{ApiSurface, FieldDef, TypeDef, TypeRef};
use crate::e2e::config::{CallConfig, E2eConfig};
use std::collections::HashSet;

fn dto(name: &str, fields: Vec<FieldDef>) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        has_serde: true,
        fields,
        ..TypeDef::default()
    }
}

fn field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        ..FieldDef::default()
    }
}

/// Both classifiers' `first_class_types` set over the identical `type_defs`, `enums` and backend
/// exclusion set. The e2e side applies the same exclusions as the binding, so parity is exact
/// rather than "e2e accepts a superset".
fn classifier_sets(
    type_defs: &[TypeDef],
    enums: &[crate::core::ir::EnumDef],
    exclude_types: &HashSet<String>,
) -> (HashSet<String>, HashSet<String>) {
    let api = ApiSurface {
        types: type_defs.to_vec(),
        enums: enums.to_vec(),
        ..ApiSurface::default()
    };
    let binding_known = compute_first_class_dto_names(&api, exclude_types);
    // `first_class_types` on the binding side is `known_dto_names` restricted to type (not enum)
    // names, matching what the e2e side reports -- see the two `mod.rs`/`values.rs` filters cited
    // in this file's module doc.
    let binding_first_class: HashSet<String> = type_defs
        .iter()
        .filter(|t| binding_known.contains(&t.name))
        .map(|t| t.name.clone())
        .collect();

    let e2e_config = E2eConfig::default();
    let call_config = CallConfig::default();
    let map = super::values::build_swift_first_class_map_with_exclusions(
        type_defs,
        enums,
        exclude_types,
        &e2e_config,
        &call_config,
    );
    (binding_first_class, map.first_class_types)
}

fn both_classifiers(type_defs: &[TypeDef]) -> (HashSet<String>, HashSet<String>) {
    classifier_sets(type_defs, &[], &HashSet::new())
}

fn assert_parity(case: &str, type_defs: &[TypeDef]) {
    let (binding, e2e) = both_classifiers(type_defs);
    assert_eq!(
        binding,
        e2e,
        "{case}: binding and e2e classifiers disagree -- binding only: {:?}, e2e only: {:?}",
        binding.difference(&e2e).collect::<Vec<_>>(),
        e2e.difference(&binding).collect::<Vec<_>>()
    );
}

#[test]
fn plain_scalar_struct_agrees() {
    let type_defs = vec![dto("Simple", vec![field("name", TypeRef::String)])];
    assert_parity("plain scalar struct", &type_defs);
}

#[test]
fn a_struct_with_an_unsupported_field_stays_opaque_on_both_sides() {
    let type_defs = vec![dto("Opaque", vec![field("payload", TypeRef::Bytes)])];
    assert_parity("Bytes-field struct", &type_defs);
}

#[test]
fn vec_self_reference_agrees() {
    let type_defs = vec![dto(
        "DataNode",
        vec![
            field("kind", TypeRef::String),
            field(
                "children",
                TypeRef::Vec(Box::new(TypeRef::Named("DataNode".to_string()))),
            ),
        ],
    )];
    assert_parity("Vec<Self> self-reference", &type_defs);
}

#[test]
fn map_value_self_reference_agrees() {
    let type_defs = vec![dto(
        "IndexNode",
        vec![field(
            "byKey",
            TypeRef::Map(
                Box::new(TypeRef::String),
                Box::new(TypeRef::Named("IndexNode".to_string())),
            ),
        )],
    )];
    assert_parity("Map<String, Self> self-reference", &type_defs);
}

/// The exact reported shape: two independently self-referential types (`DataNode`,
/// `StructureItem`), plus a container (`ProcessResult`) that is not itself self-referential but
/// reaches both only through ordinary `Vec<Named>`/`Option<Named>` fields, and so only becomes
/// classifiable once the fixed point has already promoted its members.
#[test]
fn a_cascading_container_over_two_self_referential_members_agrees() {
    let type_defs = vec![
        dto(
            "DataNode",
            vec![
                field("kind", TypeRef::String),
                field(
                    "children",
                    TypeRef::Vec(Box::new(TypeRef::Named("DataNode".to_string()))),
                ),
            ],
        ),
        dto(
            "StructureItem",
            vec![
                field("label", TypeRef::String),
                field(
                    "children",
                    TypeRef::Vec(Box::new(TypeRef::Named("StructureItem".to_string()))),
                ),
            ],
        ),
        dto(
            "ProcessResult",
            vec![
                field(
                    "structure",
                    TypeRef::Vec(Box::new(TypeRef::Named("StructureItem".to_string()))),
                ),
                field(
                    "data",
                    TypeRef::Optional(Box::new(TypeRef::Named("DataNode".to_string()))),
                ),
            ],
        ),
    ];
    assert_parity("cascading container over two self-referential members", &type_defs);
}

/// A two-hop MUTUAL indirected self-reference (`A` reaches itself only via `B`, and vice versa),
/// not a direct one -- exercises the fixed point actually iterating to convergence rather than a
/// single bootstrap pass.
#[test]
fn mutual_indirected_self_reference_agrees() {
    let type_defs = vec![
        dto(
            "Branch",
            vec![field(
                "leaves",
                TypeRef::Vec(Box::new(TypeRef::Named("Leaf".to_string()))),
            )],
        ),
        dto(
            "Leaf",
            vec![field(
                "branches",
                TypeRef::Vec(Box::new(TypeRef::Named("Branch".to_string()))),
            )],
        ),
    ];
    assert_parity("mutual Vec-indirected self-reference", &type_defs);
}

/// The edge `is_self_reference_through_indirection` deliberately declines: a BARE
/// `Optional<Named(self)>` with no `Vec`/`Map` indirection. Swift's value-type `Optional` cannot
/// represent `struct Foo { var next: Foo? }`, so this must stay opaque on both sides -- a parity
/// test that only ever checks the accepted cases would not catch a future change that widened one
/// side's acceptance past what Swift can actually compile.
#[test]
fn bare_optional_self_reference_stays_opaque_on_both_sides() {
    let type_defs = vec![dto(
        "LinkedNode",
        vec![field(
            "next",
            TypeRef::Optional(Box::new(TypeRef::Named("LinkedNode".to_string()))),
        )],
    )];
    assert_parity("bare Optional<Self> (not indirected)", &type_defs);
}

/// The second proven trigger: a struct with NO self-reference at all, whose only unusual field
/// is a `Map<String, String>` (`HashMap<Box<str>, Box<str>>` at the Rust source, surfacing as
/// `[String: String]`). This shape was reported by a downstream consumer as a second, independent
/// promotion trigger. A `#[alef(skip)]`
/// field (`content: Vec<u8>`) is included to match the real shape and to prove
/// `binding_excluded` filtering agrees on both sides too.
#[test]
fn a_map_field_struct_with_no_self_reference_agrees() {
    let type_defs = vec![dto(
        "DownloadedDocument",
        vec![
            field("url", TypeRef::String),
            field("mimeType", TypeRef::String),
            FieldDef {
                name: "content".to_string(),
                ty: TypeRef::Vec(Box::new(TypeRef::Primitive(crate::core::ir::PrimitiveType::U8))),
                binding_excluded: true,
                ..FieldDef::default()
            },
            field("size", TypeRef::Primitive(crate::core::ir::PrimitiveType::Usize)),
            field("filename", TypeRef::Optional(Box::new(TypeRef::String))),
            field("contentHash", TypeRef::String),
            field(
                "headers",
                TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
            ),
            field("truncated", TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool)),
            field("contentPath", TypeRef::Optional(Box::new(TypeRef::String))),
        ],
    )];
    assert_parity(
        "map-field struct, no self-reference (DownloadedDocument shape)",
        &type_defs,
    );
    // Parity alone would also hold if BOTH classifiers rejected this type, which is precisely how
    // this gate could rot into a vacuous pass: the reported defect is that the binding side
    // promotes it, so a run where neither side does would agree for the wrong reason and still
    // leave the consumer broken. Pin the membership too, so the parity above is known to be
    // parity on a type that is actually first-class. ~keep
    let (binding, _) = both_classifiers(&type_defs);
    assert!(
        binding.contains("DownloadedDocument"),
        "the map-field shape must be first-class on the binding side, else the parity assertion \
         above proves nothing; got: {binding:?}"
    );
}

/// One `serde_json::Value` field must not demote a type that still has a representable field:
/// the binding skips only the unrepresentable field, and the e2e map must agree, or the generated
/// suite renders `.citations()` method calls against a struct whose `role` is a stored property.
#[test]
fn a_struct_with_one_representable_and_one_unrepresentable_field_agrees() {
    let type_defs = vec![dto(
        "AssistantMessage",
        vec![
            field("role", TypeRef::String),
            field(
                "citations",
                TypeRef::Optional(Box::new(TypeRef::Vec(Box::new(TypeRef::Json)))),
            ),
        ],
    )];
    assert_parity("one representable plus one unrepresentable field", &type_defs);

    let (binding, _) = both_classifiers(&type_defs);
    assert!(
        binding.contains("AssistantMessage"),
        "the representable field must keep the type first-class, else parity proves nothing: \
         {binding:?}"
    );
}

fn opaque(name: &str) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        is_opaque: true,
        ..TypeDef::default()
    }
}

fn named(name: &str) -> TypeRef {
    TypeRef::Named(name.to_string())
}

/// A non-`String`-keyed map is unrepresentable, but its *value* can still be an opaque handle.
/// Skipping the field would leave that handle reachable only through an alias the owner never
/// references, so both the map container and every owner of it must fall back to the alias path.
#[test]
fn a_non_string_map_key_does_not_hide_an_opaque_value() {
    let type_defs = vec![
        opaque("Handle"),
        dto(
            "Index",
            vec![field(
                "entries",
                TypeRef::Map(
                    Box::new(TypeRef::Primitive(crate::core::ir::PrimitiveType::U32)),
                    Box::new(named("Handle")),
                ),
            )],
        ),
        dto(
            "Root",
            vec![field("label", TypeRef::String), field("index", named("Index"))],
        ),
    ];
    assert_parity("non-String-keyed map holding an opaque value", &type_defs);
    let (binding, _) = both_classifiers(&type_defs);
    assert!(
        !binding.contains("Index") && !binding.contains("Root"),
        "the opaque value must keep Index — and Root, which owns it — on the alias path: {binding:?}"
    );
}

/// Opaque fallback resolves before recursion: `A.b` is only a recursive storage edge if `B` stays
/// a value type. `B` aliases through its opaque `handle`, so `A` must alias too instead of
/// dropping `b` and stranding the handle.
#[test]
fn a_recursion_edge_into_an_opaque_alias_is_not_omitted() {
    let type_defs = vec![
        opaque("Handle"),
        dto("A", vec![field("label", TypeRef::String), field("b", named("B"))]),
        dto(
            "B",
            vec![
                field("a", TypeRef::Optional(Box::new(named("A")))),
                field("handle", named("Handle")),
            ],
        ),
    ];
    assert_parity("inline recursion into an opaque alias", &type_defs);
    let (binding, _) = both_classifiers(&type_defs);
    assert!(
        !binding.contains("A") && !binding.contains("B"),
        "a recursion edge into an alias must not be dropped to keep A first-class: {binding:?}"
    );
}

/// `Vec`/`Map` allocate, so mutually referenced collection DTOs are finite Swift values. Neither
/// name can bootstrap the other through the plain `Named` rule, so the classifier needs the same
/// collection bootstrap a direct `Vec<Self>` gets.
#[test]
fn mutually_recursive_collection_dtos_are_first_class() {
    let type_defs = vec![
        dto(
            "A",
            vec![
                field("label", TypeRef::String),
                field("children", TypeRef::Vec(Box::new(named("B")))),
            ],
        ),
        dto(
            "B",
            vec![
                field("label", TypeRef::String),
                field("children", TypeRef::Vec(Box::new(named("A")))),
            ],
        ),
    ];
    assert_parity("mutually recursive Vec DTOs", &type_defs);
    let (binding, _) = both_classifiers(&type_defs);
    assert!(
        binding.contains("A") && binding.contains("B"),
        "arrays break the storage recursion, so both DTOs must stay structs: {binding:?}"
    );
}

/// The e2e classifier must apply the binding's exclusion set. An excluded `Child` is an opaque
/// reference in the binding, so `Parent` aliases there; the e2e map must not admit either type and
/// then render property access against aliases.
#[test]
fn an_excluded_child_is_opaque_on_both_sides() {
    let type_defs = vec![
        dto("Child", vec![field("label", TypeRef::String)]),
        dto(
            "Parent",
            vec![field("label", TypeRef::String), field("child", named("Child"))],
        ),
    ];

    let excluded: HashSet<String> = ["Child".to_string()].into_iter().collect();
    let (binding, e2e) = classifier_sets(&type_defs, &[], &excluded);
    assert_eq!(
        binding,
        e2e,
        "binding and e2e must agree after exclusions -- binding only: {:?}, e2e only: {:?}",
        binding.difference(&e2e).collect::<Vec<_>>(),
        e2e.difference(&binding).collect::<Vec<_>>()
    );
    assert!(
        !binding.contains("Child") && !binding.contains("Parent"),
        "an excluded Child, and its owner, must stay aliases: {binding:?}"
    );

    // Control: without the exclusion both are first-class, so the assertion above is not passing
    // because the classifier rejects the shape for an unrelated reason.
    let (unexcluded_binding, unexcluded_e2e) = classifier_sets(&type_defs, &[], &HashSet::new());
    assert_eq!(unexcluded_binding, unexcluded_e2e);
    assert!(
        unexcluded_binding.contains("Child") && unexcluded_binding.contains("Parent"),
        "the unexcluded shape must be first-class on both sides: {unexcluded_binding:?}"
    );
}

/// A type excluded by `[crates.exclude].types` is opaque to the binding even though it is still
/// present in the IR slices e2e receives. The e2e exclusion set must include it, or the e2e
/// classifier promotes parents that the binding emits as `RustBridge` typealiases.
#[test]
fn excluded_configured_type_stays_opaque_in_e2e_classification() {
    let mut leaf = dto("ExcludedLeaf", vec![field("name", TypeRef::String)]);
    leaf.rust_path = "fixture::ExcludedLeaf".to_string();
    let mut parent = dto(
        "Parent",
        vec![field("leaf", TypeRef::Named("ExcludedLeaf".to_string()))],
    );
    parent.rust_path = "fixture::Parent".to_string();
    let types = vec![leaf, parent];
    let config = crate::core::config::ResolvedCrateConfig {
        exclude: crate::core::config::ExcludeConfig {
            types: vec!["fixture::ExcludedLeaf".to_string()],
            ..Default::default()
        },
        ..Default::default()
    };
    let excluded = super::values::backend_exclude_types(&config, &types, &[], &[]);
    assert!(excluded.contains("ExcludedLeaf"), "{excluded:?}");
    let map = super::values::build_swift_first_class_map_with_exclusions(
        &types,
        &[],
        &excluded,
        &E2eConfig::default(),
        &CallConfig::default(),
    );
    assert!(
        !map.is_first_class(Some("Parent")),
        "parent must stay an opaque typealias"
    );
    assert!(!map.is_first_class(Some("ExcludedLeaf")));
}
