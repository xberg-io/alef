//! Every parameter layout in the generated `NativeLib` matches the C type the FFI crate exports
//! (#1262).

use alef::backends::ffi::FfiBackend;
use alef::backends::java::JavaBackend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;
use std::collections::BTreeMap;

const CORE: &str = r#"
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub enum Role { Query, Passage }

pub async fn embed(text: String, role: Role) -> Result<String, String> { todo!() }

pub fn widths(
    flag: bool, tiny: u8, signed: i8, medium: u16, short: i16, count: u32, offset: i32,
    big: u64, long: i64, size: usize, index: isize, ratio: f32, exact: f64, role: Role,
) -> u32 { todo!() }

pub fn optional(
    flag: Option<bool>, tiny: Option<u8>, medium: Option<u16>, count: Option<u32>,
    big: Option<u64>, role: Option<Role>,
) -> u32 { todo!() }

pub struct Engine;

impl Engine {
    pub fn new() -> Self { todo!() }
    pub fn run(&self, role: Role, flag: bool, small: u16) -> u32 { todo!() }
    pub async fn wait(&self, role: Option<Role>, count: u32) -> u32 { todo!() }
}
"#;

/// An `AlefHandle` (`u64`). The descriptors carry it as `JAVA_LONG` or `ADDRESS`, both of which
/// are one 64-bit integer register.
const HANDLE: &str = "handle";

fn matches_c(java: &[String], c: &[String]) -> bool {
    java.len() == c.len()
        && java.iter().zip(c).all(|(java, c)| {
            java == c || (c == HANDLE && (java == "ValueLayout.JAVA_LONG" || java == "ValueLayout.ADDRESS"))
        })
}

fn layout_of(ty: &syn::Type) -> String {
    let text = quote::quote!(#ty).to_string().replace(' ', "");
    let layout = match text.as_str() {
        "i8" | "u8" => "JAVA_BYTE",
        "i16" | "u16" => "JAVA_SHORT",
        "i32" | "u32" => "JAVA_INT",
        "i64" | "u64" | "usize" | "isize" => "JAVA_LONG",
        "f32" => "JAVA_FLOAT",
        "f64" => "JAVA_DOUBLE",
        pointer if pointer.starts_with('*') => "ADDRESS",
        other if other.ends_with("AlefHandle") => return HANDLE.to_string(),
        other => panic!("unmapped C parameter type `{other}`"),
    };
    format!("ValueLayout.{layout}")
}

/// Exported C function name to the layout each of its parameters needs.
fn c_parameters(source: &str) -> BTreeMap<String, Vec<String>> {
    let module = syn::parse_file(source).expect("generated FFI crate parses");
    module
        .items
        .iter()
        .filter_map(|item| match item {
            syn::Item::Fn(function) if function.sig.abi.is_some() => Some(function),
            _ => None,
        })
        .map(|function| {
            let layouts = function
                .sig
                .inputs
                .iter()
                .map(|input| match input {
                    syn::FnArg::Typed(param) => layout_of(&param.ty),
                    syn::FnArg::Receiver(_) => panic!("C export with a receiver"),
                })
                .collect();
            (function.sig.ident.to_string(), layouts)
        })
        .collect()
}

/// C function name to the parameter layouts of its downcall descriptor.
fn java_parameters(source: &str) -> BTreeMap<String, Vec<String>> {
    let text: String = source.split_whitespace().collect();
    text.split("LIB.find(\"")
        .skip(1)
        .filter_map(|chunk| {
            let (symbol, rest) = chunk.split_once('"')?;
            let statement = rest.split(';').next()?;
            let (_, descriptor) = statement.split_once("FunctionDescriptor.of")?;
            let (returns, arguments) = match descriptor.strip_prefix("Void(") {
                Some(arguments) => (false, arguments),
                None => (true, descriptor.strip_prefix('(')?),
            };
            let layouts = arguments
                .split(')')
                .next()?
                .split(',')
                .filter(|layout| !layout.is_empty())
                .skip(usize::from(returns))
                .map(str::to_owned)
                .collect();
            Some((symbol.trim_start_matches('_').to_owned(), layouts))
        })
        .collect()
}

#[test]
fn every_downcall_parameter_has_the_width_of_the_c_parameter() {
    let directory = tempfile::tempdir().expect("fixture");
    let source = directory.path().join("lib.rs");
    std::fs::write(&source, CORE).expect("fixture source");
    let config: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["java", "ffi"]

[[crates]]
name = "sample_core"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "sample"

[crates.java]
package = "org.example.sample"
"#,
    )
    .expect("configuration");
    let config = config.resolve().expect("resolved").remove(0);
    let api = alef::extract::extractor::extract(&[&source], "sample_core", "0.1.0", None).expect("extraction");

    let ffi = FfiBackend.generate_bindings(&api, &config).expect("FFI crate");
    let exports = c_parameters(
        &ffi.iter()
            .find(|file| file.path.ends_with("src/lib.rs"))
            .expect("FFI lib.rs")
            .content,
    );
    let java = JavaBackend.generate_bindings(&api, &config).expect("Java package");
    let handles = java_parameters(
        &java
            .iter()
            .find(|file| file.path.ends_with("NativeLib.java"))
            .expect("NativeLib.java")
            .content,
    );

    let mut compared = Vec::new();
    let mut mismatched = Vec::new();
    for (symbol, layouts) in &handles {
        let Some(expected) = exports.get(symbol) else {
            continue;
        };
        compared.push(symbol.as_str());
        if !matches_c(layouts, expected) {
            mismatched.push(format!("{symbol}: Java {layouts:?}, C {expected:?}"));
        }
    }
    assert!(mismatched.is_empty(), "{}", mismatched.join("\n"));
    for symbol in [
        "sample_embed",
        "sample_embed_cancellable",
        "sample_widths",
        "sample_optional",
        "sample_engine_run",
        "sample_engine_wait",
        "sample_engine_wait_cancellable",
    ] {
        assert!(compared.contains(&symbol), "{symbol} was not compared: {compared:?}");
    }
}
