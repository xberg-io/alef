//! Argument and value shapes whose bindings did not compile, or lost a function without a report.

use alef::core::config::{Language, NewAlefConfig};

const CORE: &str = r#"
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Shelf { pub label: String }

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Catalog {
    pub by_id: BTreeMap<u32, String>,
    pub waits: HashMap<String, Duration>,
}

impl Shelf {
    pub fn letter(&self) -> char { 'a' }
    pub fn pick(&self, c: char) -> u64 { c as u64 }
    pub fn merge(&self, other: &Shelf) -> String { other.label.clone() }
    pub fn count(&self, ids: Vec<u64>) -> u64 { ids.len() as u64 }
    pub fn copy(other: &Shelf) -> Shelf { other.clone() }
}

pub fn free_ch(c: char) -> u64 { c as u64 }
pub fn free_ids(ids: Vec<u64>) -> u64 { ids.len() as u64 }
pub fn free_paths(paths: Vec<PathBuf>) -> u64 { paths.len() as u64 }
pub fn free_json(value: serde_json::Value) -> u64 { let _ = value; 0 }
pub fn free_json_ref(value: &serde_json::Value) -> u64 { let _ = value; 0 }
pub fn free_checked_ref(value: &serde_json::Value) -> Result<u64, std::io::Error> { let _ = value; Ok(0) }
pub fn free_wait(wait: Duration) -> Duration { wait }
pub fn free_slice() -> &'static [u32] { &[] }
pub fn free_chs(chs: Vec<char>) -> u64 { chs.len() as u64 }
pub fn free_waits(waits: Vec<Duration>) -> u64 { waits.len() as u64 }
pub fn free_values(values: Vec<serde_json::Value>) -> u64 { values.len() as u64 }

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Meter { pub unit: String }

impl Meter {
    pub fn totals(&self) -> &[u32] { &[] }
    pub fn sizes(&self) -> Vec<u32> { Vec::new() }
    pub fn big(&self) -> Vec<u64> { Vec::new() }
    pub fn maybe(&self) -> Option<&[u32]> { None }
}

#[derive(Clone)]
pub struct Client { secret: String }

impl Client {
    pub fn open(secret: String) -> Client { Client { secret } }
    pub fn totals(&self) -> &[u32] { &[] }
    pub fn pick(&self, c: char) -> u64 { c as u64 }
    pub fn look(&self, document: &serde_json::Value) -> Result<u64, std::io::Error> { let _ = document; Ok(0) }
}
"#;

fn generate(language: Language) -> String {
    let root = tempfile::tempdir().expect("temporary directory");
    let source = root.path().join("lib.rs");
    std::fs::write(&source, CORE).expect("core source is written");
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample_core", "0.1.0", None)
        .expect("core source is extracted");
    let raw: NewAlefConfig = toml::from_str(&format!(
        "[workspace]\nlanguages = [\"{language}\"]\n\
         [[crates]]\nname = \"sample-core\"\nsources = [\"lib.rs\"]\n"
    ))
    .expect("configuration parses");
    let mut config = raw.resolve().expect("configuration resolves").remove(0);
    config.workspace_root = Some(root.path().to_path_buf());
    let files = alef::cli::registry::get_backend(language)
        .generate_bindings(&api, &config)
        .expect("bindings are generated");
    let text: String = files.iter().map(|file| file.content.as_str()).collect();
    assert!(!text.is_empty(), "{language} generated nothing");
    // Generated Rust wraps lines where it likes; compare without white space. ~keep
    text.split_whitespace().collect()
}

fn assert_contains(language: Language, expected: &[&str]) {
    let generated = generate(language);
    for fragment in expected {
        let fragment: String = fragment.split_whitespace().collect();
        assert!(generated.contains(&fragment), "{language} lacks `{fragment}`");
    }
}

#[test]
fn node_holds_an_integer_keyed_map_under_text_keys() {
    assert_contains(
        Language::Node,
        &["pub by_id: Option<HashMap<String, String>>", "key.to_string()"],
    );
}

#[test]
fn r_keeps_integer_keys_and_converts_durations_in_maps() {
    assert_contains(Language::R, &["HashMap<u32, String>", "HashMap<String, f64>"]);
}

#[test]
fn r_compiles_a_struct_method_taking_a_list_of_unsigned_integers() {
    let generated = generate(Language::R);
    assert!(!generated.contains("compile_error!"), "{generated}");
    assert!(generated.contains("fncount("), "the method is bound");
}

#[test]
fn php_binds_a_static_method_that_borrows_a_struct() {
    assert_contains(
        Language::Php,
        &["pub fn copy(other: &Shelf)", "Shelf::copy(&other_core)"],
    );
}

#[test]
fn a_returned_character_is_converted_to_text() {
    for language in [Language::Php, Language::Wasm] {
        assert_contains(language, &["letter().to_string()"]);
    }
}

#[test]
fn a_character_argument_is_checked_before_the_core_call() {
    for language in [Language::Python, Language::Ruby, Language::Elixir] {
        assert_contains(language, &["must be a single character"]);
    }
    assert_contains(Language::Ffi, &["must be one character"]);
}

#[test]
fn a_list_of_paths_is_converted_element_by_element() {
    for language in [
        Language::Python,
        Language::Ruby,
        Language::Php,
        Language::Elixir,
        Language::Dart,
    ] {
        assert_contains(language, &["std::path::PathBuf::from(item)"]);
    }
}

#[test]
fn a_borrowed_json_value_is_lent_to_the_core() {
    assert_contains(Language::Dart, &["free_json_ref(&serde_json::from_str("]);
    assert_contains(Language::Elixir, &["free_json_ref(&value_json)"]);
    assert_contains(Language::Php, &["free_json_ref(&serde_json::from_str("]);
}

#[test]
fn swift_binds_a_free_function_taking_a_json_value() {
    assert_contains(Language::Swift, &["pub fn free_json(", "public func freeJson("]);
}

#[test]
fn swift_passes_a_duration_to_a_free_function_as_a_duration() {
    assert_contains(Language::Swift, &["std::time::Duration::from_millis(wait)"]);
}

#[test]
fn swift_converts_a_struct_argument_of_a_value_method() {
    assert_contains(Language::Swift, &["__self.merge(&other.0)"]);
}

#[test]
fn node_rejects_text_that_is_not_one_character_and_negative_durations() {
    assert_contains(Language::Node, &["must be a single character", "u64::try_from(value)"]);
    let generated = generate(Language::Node);
    assert!(
        !generated.contains("chars().next().unwrap_or_default()"),
        "a character is truncated"
    );
}

#[test]
fn a_bad_element_is_an_error_of_the_host_and_not_a_panic() {
    for language in [Language::Python, Language::Ruby] {
        assert_contains(
            language,
            &[
                "alef_require_chars(\"c\", std::iter::once(&c))",
                "alef_require_json(\"values\", std::iter::once(&values)",
            ],
        );
    }
    assert_contains(Language::Wasm, &["wasm_bindgen::throw_str("]);
}

#[test]
fn invalid_json_for_a_borrowed_value_is_rejected() {
    for language in [Language::Python, Language::Ruby] {
        assert_contains(language, &["alef_require_json(\"value\", std::iter::once(&value))"]);
    }
    assert_contains(Language::Dart, &["value is not valid JSON"]);
}

#[test]
fn a_returned_list_of_numbers_is_copied_from_a_slice_and_checked_for_r() {
    for language in [Language::Python, Language::Ruby, Language::Node, Language::Php] {
        assert_contains(language, &["totals().iter().copied().collect::<Vec<_>>()"]);
    }
    assert_contains(Language::R, &["i32::try_from(v)", "f64::MANTISSA_DIGITS"]);
}

#[test]
fn c_copies_an_optional_returned_slice() {
    assert_contains(Language::Ffi, &["result.map(|v| Vec::from_iter(v.iter().cloned()))"]);
}

#[test]
fn a_dart_handle_method_converts_a_character_and_rejects_invalid_json() {
    assert_contains(Language::Dart, &["document is not valid JSON"]);
    let generated: String = generate(Language::Dart).split_whitespace().collect();
    assert!(!generated.contains("inner.pick(c)"), "{generated}");
}

#[test]
fn a_free_function_returning_a_borrowed_slice_of_numbers_copies_it() {
    assert_contains(
        Language::Python,
        &["detach(sample_core::free_slice).iter().copied().collect::<Vec<_>>()"],
    );
    for language in [Language::Node, Language::Wasm, Language::Elixir] {
        assert_contains(language, &["free_slice().iter().copied().collect::<Vec<_>>()"]);
    }
}
