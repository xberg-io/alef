//! JUnit tests for the generated binding's own Kotlin wrappers
//! (`[crates.kotlin_android] wrapper_tests`).
//!
//! Which classes the tests name is read from the emitted Kotlin, so a test can only name what the
//! binding really declares. The tests run on the host JVM and load no native library.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::Path;

use crate::codegen::wrapper_samples::{Samples, samples, unique_name};
use crate::core::backend::GeneratedFile;
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::ApiSurface;

/// Characters of a sample per source line, which keeps every constant within the JVM's 65535 bytes.
const LITERAL_CHARS: usize = 80;

/// The test file for the Kotlin sources in `files`.
pub(super) fn generate(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    package_root: &Path,
    package: &str,
    files: &[GeneratedFile],
) -> anyhow::Result<GeneratedFile> {
    let empty = Default::default();
    let skips = config.kotlin_android.as_ref().map_or(&empty, |k| &k.wrapper_test_skips);
    let stems: Vec<(&str, &str)> = files
        .iter()
        .filter_map(|file| Some((file.path.file_stem()?.to_str()?, file.content.as_str())))
        .collect();
    let mapper = stems
        .iter()
        .find(|(name, content)| name.ends_with("BridgeJson") && content.contains("val mapper"))
        .map(|(name, _)| format!("{name}.mapper"));
    let Samples {
        mut cases,
        mut not_covered,
    } = samples(api, skips, "crates.kotlin_android.wrapper_test_skips")?;
    cases.retain(|case| {
        let emitted = mapper.is_some() && stems.iter().any(|(name, _)| *name == case.type_name);
        if !emitted {
            not_covered.insert(
                case.type_name.clone(),
                "Kotlin has no type or JSON mapper for it".into(),
            );
        }
        emitted
    });

    // A handle class can share a file with others.
    let handles = stems.iter().flat_map(|(_, content)| {
        content.lines().filter_map(|line| {
            line.split_once("class ")?
                .1
                .split_once(" internal constructor(handle: Long)")
                .map(|(name, _)| name)
        })
    });
    let mut out = format!(
        "package {package}\n\n\
         import org.junit.Assert.assertEquals\nimport org.junit.Assert.assertTrue\n\
         import org.junit.Ignore\nimport org.junit.Test\n\n\
         /** Tests of the generated wrappers: JSON codecs and closed handles. */\n\
         class AlefWrapperTest {{\n"
    );
    if let Some(mapper) = &mapper {
        let _ = write!(
            out,
            "    private fun assertRoundTrip(type: Class<*>, json: String) {{\n        \
             val mapper = {mapper}\n        \
             val encoded = mapper.writerFor(type).writeValueAsString(mapper.readValue(json, type))\n        \
             assertEquals(encoded, mapper.readTree(json), mapper.readTree(encoded))\n    }}\n"
        );
    }
    let mut names = HashSet::new();
    for case in &cases {
        let _ = write!(
            out,
            "\n    @Test\n    fun {}() {{\n        assertRoundTrip(\n            {}::class.java,\n            {},\n        )\n    }}\n",
            unique_name(format!("codec{}", identifier(&case.label)), &mut names),
            case.type_name,
            literal(&case.json)
        );
    }
    for handle in handles {
        // A closed handle is zero, so no method may reach the native library, which is not loaded.
        let _ = write!(
            out,
            "\n    @Test\n    fun closed{handle}() {{\n        \
             val handle = {handle}(0L)\n        handle.close()\n        handle.close()\n        \
             {handle}::class.java.declaredMethods\n            \
             .filter {{ java.lang.reflect.Modifier.isPublic(it.modifiers) && it.parameterCount == 0 }}\n            \
             .filter {{ it.name != \"close\" && '$' !in it.name && !java.lang.reflect.Modifier.isStatic(it.modifiers) }}\n            \
             .forEach {{ method ->\n                \
             val failure = runCatching {{ method.invoke(handle) }}.exceptionOrNull()\n                \
             assertTrue(\"${{method.name}}: $failure\", failure?.cause is IllegalStateException)\n            }}\n    }}\n"
        );
    }
    not_covered.insert(
        "native round trip".into(),
        "the JNI bridge exposes no from_json and to_json".into(),
    );
    if !config.trait_bridges.is_empty() {
        not_covered.insert("trait bridges".into(), "no Kotlin stubs are generated for them".into());
    }
    if !api.errors.is_empty() {
        not_covered.insert("error mapping".into(), "native failures are not provoked".into());
    }
    for (name, reason) in &not_covered {
        let _ = write!(
            out,
            "\n    @Test\n    @Ignore({})\n    fun {}() = Unit\n",
            constant(&format!("{name}: {reason}")),
            unique_name(format!("notCovered{}", identifier(name)), &mut names)
        );
    }
    out.push_str("}\n");

    Ok(GeneratedFile {
        path: package_root
            .join("src/test/kotlin")
            .join(package.replace('.', "/"))
            .join("AlefWrapperTest.kt"),
        content: out,
        generated_header: true,
    })
}

fn identifier(label: &str) -> String {
    label
        .split(|c: char| !c.is_ascii_alphanumeric())
        .map(|part| {
            let mut chars = part.chars();
            chars
                .next()
                .map(|first| first.to_ascii_uppercase().to_string() + chars.as_str())
                .unwrap_or_default()
        })
        .collect()
}

/// `text` as literals of one source line each.
fn quoted(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    // A JSON string is a valid Kotlin string literal once `$` no longer starts a template.
    chars
        .chunks(LITERAL_CHARS)
        .map(|part| {
            serde_json::Value::from(part.iter().collect::<String>())
                .to_string()
                .replace('$', "\\$")
        })
        .collect()
}

/// An annotation argument must be a compile-time constant, which only `+` keeps.
fn constant(text: &str) -> String {
    quoted(text).join(" +\n            ")
}

/// A sample may exceed what one JVM constant holds, so it is joined when the test runs.
fn literal(text: &str) -> String {
    let parts = quoted(text);
    if let [part] = parts.as_slice() {
        return part.clone();
    }
    format!(
        "listOf(\n                {},\n            ).joinToString(\"\")",
        parts.join(",\n                ")
    )
}
