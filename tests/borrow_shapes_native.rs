//! Compile the binding crate each backend generates for functions and methods taking `&[&String]`,
//! `&[&char]`, `&Vec<Struct>` and their `Option` and `&Vec` forms, and the PHP binding of unit enum returns.

use alef::backends::dart::DartBackend;
use alef::backends::extendr::ExtendrBackend;
use alef::backends::magnus::MagnusBackend;
use alef::backends::napi::NapiBackend;
use alef::backends::php::PhpBackend;
use alef::backends::pyo3::Pyo3Backend;
use alef::backends::rustler::RustlerBackend;
use alef::backends::wasm::WasmBackend;
use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig};
use std::path::{Path, PathBuf};
use std::process::Command;

const CORE: &str = include_str!("fixtures/borrow_shapes/core.rs");
const WRAPPED: &str = include_str!("fixtures/borrow_shapes/wrapped.rs");
const UNIT_ENUMS: &str = include_str!("fixtures/borrow_shapes/unit_enums.rs");
const BARE_ENUMS: &str = include_str!("fixtures/borrow_shapes/bare_enums.rs");
const LIFETIMES: &str = include_str!("fixtures/borrow_shapes/lifetimes.rs");
const LIFETIME_STRINGS: &str = include_str!("fixtures/borrow_shapes/lifetime_strings.rs");
const UNBUILDABLE: &str = include_str!("fixtures/borrow_shapes/unbuildable.rs");
const OMITTED: &str = concat!(
    include_str!("fixtures/borrow_shapes/lifetime_strings.rs"),
    include_str!("fixtures/borrow_shapes/unbuildable.rs")
);

fn write(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("fixture directories");
    std::fs::write(path, content).expect("fixture file");
}

fn generate(root: &Path, language: Language, backend: &dyn Backend, core: &str) -> PathBuf {
    generate_with(root, language, backend, core, "")
}

/// [`generate`] with `crate_config` appended to the crate's configuration.
fn generate_with(root: &Path, language: Language, backend: &dyn Backend, core: &str, crate_config: &str) -> PathBuf {
    let source = root.join("crates/sample-core/src/lib.rs");
    write(&source, core);
    write(
        &root.join("crates/sample-core/Cargo.toml"),
        "[package]\nname = \"sample-core\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
         [dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\n\
         ahash = \"0.8\"\nserde_json = \"1\"\n",
    );
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample_core", "0.1.0", None).expect("extracts");
    let raw: NewAlefConfig = toml::from_str(&format!(
        "[workspace]\nlanguages = [\"python\", \"node\", \"ruby\", \"php\", \"wasm\", \"r\", \"elixir\", \"dart\"]\n\
         [[crates]]\nname = \"sample-core\"\nsources = [\"crates/sample-core/src/lib.rs\"]\n\
         [crates.package_metadata]\nauthors = [\"Sample Author\"]\nlicense = \"MIT\"\n{crate_config}",
    ))
    .expect("configuration");
    let mut config = raw.resolve().expect("resolves").remove(0);
    config.workspace_root = Some(root.to_path_buf());
    for (name, path) in [
        ("ruby", "packages/ruby/ext/sample_core_rb/src"),
        ("r", "packages/r/src/rust/src"),
        ("elixir", "packages/elixir/native/sample_core_nif/src"),
    ] {
        config.output_paths.insert(name.into(), root.join(path));
    }
    // As the pipeline does before any emitter runs. ~keep
    let api = config.trait_bridge_language_surface(&api, language).unwrap_or(api);
    let scaffold = alef::scaffold::scaffold(&api, &config, &[language]).expect("scaffolds");
    let bindings = backend.generate_bindings(&api, &config).expect("generates");
    let mut manifests = Vec::new();
    for file in scaffold.into_iter().chain(bindings) {
        let path = root.join(&file.path);
        write(&path, &file.content);
        if path.ends_with("Cargo.toml") && file.content.contains("[lib]") {
            manifests.push(path);
        }
    }
    assert_eq!(manifests.len(), 1, "{language:?}: {manifests:?}");
    let manifest = manifests.remove(0);
    if language == Language::Dart {
        // flutter_rust_bridge_codegen writes this module; the bridge functions compile without it. ~keep
        write(&manifest.with_file_name("src").join("frb_generated.rs"), "");
    }
    manifest
}

/// Every Rust source below `directory`, concatenated. Empty when it does not exist.
fn rust_sources(directory: &Path) -> String {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return String::new();
    };
    entries
        .map(|entry| entry.expect("directory entry").path())
        .map(|path| match path.extension() {
            _ if path.is_dir() => rust_sources(&path),
            Some(extension) if extension == "rs" => std::fs::read_to_string(&path).expect("Rust source"),
            _ => String::new(),
        })
        .collect()
}

/// The generated binding sources of the crate under `root`, without the core crate's own.
fn binding_sources(root: &Path) -> String {
    [
        "packages",
        "crates/sample-core-node",
        "crates/sample-core-py",
        "crates/sample-core-wasm",
        "crates/sample-core-php",
    ]
    .iter()
    .map(|directory| rust_sources(&root.join(directory)))
    .collect()
}

fn backends() -> [(Language, &'static dyn Backend); 7] {
    [
        (Language::Python, &Pyo3Backend),
        (Language::Node, &NapiBackend),
        (Language::Ruby, &MagnusBackend),
        (Language::Php, &PhpBackend),
        (Language::Wasm, &WasmBackend),
        (Language::R, &ExtendrBackend),
        (Language::Elixir, &RustlerBackend),
    ]
}

fn compile(language: Language, backend: &dyn Backend, core: &str, target: Option<&str>) {
    compile_with(language, backend, core, "", target);
}

fn compile_with(language: Language, backend: &dyn Backend, core: &str, crate_config: &str, target: Option<&str>) {
    let temporary = tempfile::tempdir().expect("tempdir");
    let root = temporary.path();
    let manifest = generate_with(root, language, backend, core, crate_config);
    let content = std::fs::read_to_string(&manifest).expect("manifest");
    if !content.contains("\n[workspace]") {
        write(&manifest, &format!("{content}\n[workspace]\n"));
    }
    let output = std::env::var_os("ALEF_BORROW_SHAPES_TARGET_DIR")
        .map_or_else(|| root.join("target"), PathBuf::from)
        .join(format!("{language:?}"));
    let mut cargo = Command::new("cargo");
    cargo
        .args(["check", "--quiet", "--manifest-path"])
        .arg(&manifest)
        .current_dir(manifest.parent().expect("crate directory"))
        .env("CARGO_TARGET_DIR", output)
        .env("CARGO_INCREMENTAL", "0")
        .env("RUSTC_WRAPPER", "");
    if let Some(target) = target {
        cargo.args(["--target", target]);
    }
    let result = cargo.output().expect("spawns cargo");
    assert!(
        result.status.success(),
        "{language:?} binding does not compile:\n{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

macro_rules! compiles {
    ($($name:ident, $language:ident, $backend:ident, $target:expr;)*) => {$(
        #[test]
        #[ignore = "requires the language toolchain"]
        fn $name() {
            compile(Language::$language, &$backend, CORE, $target);
        }
    )*};
}

compiles! {
    python, Python, Pyo3Backend, None;
    node, Node, NapiBackend, None;
    ruby, Ruby, MagnusBackend, None;
    php, Php, PhpBackend, None;
    wasm, Wasm, WasmBackend, Some("wasm32-unknown-unknown");
    r, R, ExtendrBackend, None;
    elixir, Elixir, RustlerBackend, None;
}

macro_rules! compiles_wrapped {
    ($($name:ident, $language:ident, $backend:expr, $target:expr;)*) => {$(
        #[test]
        #[ignore = "compiles the generated binding and needs the host toolchain"]
        fn $name() {
            compile(Language::$language, &$backend, WRAPPED, $target);
        }
    )*};
}

compiles_wrapped! {
    python_wrapped_borrows, Python, Pyo3Backend, None;
    node_wrapped_borrows, Node, NapiBackend, None;
    ruby_wrapped_borrows, Ruby, MagnusBackend, None;
    php_wrapped_borrows, Php, PhpBackend, None;
    wasm_wrapped_borrows, Wasm, WasmBackend, Some("wasm32-unknown-unknown");
    r_wrapped_borrows, R, ExtendrBackend, None;
    elixir_wrapped_borrows, Elixir, RustlerBackend, None;
}

macro_rules! compiles_lifetimes {
    ($core:ident: $($name:ident, $language:ident, $backend:expr, $target:expr;)*) => {$(
        #[test]
        #[ignore = "compiles the generated binding and needs the host toolchain"]
        fn $name() {
            compile(Language::$language, &$backend, $core, $target);
        }
    )*};
}

compiles_lifetimes! { LIFETIMES:
    python_lifetime_borrows, Python, Pyo3Backend, None;
    node_lifetime_borrows, Node, NapiBackend, None;
    ruby_lifetime_borrows, Ruby, MagnusBackend, None;
    php_lifetime_borrows, Php, PhpBackend, None;
    wasm_lifetime_borrows, Wasm, WasmBackend, Some("wasm32-unknown-unknown");
    r_lifetime_borrows, R, ExtendrBackend, None;
    elixir_lifetime_borrows, Elixir, RustlerBackend, None;
}

// PHP is left out: its wrapper of the constructor itself passes a `String` where the `Cow` goes.
compiles_lifetimes! { LIFETIME_STRINGS:
    python_lifetime_string_borrows, Python, Pyo3Backend, None;
    node_lifetime_string_borrows, Node, NapiBackend, None;
    ruby_lifetime_string_borrows, Ruby, MagnusBackend, None;
    wasm_lifetime_string_borrows, Wasm, WasmBackend, Some("wasm32-unknown-unknown");
    r_lifetime_string_borrows, R, ExtendrBackend, None;
    elixir_lifetime_string_borrows, Elixir, RustlerBackend, None;
}

#[test]
fn every_rust_binding_omits_a_lifetime_type_only_when_it_has_no_constructor() {
    for (language, backend) in backends() {
        let root = tempfile::tempdir().expect("tempdir");
        generate(root.path(), language, backend, &format!("{LIFETIMES}{UNBUILDABLE}"));
        let binding = binding_sources(root.path());
        for function in ["lent", "lent_all"] {
            assert!(
                binding.contains(&format!("sample_core::{function}(")),
                "{language:?} does not call {function}"
            );
        }
        for function in ["bare", "bare_all"] {
            assert!(
                !binding.contains(&format!("sample_core::{function}(")),
                "{language:?} calls {function}"
            );
        }
    }
}

#[test]
fn every_rust_binding_calls_each_convertible_shape_and_omits_the_static_one() {
    const CALLED: [&str; 15] = [
        "plain_ref_slice",
        "plain_opt_ref_slice",
        "plain_opt_ref_vec",
        "plain_opt_ref_vec_of_ref",
        "plain_ref_option",
        "plain_ref_option_vec",
        "plain_ref_box",
        "plain_ref_arc",
        "plain_opt_ref_box",
        "plain_box_slice",
        "plain_arc_slice",
        "later_ref_box",
        "boxed_mode",
        "mode_refs",
        "optional_mode",
    ];
    for (language, backend) in backends() {
        let root = tempfile::tempdir().expect("tempdir");
        generate(root.path(), language, backend, WRAPPED);
        let binding = binding_sources(root.path());
        for function in CALLED {
            assert!(
                binding.contains(&format!("sample_core::{function}(")),
                "{language:?} does not call {function}"
            );
        }
        assert!(!binding.contains("static_chars"), "{language:?}");
    }
}

#[test]
fn every_rust_binding_keeps_the_string_and_vector_borrows_it_can_lend() {
    let api_names: Vec<&str> = CORE
        .lines()
        .filter_map(|line| line.trim_start().strip_prefix("pub fn "))
        .filter_map(|line| line.split('(').next())
        .filter(|name| name.starts_with("plain_"))
        .collect();
    assert!(api_names.contains(&"plain_opt_vec_strings"), "{api_names:?}");
    for (language, backend) in backends() {
        let root = tempfile::tempdir().expect("tempdir");
        generate(root.path(), language, backend, CORE);
        let binding = binding_sources(root.path());
        for function in &api_names {
            assert!(
                binding.contains(&format!("sample_core::{function}(")),
                "{language:?} does not call {function}"
            );
        }
    }
}

const AHASH_MAPS: &str = include_str!("fixtures/borrow_shapes/ahash_maps.rs");

compiles_lifetimes! { AHASH_MAPS:
    python_ahash_maps, Python, Pyo3Backend, None;
    node_ahash_maps, Node, NapiBackend, None;
    wasm_ahash_maps, Wasm, WasmBackend, Some("wasm32-unknown-unknown");
    ruby_ahash_maps, Ruby, MagnusBackend, None;
    php_ahash_maps, Php, PhpBackend, None;
    r_ahash_maps, R, ExtendrBackend, None;
    elixir_ahash_maps, Elixir, RustlerBackend, None;
    dart_ahash_maps, Dart, DartBackend, None;
}

#[test]
fn each_binding_converts_every_ahash_map_argument() {
    // The fixture has ten callables. Ruby and PHP bind no static `detached`; R binds the free functions only.
    let converting: [(Language, &dyn Backend, usize); 6] = [
        (Language::Python, &Pyo3Backend, 10),
        (Language::Ruby, &MagnusBackend, 9),
        (Language::Php, &PhpBackend, 9),
        (Language::R, &ExtendrBackend, 4),
        (Language::Elixir, &RustlerBackend, 10),
        (Language::Dart, &DartBackend, 10),
    ];
    for (language, backend, expected) in converting {
        let root = tempfile::tempdir().expect("tempdir");
        generate(root.path(), language, backend, AHASH_MAPS);
        let binding = binding_sources(root.path());
        let converted = binding.matches("(k.into(), v.into())").count();
        assert!(
            converted >= expected,
            "{language:?}: {converted} of {expected}\n{binding}"
        );
    }
}

const BRIDGED: &str = "
pub trait Counter: Send + Sync {
    fn count(&self, values: &'static [char]) -> u32;
}
";

const BRIDGE: &str = "[[crates.trait_bridges]]\ntrait_name = \"Counter\"\n";

#[test]
fn a_trait_bridge_implements_a_method_whose_parameter_no_binding_could_lend() {
    let root = tempfile::tempdir().expect("tempdir");
    generate_with(root.path(), Language::Python, &Pyo3Backend, BRIDGED, BRIDGE);
    let binding = binding_sources(root.path());
    assert!(binding.contains("impl sample_core::Counter for"), "{binding}");
    assert!(binding.contains("fn count("), "{binding}");
}

#[test]
#[ignore = "requires Python with development headers"]
fn python_trait_bridge_with_an_unlendable_method_parameter() {
    compile_with(Language::Python, &Pyo3Backend, BRIDGED, BRIDGE, None);
}

/// Returns of unit enums that derive one `serde` trait each.
const ONE_SIDED: &str = "
#[derive(Clone, serde::Deserialize)]
#[serde(rename_all = \"snake_case\")]
pub enum Read { FirstChoice, Second }

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = \"snake_case\")]
pub enum Written { FirstChoice, Second }

#[derive(Clone)]
pub struct Source {
    size: u32,
}

impl Source {
    pub fn open() -> Source { Source { size: 0 } }
    pub fn read(&self) -> Read { Read::Second }
    pub fn written(&self) -> Written { Written::Second }
    pub fn size(&self) -> u32 { self.size }
}

pub fn read() -> Read { Read::Second }

pub fn written() -> Written { Written::Second }
";

#[test]
fn php_writes_an_enum_with_serde_only_where_it_derives_serialize() {
    let root = tempfile::tempdir().expect("tempdir");
    generate(root.path(), Language::Php, &PhpBackend, ONE_SIDED);
    let binding = binding_sources(root.path());
    let body = |name: &str| {
        let start = binding
            .find(&format!("impl AlefVariantName for sample_core::{name} "))
            .unwrap_or_else(|| panic!("no impl for {name}: {binding}"));
        binding[start..].split("\nimpl ").next().expect("impl").to_string()
    };
    assert!(!body("Read").contains("serde_json"), "{}", body("Read"));
    assert!(body("Written").contains("serde_json::to_value"), "{}", body("Written"));
}

#[test]
#[ignore = "requires PHP with development headers"]
fn php_unit_enum_returns_with_one_serde_derive() {
    compile(Language::Php, &PhpBackend, ONE_SIDED, None);
}

#[test]
#[ignore = "requires PHP with development headers"]
fn php_unit_enum_returns() {
    compile(Language::Php, &PhpBackend, UNIT_ENUMS, None);
}

#[test]
#[ignore = "requires PHP with development headers"]
fn php_unit_enum_returns_without_serde_or_debug() {
    compile(Language::Php, &PhpBackend, BARE_ENUMS, None);
}

#[test]
fn php_returns_a_serde_unit_enum_without_requiring_debug() {
    let root = tempfile::tempdir().expect("tempdir");
    let manifest = generate(root.path(), Language::Php, &PhpBackend, UNIT_ENUMS);
    let binding = std::fs::read_to_string(manifest.with_file_name("src").join("lib.rs")).expect("binding source");
    assert!(binding.contains("serde_json::to_value"), "{binding}");
    assert!(!binding.contains("{:?}"), "{binding}");
}

/// Assert that the PHP binding of `core` names the return of `sample_core::{function}()` through
/// `AlefVariantName`, not through serde.
fn assert_php_formats_with_debug(core: &str, function: &str) {
    let root = tempfile::tempdir().expect("tempdir");
    let manifest = generate(root.path(), Language::Php, &PhpBackend, core);
    let binding = std::fs::read_to_string(manifest.with_file_name("src").join("lib.rs")).expect("binding source");
    let expected = format!("AlefVariantName::alef_variant_name(&sample_core::{function}())");
    assert!(binding.contains(&expected), "{binding}");
}

#[test]
fn php_formats_every_other_enum_return_with_debug() {
    const OTHERS: &str = "
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum Data { Empty, Sized(u32) }

#[derive(Debug, Clone)]
pub enum Bare { First }

pub fn data() -> Data { Data::Empty }

pub fn bare() -> Bare { Bare::First }
";
    let root = tempfile::tempdir().expect("tempdir");
    let manifest = generate(root.path(), Language::Php, &PhpBackend, OTHERS);
    let binding = std::fs::read_to_string(manifest.with_file_name("src").join("lib.rs")).expect("binding source");
    assert!(
        binding.contains("AlefVariantName::alef_variant_name(&sample_core::bare())"),
        "{binding}"
    );
    assert!(
        binding.contains("serde_json::to_string(&sample_core::data())"),
        "{binding}"
    );
}

#[test]
fn php_returns_a_serialize_only_data_enum_as_json() {
    const REPORT: &str = "
#[derive(serde::Serialize)]
pub enum Report { Empty, Sized(u32) }

pub fn report() -> Report { Report::Empty }
";
    let root = tempfile::tempdir().expect("tempdir");
    let manifest = generate(root.path(), Language::Php, &PhpBackend, REPORT);
    let binding = std::fs::read_to_string(manifest.with_file_name("src").join("lib.rs")).expect("binding source");
    assert!(
        binding.contains("serde_json::to_string(&sample_core::report())"),
        "{binding}"
    );
    assert!(!binding.contains("{:?}"), "{binding}");
}

#[test]
#[ignore = "requires PHP with development headers"]
fn php_serde_data_enum_returns_need_no_debug() {
    const DATA: &str = "
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub enum Data { Empty, Sized(u32) }

pub fn data() -> Data { Data::Empty }

#[derive(serde::Serialize)]
pub enum Report { Empty, Sized(u32) }

pub fn report() -> Report { Report::Empty }

pub fn optional_report() -> Option<Report> { None }

pub fn optional_data() -> Option<Data> { None }

pub fn all_data() -> Vec<Data> { Vec::new() }

pub struct Source;

impl Source {
    pub fn open() -> Source { Source }

    pub fn current(&self) -> Data { Data::Empty }
}
";
    compile(Language::Php, &PhpBackend, DATA, None);
}

#[test]
fn php_formats_an_enum_with_a_hidden_data_variant_with_debug() {
    let core = "
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum Kind { Plain, #[doc(hidden)] Sized(u32) }

pub fn kind() -> Kind { Kind::Plain }
";
    assert_php_formats_with_debug(core, "kind");
}

#[test]
fn php_formats_an_enum_with_a_skipped_data_variant_with_debug() {
    let core = "
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum Kind { Plain, #[cfg_attr(alef, alef(skip))] Sized(u32) }

pub fn kind() -> Kind { Kind::Plain }
";
    assert_php_formats_with_debug(core, "kind");
}

#[test]
fn php_formats_an_enum_with_an_untagged_variant_with_debug() {
    let core = "
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum Kind { Plain, #[serde(untagged)] Other }

pub fn kind() -> Kind { Kind::Plain }
";
    assert_php_formats_with_debug(core, "kind");
}

// Node and PHP are left out: they write the `compile_error!` conversion of `Bare` whether or not any
// function takes one.
compiles_lifetimes! { OMITTED:
    python_omitted_lifetime_borrows, Python, Pyo3Backend, None;
    ruby_omitted_lifetime_borrows, Ruby, MagnusBackend, None;
    wasm_omitted_lifetime_borrows, Wasm, WasmBackend, Some("wasm32-unknown-unknown");
    r_omitted_lifetime_borrows, R, ExtendrBackend, None;
    elixir_omitted_lifetime_borrows, Elixir, RustlerBackend, None;
}

/// A type with a lifetime: its name, its one field and the items of its `impl`.
type Constructed = (&'static str, &'static str, &'static str);

/// Types with a constructor the conversion calls, whether or not the call type-checks. 1.5.0 emitted each.
const CALLED: &[Constructed] = &[
    ("Sized", "size: u32", "pub fn build(size: u32)"),
    ("Named", "settings: Settings", "pub fn build(settings: Settings)"),
    ("Counts", "counts: Vec<u32>", "pub fn build(counts: Vec<u32>)"),
    ("Blob", "data: bytes::Bytes", "pub fn build(data: bytes::Bytes)"),
    (
        "File",
        "path: std::path::PathBuf",
        "pub fn build(path: std::path::PathBuf)",
    ),
    (
        "Table",
        "map: std::collections::BTreeMap<String, u32>",
        "pub fn build(map: std::collections::BTreeMap<String, u32>)",
    ),
    ("Narrow", "count: Option<u64>", "pub fn build(count: Option<u64>)"),
    ("Borrowing", "title: String", "pub fn build(title: &str)"),
    ("Extra", "size: u32", "pub fn build(size: u32, other: Option<&u32>)"),
];

/// Types with no constructor the conversion can call, so it is `compile_error!`.
const WITHOUT_CONSTRUCTOR: &[Constructed] = &[
    ("Missing", "size: u32", ""),
    ("Partial", "size: u32", "pub fn build(other: u32)"),
    // The extractor takes a `new` returning `Self` for the binding's own constructor.
    ("Constructed", "size: u32", "pub fn new(size: u32)"),
];

#[test]
fn every_rust_binding_calls_each_constructor_and_omits_a_type_without_one() {
    let mut source = "#[derive(Clone, Default)]\npub struct Settings { pub depth: u32 }\n".to_string();
    for (name, field, constructor) in CALLED.iter().chain(WITHOUT_CONSTRUCTOR) {
        let constructor = match *constructor {
            "" => String::new(),
            signature => format!("{signature} -> Self {{ todo!() }}"),
        };
        source.push_str(&format!(
            "#[derive(Clone)]\npub struct {name}<'a> {{ pub {field}, marker: std::marker::PhantomData<&'a str> }}\n\
             impl<'a> {name}<'a> {{ {constructor} }}\n\
             pub fn lent_{}(value: &{name}<'_>) -> u32 {{ 0 }}\n",
            name.to_lowercase()
        ));
    }
    for (language, backend) in backends() {
        let root = tempfile::tempdir().expect("tempdir");
        generate(root.path(), language, backend, &source);
        let binding = binding_sources(root.path());
        let calls = |name: &str| binding.contains(&format!("sample_core::lent_{}(", name.to_lowercase()));
        for (name, ..) in CALLED {
            assert!(calls(name), "{language:?} does not lend {name}");
        }
        for (name, ..) in WITHOUT_CONSTRUCTOR {
            assert!(!calls(name), "{language:?} lends {name}");
        }
    }
}

const MAPS: &str = include_str!("fixtures/borrow_shapes/maps.rs");

compiles_lifetimes! { MAPS:
    python_maps, Python, Pyo3Backend, None;
    node_maps, Node, NapiBackend, None;
    ruby_maps, Ruby, MagnusBackend, None;
    php_maps, Php, PhpBackend, None;
    wasm_maps, Wasm, WasmBackend, Some("wasm32-unknown-unknown");
    r_maps, R, ExtendrBackend, None;
    elixir_maps, Elixir, RustlerBackend, None;
    dart_maps, Dart, DartBackend, None;
}

#[test]
fn every_rust_binding_calls_each_free_function_taking_a_map() {
    let names: Vec<&str> = MAPS
        .lines()
        .filter_map(|line| line.strip_prefix("pub fn "))
        .filter_map(|line| line.split('(').next())
        .collect();
    assert_eq!(names.len(), 32, "{names:?}");
    let mut all = backends().to_vec();
    all.push((Language::Dart, &DartBackend));
    for (language, backend) in all {
        let root = tempfile::tempdir().expect("tempdir");
        generate(root.path(), language, backend, MAPS);
        let binding = binding_sources(root.path());
        for name in &names {
            assert!(
                binding.contains(&format!("sample_core::{name}(")),
                "{language:?} does not call {name}"
            );
        }
    }
}

const ENUM_MAPS: &str = include_str!("fixtures/borrow_shapes/enum_maps.rs");

compiles_lifetimes! { ENUM_MAPS:
    python_enum_maps, Python, Pyo3Backend, None;
    node_enum_maps, Node, NapiBackend, None;
    ruby_enum_maps, Ruby, MagnusBackend, None;
    php_enum_maps, Php, PhpBackend, None;
    wasm_enum_maps, Wasm, WasmBackend, Some("wasm32-unknown-unknown");
    r_enum_maps, R, ExtendrBackend, None;
    elixir_enum_maps, Elixir, RustlerBackend, None;
    dart_enum_maps, Dart, DartBackend, None;
}
