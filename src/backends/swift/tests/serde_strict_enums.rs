use crate::backends::swift::SwiftBackend;
use crate::core::backend::Backend;
use crate::core::config::{NewAlefConfig, ResolvedCrateConfig};
use crate::core::ir::ApiSurface;
use crate::test_support::{spawn_from_stable_dir, toolchain};

const ENUMS: [&str; 4] = ["Scheme", "Adjacent", "External", "Open"];

/// Each probe is a generated enum, a wire document and whether the Rust enum accepts it. The
/// expectations are what `serde_json` does with the fixture types: an internally tagged unit
/// variant ignores unknown keys even under `deny_unknown_fields`. ~keep
const PROBES: [(&str, &str, bool); 24] = [
    (
        "Scheme",
        r#"{"type":"http","scheme":"bearer","bearerFormat":"JWT"}"#,
        true,
    ),
    (
        "Scheme",
        r#"{"type":"http","scheme":"bearer","bearer_format":"JWT"}"#,
        false,
    ),
    ("Scheme", r#"{"type":"anonymous","extra":1}"#, true),
    ("Adjacent", r#"{"kind":"sized","body":{"size":1}}"#, true),
    ("Adjacent", r#"{"kind":"sized","body":{"size":1,"extra":2}}"#, false),
    ("Adjacent", r#"{"kind":"sized","body":{"size":1},"extra":2}"#, false),
    ("Adjacent", r#"{"kind":"named","body":"a","extra":2}"#, false),
    ("Adjacent", r#"{"kind":"empty","extra":2}"#, false),
    ("External", r#"{"sized":{"size":1}}"#, true),
    ("External", r#"{"sized":{"size":1,"extra":2}}"#, false),
    ("External", r#"{"sized":{"size":1},"extra":2}"#, false),
    ("External", r#"{"named":"a"}"#, true),
    ("External", r#""empty""#, true),
    ("Open", r#"{"type":"sized","size":1,"extra":2}"#, true),
    ("External", r#"{"sized":{"size":1,"maxSize":2}}"#, true),
    ("External", r#"{"sized":{"size":1,"max_size":2}}"#, false),
    ("External", r#"{"loud":{"LEVEL":1}}"#, true),
    ("External", r#"{"sized":{"length":1}}"#, true),
    ("External", r#"{"sized":{"size":1,"length":1}}"#, false),
    ("Adjacent", r#"{"kind":"sized","body":{"length":1}}"#, true),
    ("Adjacent", r#"{"kind":"sized","body":{"size":1,"length":1}}"#, false),
    ("Scheme", r#"{"type":"http","scheme":"bearer","token_url":"u"}"#, true),
    ("Scheme", r#"{"type":"http","scheme":"bearer","tokenUrl":"u"}"#, true),
    (
        "Scheme",
        r#"{"type":"http","scheme":"bearer","token":"u","tokenUrl":"u"}"#,
        false,
    ),
];

/// Documents in the form Rust writes them, which Swift must write back unchanged.
const ROUND_TRIPS: [(&str, &str); 3] = [
    ("External", r#"{"sized":{"size":1,"maxSize":2}}"#),
    ("External", r#"{"loud":{"LEVEL":1}}"#),
    ("Scheme", r#"{"type":"http","scheme":"bearer","token":"u"}"#),
];

fn fixture_api() -> ApiSurface {
    let directory = tempfile::tempdir().expect("create real Rust source directory");
    let path = directory.path().join("lib.rs");
    std::fs::write(&path, include_str!("fixtures/serde_strict_enum_types.rs")).unwrap();
    let api = crate::extract::extractor::extract(&[path.as_path()], "sample", "0.1.0", None).unwrap();
    assert_eq!(api.enums.len(), ENUMS.len(), "extract every fixture enum");
    api
}

fn configuration(swift: &str) -> ResolvedCrateConfig {
    let source = format!(
        "[workspace]\nlanguages = [\"swift\"]\n[[crates]]\nname = \"sample\"\n\
         sources = [\"src/lib.rs\"]\n[crates.swift]\n{swift}\n"
    );
    let parsed: NewAlefConfig = toml::from_str(&source).expect("parse Swift configuration");
    parsed.resolve().unwrap().remove(0)
}

fn declarations(config: &ResolvedCrateConfig) -> String {
    let files = SwiftBackend.generate_bindings(&fixture_api(), config).unwrap();
    ENUMS
        .iter()
        .map(|name| {
            let marker = format!("public enum {name}:");
            let file = files
                .iter()
                .find(|file| file.content.contains(&marker))
                .unwrap_or_else(|| panic!("no generated {marker}"));
            let start = file.content.find(&marker).unwrap();
            let end = start + file.content[start..].find("\n}").expect("enum closing brace") + 2;
            file.content[start..end].to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Compile the generated enums and report, per probe, whether decoding succeeded.
fn decode(swift: &std::path::Path, declarations: &str) -> Vec<bool> {
    let calls = PROBES
        .iter()
        .map(|(name, wire, _)| format!("probe({name}.self, #\"{wire}\"#)\n"))
        .chain(
            ROUND_TRIPS
                .iter()
                .map(|(name, wire)| format!("roundTrip({name}.self, #\"{wire}\"#)\n")),
        )
        .collect::<String>();
    let program = format!(
        "import Foundation\n{declarations}\n\
         func probe<T: Decodable>(_ type: T.Type, _ wire: String) {{\n    \
         print((try? JSONDecoder().decode(type, from: Data(wire.utf8))) != nil)\n}}\n\
         func roundTrip<T: Codable>(_ type: T.Type, _ wire: String) {{\n    \
         func object(_ data: Data) -> NSDictionary? {{ try? JSONSerialization.jsonObject(with: data) as? NSDictionary }}\n    \
         let value = try? JSONDecoder().decode(type, from: Data(wire.utf8))\n    \
         let written = value.flatMap {{ try? JSONEncoder().encode($0) }}\n    \
         print(written.flatMap(object) != nil && written.flatMap(object) == object(Data(wire.utf8)))\n}}\n{calls}"
    );
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("probe.swift");
    std::fs::write(&path, program).unwrap();
    let output = spawn_from_stable_dir(swift)
        .arg(&path)
        .output()
        .expect("invoke the real Swift compiler");
    assert!(
        output.status.success(),
        "generated Swift must compile and run\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let accepted: Vec<bool> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| line.parse().expect("one boolean per probe"))
        .collect();
    assert_eq!(accepted.len(), PROBES.len() + ROUND_TRIPS.len(), "every probe reports");
    accepted
}

#[test]
fn should_reject_the_unknown_keys_the_rust_enum_rejects() {
    let Some(swift) = toolchain::SWIFT.open() else { return };
    let accepted = decode(&swift, &declarations(&configuration("")));
    let expected = PROBES
        .iter()
        .copied()
        .chain(ROUND_TRIPS.iter().map(|(name, wire)| (*name, *wire, true)));
    let wrong: Vec<String> = expected
        .zip(accepted)
        .filter(|((_, _, expected), accepted)| expected != accepted)
        .map(|((name, wire, _), accepted)| format!("{name} {wire} gave {accepted}"))
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn should_read_variant_level_rename_all_as_the_case_of_its_fields() {
    let api = fixture_api();
    let external = api.enums.iter().find(|en| en.name == "External").unwrap();
    let loud = external.variants.iter().find(|variant| variant.name == "Loud").unwrap();
    assert_eq!(loud.serde_rename, None);
    assert_eq!(loud.fields[0].serde_rename.as_deref(), Some("LEVEL"));
}

#[test]
fn should_ignore_unknown_keys_for_a_lenient_enum() {
    let Some(swift) = toolchain::SWIFT.open() else { return };
    let config = configuration("lenient_serde_types = [\"Scheme\"]");
    let accepted = decode(&swift, &declarations(&config));
    assert!(accepted[1], "a lenient enum ignores the unknown key");
    assert!(!accepted[4], "an unlisted enum stays strict");
}
