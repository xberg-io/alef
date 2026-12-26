//! Assertions on a field a first-class struct holds as an untyped `JSONValue?`.

use crate::backends::swift::gen_bindings::dto::{FirstClassClassifier, InlineRecursion, untyped_fields};
use crate::core::config::ResolvedCrateConfig;
use crate::core::config::extras::Language;
use crate::core::ir::{EnumDef, TypeDef};
use crate::e2e::codegen::field_skip::FieldSkip;
use crate::e2e::fixture::Assertion;
use std::collections::{HashMap, HashSet};
use std::fmt::Write;

/// The stand-in fields of every first-class struct, by type name.
pub(super) fn fields_by_type(
    config: &ResolvedCrateConfig,
    type_defs: &[TypeDef],
    enums: &[EnumDef],
) -> HashMap<String, HashSet<String>> {
    let swift = config.swift.as_ref();
    let exclude_types = swift
        .map(|s| s.exclude_types.iter().cloned().collect())
        .unwrap_or_default();
    let exclude_fields = swift
        .map(|s| s.exclude_fields.iter().cloned().collect())
        .unwrap_or_default();
    let features = crate::codegen::cfg::enabled_features_for_language(config, Language::Swift);
    let features: HashSet<&str> = features.iter().map(String::as_str).collect();
    let classifier = FirstClassClassifier::classify(type_defs, enums, &exclude_types);
    let recursion = InlineRecursion::new(type_defs.iter().filter(|ty| !exclude_types.contains(&ty.name)));
    type_defs
        .iter()
        .map(|ty| {
            let fields = untyped_fields(ty, &classifier, &recursion, &exclude_fields, &features);
            (ty.name.clone(), fields.iter().map(|field| field.name.clone()).collect())
        })
        .collect()
}

/// Whether `path` ends on a stand-in field. A path that goes on into one is not a leaf.
pub(super) fn is_leaf(
    path: &str,
    root_type: Option<&str>,
    field_types: &HashMap<String, HashMap<String, String>>,
    stand_ins: &HashMap<String, HashSet<String>>,
) -> bool {
    let (parents, leaf) = path
        .rsplit_once('.')
        .map_or((None, path), |(parents, leaf)| (Some(parents), leaf));
    let Some(root) = root_type.map(str::to_string) else {
        return false;
    };
    let owner = parents
        .into_iter()
        .flat_map(|parents| parents.split('.'))
        .try_fold(root, |owner, segment| {
            let name = segment.split_once('[').map_or(segment, |(name, _)| name);
            field_types.get(&owner)?.get(name).cloned()
        });
    owner.is_some_and(|owner| stand_ins.get(&owner).is_some_and(|fields| fields.contains(leaf)))
}

/// Assert on the `JSONValue?` at `expr`.
pub(super) fn render(out: &mut String, assertion: &Assertion, field: &str, expr: &str) {
    const EMPTY: &str = "[nil, .null, .string(\"\"), .array([]), .object([:])]";
    let line = match (assertion.assertion_type.as_str(), &assertion.value) {
        ("equals", Some(value)) => {
            let json = crate::e2e::escape::escape_swift(&value.to_string());
            format!("XCTAssertEqual({expr}, try JSONDecoder().decode(JSONValue.self, from: Data(\"{json}\".utf8)))")
        }
        ("not_empty", _) => format!("XCTAssertFalse({EMPTY}.contains({expr}), \"expected a value\")"),
        ("is_empty", _) => format!("XCTAssertTrue({EMPTY}.contains({expr}), \"expected no value\")"),
        _ => format!("// skipped: {}", FieldSkip::UntypedValueInSwift.message(field)),
    };
    let _ = writeln!(out, "        {line}");
}
