//! Swift Testing cases for the generated binding's own wrappers (`[crates.swift] wrapper_tests`).
//!
//! Which types and conversions the tests name is read from the emitted Swift, so a test can only
//! name what the binding really declares.

use std::collections::HashSet;
use std::fmt::Write as _;

use crate::codegen::wrapper_samples::{Sample, Samples, samples, unique_name};
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::ApiSurface;

const HELPERS: &str = r#"
private func alefExpectSameJson<T: Encodable>(
    _ expected: String, _ value: T, sourceLocation: SourceLocation = #_sourceLocation
) throws {
    let encoded = try JSONEncoder().encode(value)
    let left = try JSONSerialization.jsonObject(with: Data(expected.utf8), options: .fragmentsAllowed)
    let right = try JSONSerialization.jsonObject(with: encoded, options: .fragmentsAllowed)
    #expect(
        left as? NSObject == right as? NSObject,
        "expected \(expected), got \(String(decoding: encoded, as: UTF8.self))", sourceLocation: sourceLocation)
}

private func alefDecode<T: Decodable>(_ type: T.Type, _ json: String) throws -> T {
    try JSONDecoder().decode(type, from: Data(json.utf8))
}
"#;

/// The test file for the emitted `module` source.
pub(super) fn generate(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    module_name: &str,
    module: &str,
) -> anyhow::Result<String> {
    let empty = Default::default();
    let skips = config.swift.as_ref().map_or(&empty, |swift| &swift.wrapper_test_skips);
    let Samples {
        mut cases,
        mut not_covered,
    } = samples(api, skips, "crates.swift.wrapper_test_skips")?;
    cases.retain(|case| {
        let emitted = ["struct", "enum"]
            .iter()
            .any(|kind| module.contains(&format!("public {kind} {}: Codable", case.type_name)));
        if !emitted {
            not_covered.insert(case.type_name.clone(), "Swift has no Codable type of this name".into());
        }
        emitted
    });

    // Swift Testing, unlike XCTest, ships with the command line tools too.
    let mut out = format!(
        "import Foundation\nimport Testing\n\n@testable import {module_name}\n{HELPERS}\n\
         /// Tests of the generated wrappers: Codable conformances and conversions through Rust.\n\
         @Suite struct AlefWrapperTests {{"
    );
    let mut names = HashSet::new();
    for Sample { type_name, label, json } in &cases {
        let (name, json) = (unique_name(identifier(label), &mut names), literal(json));
        let _ = write!(
            out,
            "\n    @Test func codec_{name}() throws {{\n        let json = {json}\n        \
             try alefExpectSameJson(json, alefDecode({type_name}.self, json))\n    }}\n"
        );
        if module.contains(&format!("init(_ rb: RustBridge.{type_name}Ref)"))
            && module.contains(&format!("func intoRust() throws -> RustBridge.{type_name} "))
        {
            let _ = write!(
                out,
                "\n    @Test func native_{name}() throws {{\n        let json = {json}\n        \
                 let value = try alefDecode({type_name}.self, json)\n        \
                 try alefExpectSameJson(json, {type_name}(value.intoRust()))\n    }}\n"
            );
        } else {
            not_covered.insert(
                format!("{type_name} (native round trip)"),
                "the Swift binding has no conversion both ways".into(),
            );
        }
    }
    if api.types.iter().any(|typ| typ.is_opaque && !typ.is_trait) {
        not_covered.insert(
            "handle lifecycle".into(),
            "ARC frees handles; there is no call to test".into(),
        );
    }
    if !config.trait_bridges.is_empty() {
        not_covered.insert("trait bridges".into(), "no Swift stubs are generated for them".into());
    }
    if !api.errors.is_empty() {
        not_covered.insert("error mapping".into(), "native failures are not provoked".into());
    }
    let mut names = HashSet::new();
    for (name, reason) in &not_covered {
        let _ = write!(
            out,
            "\n    @Test(.disabled({})) func notCovered_{}() {{}}\n",
            literal(&format!("{name}: {reason}")),
            unique_name(identifier(name), &mut names)
        );
    }
    out.push_str("}\n");
    Ok(out)
}

fn identifier(label: &str) -> String {
    label
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

fn literal(text: &str) -> String {
    // A JSON string is a valid Swift string literal: neither side of a sample has control characters.
    serde_json::Value::from(text).to_string()
}
