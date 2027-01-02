//! JUnit tests for the generated binding's own wrappers (`[crates.java] wrapper_tests`).
//!
//! Which classes and native symbols the tests name is read from the emitted Java, so a test can
//! only name what the binding really declares.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::codegen::wrapper_samples::{Samples, samples};
use crate::core::backend::GeneratedFile;
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::ApiSurface;

const TEMPLATE: &str = include_str!("AlefWrapperTest.java.template");
/// Characters of a sample per source line, which keeps lines within the generated Checkstyle limit
/// and every constant within Java's 65535 bytes.
const LITERAL_CHARS: usize = 80;
/// Cases one method adds, which keeps each method within the 65535 bytes Java allows its code.
const CASES_PER_METHOD: usize = 20;

/// The test file for the Java sources in `files`, which live in `package` under `base_path`.
pub(super) fn generate(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    base_path: &Path,
    package: &str,
    main_class: &str,
    files: &[GeneratedFile],
) -> anyhow::Result<GeneratedFile> {
    let java = config.java.as_ref();
    let empty = Default::default();
    let skips = java.map_or(&empty, |java| &java.wrapper_test_skips);
    let source = |name: &str| {
        files
            .iter()
            .find(|file| file.path.file_name().is_some_and(|f| f == name))
            .map(|file| file.content.as_str())
    };
    let Samples {
        mut cases,
        mut not_covered,
    } = samples(api, skips, "crates.java.wrapper_test_skips")?;
    cases.retain(|case| {
        let emitted = source(&format!("{}.java", case.type_name)).is_some();
        if !emitted {
            not_covered.insert(case.type_name.clone(), "Java has no class of this name".into());
        }
        emitted
    });

    let native_lib = source("NativeLib.java").unwrap_or_default();
    let prefix = config.ffi_prefix().to_uppercase();
    let mut codec = Vec::new();
    let mut native = Vec::new();
    for case in &cases {
        let value = format!(
            "new Case({}, {}.class,\n                {})",
            literal(&case.label),
            case.type_name,
            literal(&case.json)
        );
        codec.push(format!("        cases.add({value});\n"));
        let stem = heck::AsShoutySnakeCase(&case.type_name).to_string();
        let handle = |suffix: &str| format!("{prefix}_{stem}_{suffix}");
        let free_string = format!("{prefix}_FREE_STRING");
        let symbols = [handle("FROM_JSON"), handle("TO_JSON"), handle("FREE"), free_string];
        if symbols
            .iter()
            .all(|symbol| native_lib.contains(&format!("MethodHandle {symbol} ")))
        {
            let [from, to, free, free_string] = symbols;
            native.push(format!(
                "        cases.add(new NativeCase(\n                {value},\n                NativeLib.{from},\n                NativeLib.{to},\n                NativeLib.{free},\n                NativeLib.{free_string}));\n"
            ));
        } else {
            not_covered.insert(
                format!("{} (native round trip)", case.type_name),
                "the Java binding declares no from_json, to_json and free for it".into(),
            );
        }
    }

    let handles: Vec<String> = files
        .iter()
        .filter_map(|file| {
            let name = file.path.file_stem()?.to_str()?;
            let declared = format!("public class {name} implements AutoCloseable");
            file.content.contains(&declared).then(|| format!("{name}.class"))
        })
        .collect();
    let mapper_owners: Vec<String> = [main_class, "JsonUtil"]
        .into_iter()
        .filter(|name| source(&format!("{name}.java")).is_some())
        .map(|name| format!("{name}.class"))
        .collect();
    if !config.trait_bridges.is_empty() {
        not_covered.insert("trait bridges".into(), "no Java stubs are generated for them".into());
    }
    if !api.errors.is_empty() {
        not_covered.insert("error mapping".into(), "native failures are not provoked".into());
    }
    let skipped: Vec<String> = not_covered
        .iter()
        .map(|(name, reason)| {
            format!(
                "        cases.add(skipped({},\n                {}));\n",
                literal(name),
                literal(reason)
            )
        })
        .collect();
    let methods = [
        list_method("codecCases", "Case", &codec),
        list_method("nativeCases", "NativeCase", &native),
        list_method("skippedCases", "DynamicTest", &skipped),
    ]
    .concat();

    let content = TEMPLATE
        .replace("@PACKAGE@", package)
        .replace("@HANDLES@", &handles.join(", "))
        .replace("@MAPPER_OWNERS@", &mapper_owners.join(", "))
        .replace("@CASE_METHODS@", &methods);
    Ok(GeneratedFile {
        path: test_root(base_path, package).join("AlefWrapperTest.java"),
        content,
        generated_header: true,
    })
}

/// A method `name` listing what `statements` add, [`CASES_PER_METHOD`] to a helper.
fn list_method(name: &str, element: &str, statements: &[String]) -> String {
    let mut calls = String::new();
    let mut helpers = String::new();
    for (index, batch) in statements.chunks(CASES_PER_METHOD).enumerate() {
        let _ = writeln!(calls, "        {name}{index}(cases);");
        let _ = write!(
            helpers,
            "    private static void {name}{index}(List<{element}> cases) {{\n{}    }}\n\n",
            batch.concat()
        );
    }
    format!(
        "    private static List<{element}> {name}() {{\n        var cases = new ArrayList<{element}>();\n\
         {calls}        return cases;\n    }}\n\n{helpers}"
    )
}

/// Maven's `src/test/java` beside the package's sources, which alef also emits without `src/main`.
fn test_root(base_path: &Path, package: &str) -> PathBuf {
    let package_path = package.replace('.', "/");
    let base = base_path.to_string_lossy().replace('\\', "/");
    let root = base.trim_end_matches('/').trim_end_matches(&package_path);
    let root = root.trim_end_matches('/');
    let root = root.strip_suffix("src/main/java").unwrap_or(root);
    Path::new(root).join("src/test/java").join(package_path)
}

fn literal(text: &str) -> String {
    // A JSON string is a valid Java string literal: neither side of a sample has control characters.
    let quote = |part: &[char]| serde_json::Value::from(part.iter().collect::<String>()).to_string();
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= LITERAL_CHARS {
        return quote(&chars);
    }
    let parts: Vec<String> = chars.chunks(LITERAL_CHARS).map(quote).collect();
    format!(
        "String.join(\"\",\n                {})",
        parts.join(",\n                ")
    )
}
