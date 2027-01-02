//! Tests of the `dart:ffi` binding's hand-written marshalling (`[crates.dart] wrapper_tests`).
//!
//! The readers and writers are private to the binding library, so it gains two entry points that
//! reach them. Which types they name is read from the emitted Dart.

use std::fmt::Write as _;
use std::path::PathBuf;

use crate::codegen::wrapper_samples::{Samples, samples};
use crate::core::backend::GeneratedFile;
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::ApiSurface;

/// The names of the entry points, which the package's public library hides.
pub(super) const ENTRY_POINTS: &str = "alefCodecRoundTrip, alefNativeRoundTrip";

/// Append the entry points to `content` and return the test file.
pub(super) fn generate(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    module_name: &str,
    content: &mut String,
) -> anyhow::Result<GeneratedFile> {
    let empty = Default::default();
    let skips = config.dart.as_ref().map_or(&empty, |dart| &dart.wrapper_test_skips);
    let Samples {
        mut cases,
        mut not_covered,
    } = samples(api, skips, "crates.dart.wrapper_test_skips")?;
    cases.retain(|case| {
        let name = &case.type_name;
        // A class named by both `_alefRead` and `_alefWire` is one the wrappers pass both ways.
        let both = content.contains(&format!(" _alefRead{name}(")) && content.contains(&format!(" _alefWire{name}("));
        if !both {
            not_covered.insert(name.clone(), "no wrapper passes it both ways".into());
        }
        both
    });

    let mut codec = String::new();
    let mut native = String::new();
    let mut native_labels = Vec::new();
    let mut types: Vec<&str> = cases.iter().map(|case| case.type_name.as_str()).collect();
    types.dedup();
    for name in types {
        let _ = writeln!(codec, "  '{name}' => _alefWire{name}(_alefRead{name}(json)),");
        let has = |symbol: String| content.contains(&symbol);
        if has(format!(" _alefTake{name}(")) && has(format!(" _alef{name}FromJson")) {
            let _ = writeln!(
                native,
                "  '{name}' => _alefWire{name}(\n    \
                 _alefTake{name}(_alefHandle(_alef{name}FromJson, _alefWire{name}(_alefRead{name}(json)))),\n  ),"
            );
            native_labels.extend(cases.iter().filter(|c| c.type_name == name).map(|c| c.label.clone()));
        } else {
            not_covered.insert(
                format!("{name} (native round trip)"),
                "no wrapper both sends it to and takes it from the native library".into(),
            );
        }
    }
    for (function, arms) in [("alefCodecRoundTrip", codec), ("alefNativeRoundTrip", native)] {
        let _ = write!(
            content,
            "\n/// For the generated wrapper tests.\nObject? {function}(String type, Object? json) => switch (type) {{\n\
             {arms}  _ => throw ArgumentError.value(type, 'type'),\n}};\n"
        );
    }

    if !api.errors.is_empty() {
        not_covered.insert("error mapping".into(), "native failures are not provoked".into());
    }
    let package = config.dart_pubspec_name();
    let mut test = format!(
        "import 'dart:convert';\n\nimport 'package:{package}/src/{module_name}_ffi.dart';\n\
         import 'package:test/test.dart';\n\nvoid main() {{\n"
    );
    for case in &cases {
        let mut functions = vec![("codec", "alefCodecRoundTrip")];
        if native_labels.contains(&case.label) {
            functions.push(("native", "alefNativeRoundTrip"));
        }
        for (kind, function) in functions {
            let _ = write!(
                test,
                "  test({}, () {{\n    final json = jsonDecode({});\n    \
                 expect({function}('{}', json), equals(json));\n  }});\n",
                literal(&format!("{kind} {}", case.label)),
                literal(&case.json),
                case.type_name,
            );
        }
    }
    for (name, reason) in &not_covered {
        let _ = writeln!(
            test,
            "  test({}, () {{}}, skip: {});",
            literal(&format!("not covered: {name}")),
            literal(reason)
        );
    }
    test.push_str("}\n");
    Ok(GeneratedFile {
        path: PathBuf::from("packages/dart/test/alef_wrapper_test.dart"),
        content: test,
        generated_header: true,
    })
}

fn literal(text: &str) -> String {
    // A JSON string is a valid Dart string literal once `$` no longer starts an interpolation.
    serde_json::Value::from(text).to_string().replace('$', "\\$")
}
