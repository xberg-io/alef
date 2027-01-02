//! An xunit project testing the generated binding's own wrappers (`[crates.csharp] wrapper_tests`).
//!
//! Which types and native symbols the tests name is read from the emitted C#, so a test can only
//! name what the binding really declares.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::codegen::naming::csharp_type_name;
use crate::codegen::wrapper_samples::{Samples, samples};
use crate::core::backend::GeneratedFile;
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::ApiSurface;
use crate::core::template_versions::nuget;

const TESTS: &str = include_str!("AlefWrapperTests.cs.template");
const PROJECT: &str = include_str!("WrapperTests.csproj.template");

/// The test project for the C# sources in `files`, which `base_path` holds.
pub(super) fn generate(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    base_path: &Path,
    wrapper_class: &str,
    files: &[GeneratedFile],
) -> anyhow::Result<Vec<GeneratedFile>> {
    let empty = Default::default();
    let skips = config.csharp.as_ref().map_or(&empty, |c| &c.wrapper_test_skips);
    let namespace = config.csharp_namespace();
    let source = |name: &str| {
        files
            .iter()
            .find(|file| file.path.file_name().is_some_and(|f| f == name))
            .map(|file| file.content.as_str())
    };
    let Samples {
        mut cases,
        mut not_covered,
    } = samples(api, skips, "crates.csharp.wrapper_test_skips")?;
    cases.retain(|case| {
        let emitted = source(&format!("{}.cs", csharp_type_name(&case.type_name))).is_some();
        if !emitted {
            not_covered.insert(case.type_name.clone(), "C# has no type of this name".into());
        }
        emitted
    });

    let natives = source("NativeMethods.cs").unwrap_or_default();
    let mut codec = String::new();
    let mut native = Vec::new();
    for case in &cases {
        let name = csharp_type_name(&case.type_name);
        let _ = writeln!(
            codec,
            "        [{}] = (typeof({name}), {}),",
            literal(&case.label),
            literal(&case.json)
        );
        if ["FromJson", "ToJson", "Free"]
            .iter()
            .all(|suffix| natives.contains(&format!(" {name}{suffix}(")))
        {
            native.push(literal(&case.label));
        } else {
            not_covered.insert(
                format!("{name} (native round trip)"),
                "the C# binding declares no FromJson, ToJson and Free for it".into(),
            );
        }
    }

    let handles: Vec<String> = files
        .iter()
        .filter_map(|file| {
            let name = file.path.file_stem()?.to_str()?;
            let declared = format!("public sealed class {name} : IDisposable");
            file.content.contains(&declared).then(|| format!("typeof({name})"))
        })
        .collect();
    if !config.trait_bridges.is_empty() {
        not_covered.insert("trait bridges".into(), "no C# stubs are generated for them".into());
    }
    if !api.errors.is_empty() {
        not_covered.insert("error mapping".into(), "native failures are not provoked".into());
    }
    let skipped: String = not_covered
        .iter()
        .map(|(name, reason)| format!("        {{ {}, {} }},\n", literal(name), literal(reason)))
        .collect();

    let tests = TESTS
        .replace("@NAMESPACE@", &namespace)
        .replace("@WRAPPER@", &format!("{namespace}.{wrapper_class}"))
        .replace("@NATIVE_CASES@", &native.join(", "))
        .replace("@HANDLES@", &handles.join(", "))
        .replace("@NOT_COVERED@", &skipped)
        .replace("@CASES@", &codec);

    let directory = base_path.with_file_name(format!("{namespace}.WrapperTests"));
    let root: PathBuf = directory.components().map(|_| Path::new("..")).collect();
    let project = PROJECT
        .replace("@NAMESPACE@", &namespace)
        .replace("@ROOT@", &format!("{}/", root.to_string_lossy().replace('\\', "/")))
        .replace("@LIBRARY@", &config.ffi_lib_name())
        .replace("@TEST_SDK@", nuget::MICROSOFT_NET_TEST_SDK)
        .replace("@XUNIT@", nuget::XUNIT)
        .replace("@RUNNER@", nuget::XUNIT_RUNNER_VISUALSTUDIO);

    Ok([
        ("AlefWrapperTests.cs".to_string(), tests),
        (format!("{namespace}.WrapperTests.csproj"), project),
    ]
    .into_iter()
    .map(|(name, content)| GeneratedFile {
        path: directory.join(name),
        content,
        generated_header: true,
    })
    .collect())
}

fn literal(text: &str) -> String {
    // A JSON string is a valid C# string literal: neither side of a sample has control characters.
    serde_json::Value::from(text).to_string()
}
