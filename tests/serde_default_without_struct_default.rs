//! #1257: a field with an explicit serde default is optional even when its struct has no `Default`.

use alef::backends::dart::DartBackend;
use alef::backends::napi::NapiBackend;
use alef::backends::wasm::WasmBackend;
use alef::backends::zig::ZigBackend;
use alef::core::backend::{Backend, GeneratedFile};
use alef::core::config::{ResolvedCrateConfig, new_config::NewAlefConfig};
use alef::core::ir::ApiSurface;

const CORE: &str = include_str!("fixtures/napi_serde_default/core.rs.txt");

fn surface() -> ApiSurface {
    let directory = tempfile::tempdir().expect("source directory");
    let source = directory.path().join("lib.rs");
    std::fs::write(&source, CORE).expect("core source");
    alef::extract::extractor::extract(&[source.as_path()], "sample_core", "1.0.0", None).expect("extraction")
}

fn config(language: &str, extra: &str) -> ResolvedCrateConfig {
    let raw: NewAlefConfig = toml::from_str(&format!(
        "[workspace]\nlanguages=[\"{language}\"]\n[[crates]]\nname=\"sample-core\"\nsources=[\"lib.rs\"]\n\
         [crates.{language}]\n{extra}\n"
    ))
    .expect("configuration");
    raw.resolve().expect("resolved configuration").remove(0)
}

fn joined(files: Vec<GeneratedFile>) -> String {
    files
        .into_iter()
        .map(|file| file.content)
        .collect::<Vec<_>>()
        .join("\n")
}

fn assert_contains(output: &str, expected: &[&str]) {
    for expected in expected {
        assert!(output.contains(expected), "missing `{expected}`:\n{output}");
    }
}

#[test]
fn node_declares_fields_with_a_serde_default_optional() {
    let stubs = joined(
        NapiBackend
            .generate_type_stubs(&surface(), &config("node", ""))
            .expect("declarations"),
    );

    assert_contains(
        &stubs,
        &[
            "targetLang: string",
            "preserveMarkup?: boolean",
            "maxSegmentChars?: number",
            "ratio?: number",
            "retries?: number",
            "limits?: Limits",
        ],
    );
}

#[test]
fn node_declares_a_bigint_field_with_a_serde_default_optional() {
    let core = "#[derive(serde::Serialize, serde::Deserialize)]\n\
                pub struct Budget { pub name: String, #[serde(default = \"limit\")] pub limit: u64 }\n\
                fn limit() -> u64 { 7 }\n\
                pub fn run(budget: Budget) -> String { budget.name }\n";
    let directory = tempfile::tempdir().expect("source directory");
    let source = directory.path().join("lib.rs");
    std::fs::write(&source, core).expect("core source");
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample_core", "1.0.0", None).expect("extraction");

    let stubs = joined(
        NapiBackend
            .generate_type_stubs(&api, &config("node", "u64_as_bigint = true"))
            .expect("declarations"),
    );

    assert_contains(&stubs, &["limit?: bigint"]);
}

#[test]
fn wasm_constructor_fills_an_omitted_argument_with_the_serde_default() {
    let binding = joined(
        WasmBackend
            .generate_bindings(&surface(), &config("wasm", ""))
            .expect("bindings"),
    );

    assert_contains(
        &binding,
        &[
            "preserveMarkup: Option<bool>",
            "preserve_markup: preserveMarkup.unwrap_or_default()",
            "maxSegmentChars.unwrap_or(16000)",
            "label.unwrap_or_else(|| \"auto\".into())",
            "mode.unwrap_or(WasmMode::Fast)",
            "retries.unwrap_or_else(|| sample_core::TranslationConfig::computed_retries())",
            "timeout.or(Some(600))",
            "tags.unwrap_or_else(|| vec![\"a\".into(), \"b\".into()])",
        ],
    );
    // An optional class argument would take the caller's handle, so it stays a borrowed one.
    assert_contains(&binding, &["limits: &WasmLimits"]);
}

#[test]
fn zig_members_default_to_the_serde_default() {
    let binding = joined(
        ZigBackend
            .generate_bindings(&surface(), &config("zig", ""))
            .expect("bindings"),
    );

    assert_contains(
        &binding,
        &[
            "preserve_markup: bool = false,",
            "max_segment_chars: u64 = 16000,",
            "label: []const u8 = \"auto\",",
            "mode: Mode = .fast,",
            "target_lang: []const u8,",
        ],
    );
}

#[test]
fn dart_ffi_arguments_default_to_the_serde_default() {
    // `ShapedConfig` holds a data enum, which this style cannot pass to `describe_shaped`. ~keep
    let ffi = config("dart", "style = \"ffi\"\nexclude_functions = [\"describe_shaped\"]");
    let binding = joined(DartBackend.generate_bindings(&surface(), &ffi).expect("bindings"));

    assert_contains(
        &binding,
        &[
            "@Default(false) bool preserveMarkup",
            // A `BigInt` has no const value, so freezed cannot carry this serde default. ~keep
            "required BigInt maxSegmentChars",
            "@Default(\"auto\") String label",
            "@Default(Mode.fast) Mode mode",
            "required String targetLang",
        ],
    );
}

#[test]
fn dart_frb_arguments_default_to_the_serde_default_without_the_option() {
    let mirror = joined(
        DartBackend
            .generate_bindings(&surface(), &config("dart", ""))
            .expect("bindings"),
    );

    assert_contains(
        &mirror,
        &[
            r#"alef-field-default: ["TranslationConfig","preserveMarkup","false"]"#,
            r#"alef-field-fallback: ["TranslationConfig","maxSegmentChars","BigInt.from(16000)"]"#,
            r#"alef-field-default: ["TranslationConfig","mode","Mode.fast"]"#,
        ],
    );
    assert!(!mirror.contains(r#"["TranslationConfig","targetLang""#), "{mirror}");
    assert!(!mirror.contains("alefDefaultTranslationConfig"), "{mirror}");
}
