use super::*;
use crate::core::config::NewAlefConfig;

const SOURCE: &str = "#![allow(dead_code)]\n#![allow(\n    unused_imports\n)]\n\nuse std::fmt;\n\n\
/// Calls `sample::scan(label)`.\n\
async fn scan(label: String) {\n    sample::scan(label).await;\n    sample::scan_all(label).await;\n    \
other_sample::scan(label);\n    Box::pin(sample :: scan (label)).await;\n}\n";

fn config(table: &str) -> ResolvedCrateConfig {
    let raw: NewAlefConfig = toml::from_str(&format!(
        "[workspace]\nlanguages=['ffi']\n[[crates]]\nname='sample'\nsources=['src/lib.rs']\n{table}"
    ))
    .expect("configuration");
    raw.resolve().expect("resolves").remove(0)
}

fn configured(function: &str) -> ResolvedCrateConfig {
    config(&format!(
        "[crates.core_cancellation]\ntoken='sample::Signal'\noptions='sample::Options'\n\
         [crates.core_cancellation.functions]\n{function}='sample::{function}_with_options'\n"
    ))
}

fn api(is_async: bool) -> ApiSurface {
    ApiSurface {
        functions: vec![FunctionDef {
            name: "scan".to_string(),
            rust_path: "sample::scan".to_string(),
            is_async,
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn apply_to(source: &str, config: &ResolvedCrateConfig, api: &ApiSurface) -> anyhow::Result<String> {
    let mut source = source.to_string();
    apply(&mut source, api, config, |_| false)?;
    Ok(source)
}

#[test]
fn only_calls_of_the_configured_function_are_routed_through_the_token() {
    let generated = apply_to(SOURCE, &configured("scan"), &api(true)).expect("applies");

    assert_eq!(
        generated.matches("alef_core_cancel_scan!(label)").count(),
        2,
        "{generated}"
    );
    assert!(generated.contains("/// Calls `sample::scan(label)`."), "{generated}");
    assert!(generated.contains("sample::scan_all(label)"), "{generated}");
    assert!(generated.contains("other_sample::scan(label)"), "{generated}");
    assert!(
        generated.contains("sample::scan_with_options($($argument,)* &alef_core_call.options)"),
        "{generated}"
    );
    assert!(
        generated.contains("<sample::Options>::default().with_cancel(token.clone())"),
        "{generated}"
    );
}

#[test]
fn support_is_defined_after_inner_attributes_and_before_its_first_use() {
    let generated = apply_to(SOURCE, &configured("scan"), &api(true)).expect("applies");

    let definition = generated.find("macro_rules! alef_core_cancel_scan").expect("macro");
    assert!(generated.find("unused_imports\n)]").expect("attribute") < definition);
    assert!(definition < generated.find("alef_core_cancel_scan!(label)").expect("call"));
    syn::parse_file(&generated).expect("the result is still Rust");
}

#[test]
fn a_crate_without_the_table_is_left_alone() {
    let generated = apply_to(SOURCE, &config(""), &api(true)).expect("applies");

    assert_eq!(generated, SOURCE);
}

#[test]
fn a_function_the_language_excludes_is_left_alone() {
    let mut source = SOURCE.to_string();

    apply(&mut source, &api(true), &configured("scan"), |name| name == "scan").expect("applies");

    assert_eq!(source, SOURCE);
}

#[test]
fn a_configuration_that_could_not_cancel_anything_is_refused() {
    for (config, api, source, expected) in [
        (configured("missing"), api(true), SOURCE, "no exported function"),
        (configured("scan"), api(false), SOURCE, "only an async function"),
        (
            configured("scan"),
            api(true),
            "fn empty() {}\n",
            "never calls `sample::scan`",
        ),
    ] {
        let error = apply_to(source, &config, &api).expect_err(expected);

        assert!(error.to_string().contains(expected), "{error}");
    }
}
