//! The Dart and Swift wrapper crates keep a feature-gated variant in their mirror enum, so the
//! wrapper has to compile in a build without the feature too.

use alef::backends::dart::DartBackend;
use alef::backends::swift::SwiftBackend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;
use quote::ToTokens;
use std::process::Command;

const CORE: &str = r#"
#[derive(Clone, Copy, Debug, Default)]
pub enum Mode {
    #[default]
    Plain,
    #[cfg(feature = "turbo")]
    Turbo,
}

#[derive(Clone, Debug)]
pub enum Engine {
    Cpu { threads: u32 },
    #[cfg(feature = "turbo")]
    Gpu { device: u32 },
}

#[derive(Clone, Copy, Debug)]
pub enum Color {
    Red,
    Green,
}

pub fn render(mode: Mode) -> Mode { mode }

pub fn start(engine: Engine) -> Engine { engine }

pub fn maybe(mode: Option<Mode>) -> u32 { 0 }

pub fn every(modes: Vec<Mode>) -> u32 { 0 }

pub fn list_shapes(
        color_owned: Vec<Color>,
        color_slice: &[Color],
        color_slice_mut: &mut [Color],
        color_maybe_owned: Option<Vec<Color>>,
        color_maybe_slice: Option<&[Color]>,
        color_maybe_slice_mut: Option<&mut [Color]>,
        mode_owned: Vec<Mode>,
        mode_slice: &[Mode],
        mode_slice_mut: &mut [Mode],
        mode_maybe_owned: Option<Vec<Mode>>,
        mode_maybe_slice: Option<&[Mode]>,
        mode_maybe_slice_mut: Option<&mut [Mode]>,
        engine_owned: Vec<Engine>,
        engine_slice: &[Engine],
        engine_slice_mut: &mut [Engine],
        engine_maybe_owned: Option<Vec<Engine>>,
        engine_maybe_slice: Option<&[Engine]>,
        engine_maybe_slice_mut: Option<&mut [Engine]>,
) {}

pub fn single_shapes(
        color: Color,
        color_ref: &Color,
        color_maybe: Option<Color>,
        color_maybe_ref: Option<&Color>,
        mode: Mode,
        mode_ref: &Mode,
        mode_maybe: Option<Mode>,
        mode_maybe_ref: Option<&Mode>,
        engine: Engine,
        engine_ref: &Engine,
        engine_maybe: Option<Engine>,
        engine_maybe_ref: Option<&Engine>,
) {}

pub struct Runner { handle: u32 }

impl Runner {
    pub fn lists(
        &self,
        color_owned: Vec<Color>,
        color_slice: &[Color],
        color_slice_mut: &mut [Color],
        color_maybe_owned: Option<Vec<Color>>,
        color_maybe_slice: Option<&[Color]>,
        color_maybe_slice_mut: Option<&mut [Color]>,
        mode_owned: Vec<Mode>,
        mode_slice: &[Mode],
        mode_slice_mut: &mut [Mode],
        mode_maybe_owned: Option<Vec<Mode>>,
        mode_maybe_slice: Option<&[Mode]>,
        mode_maybe_slice_mut: Option<&mut [Mode]>,
        engine_owned: Vec<Engine>,
        engine_slice: &[Engine],
        engine_slice_mut: &mut [Engine],
        engine_maybe_owned: Option<Vec<Engine>>,
        engine_maybe_slice: Option<&[Engine]>,
        engine_maybe_slice_mut: Option<&mut [Engine]>,
    ) {}

    pub fn static_lists(
        color_owned: Vec<Color>,
        color_slice: &[Color],
        color_slice_mut: &mut [Color],
        color_maybe_owned: Option<Vec<Color>>,
        color_maybe_slice: Option<&[Color]>,
        color_maybe_slice_mut: Option<&mut [Color]>,
        mode_owned: Vec<Mode>,
        mode_slice: &[Mode],
        mode_slice_mut: &mut [Mode],
        mode_maybe_owned: Option<Vec<Mode>>,
        mode_maybe_slice: Option<&[Mode]>,
        mode_maybe_slice_mut: Option<&mut [Mode]>,
        engine_owned: Vec<Engine>,
        engine_slice: &[Engine],
        engine_slice_mut: &mut [Engine],
        engine_maybe_owned: Option<Vec<Engine>>,
        engine_maybe_slice: Option<&[Engine]>,
        engine_maybe_slice_mut: Option<&mut [Engine]>,
    ) {}

    pub fn singles(
        &self,
        color: Color,
        color_ref: &Color,
        color_maybe: Option<Color>,
        color_maybe_ref: Option<&Color>,
        color_mut: &mut Color,
        color_maybe_mut: Option<&mut Color>,
        mode: Mode,
        mode_ref: &Mode,
        mode_maybe: Option<Mode>,
        mode_maybe_ref: Option<&Mode>,
        mode_mut: &mut Mode,
        mode_maybe_mut: Option<&mut Mode>,
        engine: Engine,
        engine_ref: &Engine,
        engine_maybe: Option<Engine>,
        engine_maybe_ref: Option<&Engine>,
        engine_mut: &mut Engine,
        engine_maybe_mut: Option<&mut Engine>,
    ) {}

    pub fn static_singles(
        color: Color,
        color_ref: &Color,
        color_maybe: Option<Color>,
        color_maybe_ref: Option<&Color>,
        color_mut: &mut Color,
        color_maybe_mut: Option<&mut Color>,
        mode: Mode,
        mode_ref: &Mode,
        mode_maybe: Option<Mode>,
        mode_maybe_ref: Option<&Mode>,
        mode_mut: &mut Mode,
        mode_maybe_mut: Option<&mut Mode>,
        engine: Engine,
        engine_ref: &Engine,
        engine_maybe: Option<Engine>,
        engine_maybe_ref: Option<&Engine>,
        engine_mut: &mut Engine,
        engine_maybe_mut: Option<&mut Engine>,
    ) {}
}
"#;

/// The generated wrapper `lib.rs`, without what only the bridge generator's own crates provide.
fn wrapper_source(backend: &dyn Backend, language: &str) -> String {
    let directory = tempfile::tempdir().expect("temporary directory");
    let source = directory.path().join("lib.rs");
    std::fs::write(&source, CORE).expect("source");
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample", "0.1.0", None).expect("extract");
    let config: NewAlefConfig = toml::from_str(&format!(
        "[workspace]\nlanguages = [\"{language}\"]\n\n[[crates]]\nname = \"sample\"\nsources = [\"src/lib.rs\"]\n"
    ))
    .expect("config");
    let config = config.resolve().expect("resolved config").remove(0);
    backend
        .generate_bindings(&api, &config)
        .expect("generate")
        .into_iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .expect("wrapper lib.rs")
        .content
}

/// Type-check `wrapper` next to the core, with or without the core's feature.
fn check(wrapper: &str, feature: bool) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let lib = directory.path().join("lib.rs");
    std::fs::write(&lib, format!("{wrapper}\npub mod sample {{ {CORE} }}\n")).expect("write");
    let mut rustc = Command::new("rustc");
    rustc
        .args(["--edition", "2024", "--crate-type", "lib", "--emit", "metadata", "-o"])
        .arg(directory.path().join("lib.rmeta"))
        .arg(&lib);
    if feature {
        rustc.args(["--cfg", "feature=\"turbo\""]);
    }
    let output = rustc.output().expect("rustc runs");
    assert!(
        output.status.success(),
        "feature={feature}:\n{}\n{wrapper}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// The wrapper's mirror enums, their conversions and the functions taking them. The rest of the
/// file needs the bridge generator's own crates.
fn enum_items(wrapper: &str) -> String {
    let file = syn::parse_file(wrapper).expect("the wrapper parses");
    let mut source = String::new();
    for mut item in file.items {
        let attributes = match &mut item {
            syn::Item::Enum(item) if ["Color", "Mode", "Engine"].contains(&item.ident.to_string().as_str()) => {
                &mut item.attrs
            }
            syn::Item::Struct(item) if item.ident == "Runner" => &mut item.attrs,
            syn::Item::Impl(item)
                if item.trait_.is_none() && item.self_ty.to_token_stream().to_string() == "Runner" =>
            {
                for member in &mut item.items {
                    if let syn::ImplItem::Fn(method) = member {
                        method.attrs.retain(|attribute| !attribute.path().is_ident("frb"));
                    }
                }
                &mut item.attrs
            }
            syn::Item::Impl(item)
                if item
                    .trait_
                    .as_ref()
                    .is_some_and(|(path, _)| path.segments.last().is_some_and(|last| last.ident == "From"))
                    && ["Color", "Mode", "Engine"].iter().any(|name| {
                        item.to_token_stream()
                            .to_string()
                            .split_whitespace()
                            .any(|token| token == *name)
                    }) =>
            {
                &mut item.attrs
            }
            syn::Item::Fn(item)
                if ["render", "start", "maybe", "every", "list_shapes", "single_shapes"]
                    .contains(&item.sig.ident.to_string().as_str()) =>
            {
                &mut item.attrs
            }
            _ => continue,
        };
        attributes.retain(|attribute| !attribute.path().is_ident("frb"));
        source.push_str(&item.to_token_stream().to_string());
        source.push('\n');
    }
    assert!(source.contains("enum Mode"), "{wrapper}");
    assert!(source.contains("enum Engine"), "{wrapper}");
    source
}

#[test]
fn dart_wrapper_compiles_with_and_without_the_feature_of_a_gated_variant() {
    let items = enum_items(&wrapper_source(&DartBackend, "dart"));

    for name in [
        "fn list_shapes",
        "fn single_shapes",
        "fn lists",
        "fn static_lists",
        "fn singles",
        "fn static_singles",
    ] {
        assert!(items.contains(name), "`{name}` is not generated:\n{items}");
    }
    check(&items, true);
    check(&items, false);
}

#[test]
fn swift_wrapper_compiles_with_and_without_the_feature_of_a_gated_variant() {
    let wrapper = wrapper_source(&SwiftBackend, "swift");
    let start = wrapper.find("pub enum Engine").expect("mirror enums");
    let end = wrapper.find("pub fn start(").expect("wrapper functions");

    check(&wrapper[start..end], true);
    check(&wrapper[start..end], false);
}
