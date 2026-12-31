//! A binding leaves out an item whose borrowed parameter it cannot lend, so the generated tests of
//! that language must not call it.

use alef::core::config::NewAlefConfig;

const SOURCE: &str = "
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Input { pub size: u32 }

pub fn counted(value: &std::rc::Rc<Input>) -> u32 { todo!() }
pub fn plain(value: u32) -> u32 { todo!() }

pub struct Engine;
impl Engine { pub fn counted(&self, value: u32) -> u32 { todo!() } }
";

fn generated_tests(language: &str) -> String {
    generated_tests_naming(language, |name| format!("function = \"{name}\""))
}

/// `naming` writes how the call table of one item names its function.
fn generated_tests_naming(language: &str, naming: impl Fn(&str) -> String) -> String {
    generated_tests_with(language, "", naming)
}

/// `default_override` is added to the default call's override table of `language`.
fn generated_tests_with(language: &str, default_override: &str, naming: impl Fn(&str) -> String) -> String {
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
    if !default_override.is_empty() {
        toml.push_str(&format!("[crates.e2e.call.overrides.{language}]\n{default_override}\n"));
    }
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
fn should_call_the_method_when_the_client_factory_is_inherited_from_the_default_call() {
    for (language, factory) in [("python", "client_factory"), ("php", "php_client_factory")] {
        let inherited = format!("{factory} = \"make_engine\"");
        let output = generated_tests_with(language, &inherited, |name| format!("function = \"{name}\""));

        assert!(output.to_lowercase().contains("counted"), "{language}: {output}");
    }
}

#[test]
fn should_skip_the_free_function_when_the_call_opts_out_of_the_client_factory() {
    for (language, factory) in [("python", "client_factory"), ("php", "php_client_factory")] {
        let inherited = format!("{factory} = \"make_engine\"");
        let output = generated_tests_with(language, &inherited, |name| {
            format!("function = \"{name}\"\noverrides.{language}.{factory} = \"\"")
        });

        assert!(!output.to_lowercase().contains("counted"), "{language}: {output}");
    }
}

#[test]
fn should_still_call_it_where_the_binding_has_it() {
    let rust = generated_tests("rust");

    assert!(rust.contains("plain_case"), "{rust}");
    assert!(rust.contains("counted_case"), "{rust}");
}
