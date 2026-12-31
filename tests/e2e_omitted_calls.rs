//! A binding leaves out an item whose borrowed parameter it cannot lend, so the generated tests of
//! that language must not call it.

use alef::core::config::NewAlefConfig;

const SOURCE: &str = "
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Input { pub size: u32 }

pub fn counted(value: &std::rc::Rc<Input>) -> u32 { todo!() }
pub fn plain(value: u32) -> u32 { todo!() }
";

fn generated_tests(language: &str) -> String {
    generated_tests_naming(language, |name| format!("function = \"{name}\""))
}

/// `naming` writes how the call table of one item names its function.
fn generated_tests_naming(language: &str, naming: impl Fn(&str) -> String) -> String {
    let root = tempfile::tempdir().expect("tempdir");
    let source = root.path().join("lib.rs");
    std::fs::write(&source, SOURCE).expect("write source");
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample", "0.1.0", None).expect("extracts");
    let fixtures = root.path().join("fixtures");
    std::fs::create_dir(&fixtures).expect("fixtures directory");
    for name in ["counted", "plain"] {
        std::fs::write(
            fixtures.join(format!("{name}.json")),
            format!(
                r#"{{"id":"{name}_case","category":"calls","description":"call {name}","call":"{name}",
                    "input":{{"value":1}},"assertions":[{{"type":"not_error"}}]}}"#
            ),
        )
        .expect("write fixture");
    }
    let mut toml = format!(
        "[workspace]\nlanguages = [\"{language}\"]\n[[crates]]\nname = \"sample\"\nsources = [\"src/lib.rs\"]\n\
         [crates.e2e]\nfixtures = '{}'\noutput = \"e2e\"\nlanguages = [\"{language}\"]\n[crates.e2e.call]\nfunction = \"plain\"\n",
        fixtures.display()
    );
    for name in ["counted", "plain"] {
        toml.push_str(&format!(
            "[crates.e2e.calls.{name}]\n{}\nresult_var = \"result\"\n\
             args = [{{ name = \"value\", field = \"input.value\", type = \"int\" }}]\n",
            naming(name)
        ));
    }
    let parsed: NewAlefConfig = toml::from_str(&toml).expect("config parses");
    let e2e = parsed.crates[0].e2e.clone().expect("e2e config");
    let config = parsed.resolve().expect("resolves").remove(0);
    let (files, error) =
        alef::e2e::generate_e2e(&config, &e2e, None, &api.types, &api.enums, &api.functions, &api.errors)
            .expect("generates");
    assert!(error.is_none(), "{error:?}");
    files.iter().map(|file| file.content.as_str()).collect()
}

#[test]
fn should_not_call_an_item_the_binding_leaves_out() {
    let python = generated_tests("python");

    assert!(python.contains("plain_case"), "{python}");
    assert!(!python.contains("counted_case"), "{python}");
}

#[test]
fn should_find_an_item_named_only_by_a_language_override() {
    let python = generated_tests_naming("python", |name| {
        format!("function = \"\"\noverrides.python.function = \"{name}\"")
    });

    assert!(python.contains("plain_case"), "{python}");
    assert!(!python.contains("counted_case"), "{python}");
}

#[test]
fn should_still_call_it_where_the_binding_has_it() {
    let rust = generated_tests("rust");

    assert!(rust.contains("plain_case"), "{rust}");
    assert!(rust.contains("counted_case"), "{rust}");
}
