use super::*;

const SOURCE: &str = "
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Input { pub size: u32 }

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Unique { pub size: u32 }

#[derive(Clone)]
pub struct Client { size: u32 }

impl Client {
    pub fn open() -> Client { todo!() }
    pub fn check(&self, value: &std::rc::Rc<Input>) -> u32 { todo!() }
}

pub fn slice_refs(value: &[&Input]) -> u32 { todo!() }
pub fn opt_slice_refs(value: Option<&[&Input]>) -> u32 { todo!() }
pub fn opt_vec(value: Option<&Vec<Input>>) -> u32 { todo!() }
pub fn ref_opt(value: &Option<Input>) -> u32 { todo!() }
pub fn boxed(value: &Box<Input>) -> u32 { todo!() }
pub fn arced(value: &std::sync::Arc<Input>) -> u32 { todo!() }
pub fn slice_boxed(value: &[Box<Input>]) -> u32 { todo!() }
pub fn static_chars(value: &'static [char]) -> u32 { todo!() }
pub fn static_input(value: &'static Input) -> u32 { todo!() }
pub fn counted(value: &std::rc::Rc<Input>) -> u32 { todo!() }
pub fn boxed_refs(value: &[&Box<Input>]) -> u32 { todo!() }
pub fn boxed_unique(value: &Box<Unique>) -> u32 { todo!() }

pub fn plain(value: &Input, many: &[Input], maybe: Option<&[Input]>, vec: &Vec<Input>) -> u32 { todo!() }
pub fn strings(a: &[&String], b: &[&char], c: Option<&[&str]>, d: &Vec<String>) -> u32 { todo!() }
";

const REPORTED: [&str; 5] = [
    "function boxed_refs",
    "function boxed_unique",
    "function counted",
    "function static_chars",
    "function static_input",
];

fn reported(language: Language, extra_config: &str) -> Vec<String> {
    let directory = tempfile::tempdir().expect("temporary directory");
    let source = directory.path().join("lib.rs");
    std::fs::write(&source, SOURCE).expect("source");
    let api = crate::extract::extractor::extract(&[source.as_path()], "sample", "0.1.0", None).expect("extract");
    let config: crate::core::config::NewAlefConfig = toml::from_str(&format!(
        "[workspace]\nlanguages = [\"{language}\"]\n\n[[crates]]\nname = \"sample\"\n\
         sources = [\"src/lib.rs\"]\n{extra_config}"
    ))
    .expect("config");
    let config = config.resolve().expect("resolved config").remove(0);
    let mut items: Vec<String> = borrow_shape_diagnostics(&api, &config, &[language])
        .into_iter()
        .filter_map(|diagnostic| diagnostic.item_path)
        .collect();
    items.sort();
    items
}

#[test]
fn should_report_every_unlendable_shape_for_every_rust_binding() {
    for language in [
        Language::Python,
        Language::Node,
        Language::Ruby,
        Language::Php,
        Language::Elixir,
        Language::Wasm,
        Language::R,
    ] {
        let mut expected: Vec<String> = REPORTED.iter().map(ToString::to_string).collect();
        if language != Language::R {
            expected.push("method Client.check".to_string());
        }
        assert_eq!(reported(language, ""), expected, "{language}");
    }
}

#[test]
fn should_not_report_a_language_that_is_not_covered() {
    assert_eq!(reported(Language::Go, ""), Vec::<String>::new());
}

#[test]
fn should_not_report_excluded_items_or_a_suppressed_code() {
    let excluded = "[crates.python]\nexclude_types = [\"Client\"]\nexclude_functions = [\"boxed_refs\", \
                    \"boxed_unique\", \"counted\", \"static_input\"]\n";
    assert_eq!(reported(Language::Python, excluded), ["function static_chars"]);
    let directory = tempfile::tempdir().expect("temporary directory");
    let source = directory.path().join("lib.rs");
    std::fs::write(&source, SOURCE).expect("source");
    let api = crate::extract::extractor::extract(&[source.as_path()], "sample", "0.1.0", None).expect("extract");
    let config = ResolvedCrateConfig {
        suppress_validation_codes: vec!["unsupported_borrow_shape".to_string()],
        ..ResolvedCrateConfig::default()
    };
    assert_eq!(borrow_shape_diagnostics(&api, &config, &[Language::Python]), Vec::new());
}

#[test]
fn should_warn_and_not_fail_generation_naming_the_item_and_the_shape() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let source = directory.path().join("lib.rs");
    std::fs::write(&source, "pub fn boxed(many: &[Box<String>]) -> u32 { todo!() }").expect("source");
    let api = crate::extract::extractor::extract(&[source.as_path()], "sample", "0.1.0", None).expect("extract");
    let config = ResolvedCrateConfig {
        name: "sample".to_string(),
        ..ResolvedCrateConfig::default()
    };
    let diagnostics = borrow_shape_diagnostics(&api, &config, &[Language::Node]);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert_eq!(diagnostics[0].severity, ValidationSeverity::Warning);
    let message = diagnostics[0].to_string();
    assert!(
        message.contains("unsupported_borrow_shape")
            && message.contains("function boxed")
            && message.contains("&[Box<"),
        "{message}"
    );
    crate::cli::pipeline::generate::validation::validate_generation_api(&api, &config, &[Language::Node])
        .expect("an unlendable shape only warns");
}
