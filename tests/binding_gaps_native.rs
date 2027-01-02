//! Core shapes whose generated bindings did not compile or lost an item (#1622 to #1626).

use alef::backends::dart::DartBackend;
use alef::backends::extendr::ExtendrBackend;
use alef::backends::ffi::FfiBackend;
use alef::backends::jni::JniBackend;
use alef::backends::magnus::MagnusBackend;
use alef::backends::napi::NapiBackend;
use alef::backends::php::PhpBackend;
use alef::backends::pyo3::Pyo3Backend;
use alef::backends::rustler::RustlerBackend;
use alef::backends::swift::SwiftBackend;
use alef::backends::wasm::WasmBackend;
use alef::core::config::Language;

#[path = "support/binding_compile.rs"]
mod binding_compile;

const VALUE_LISTS: &str = include_str!("fixtures/newtype_containers/value_lists.rs");
const LIST_METHODS: &str = include_str!("fixtures/binding_gaps/list_methods.rs");
const MAP_METHODS: &str = include_str!("fixtures/binding_gaps/map_methods.rs");
const INTEGER_MAPS: &str = include_str!("fixtures/binding_gaps/integer_maps.rs");
const OWN_NAME: &str = include_str!("fixtures/binding_gaps/own_name.rs");

macro_rules! compile_tests {
    ($module:ident, $core:expr $(, $extra:ident: $extra_language:ident, $extra_backend:expr, $extra_needs:literal)?) => {
        mod $module {
            use super::*;

            compile_tests! {@each $core;
                python: Python, Pyo3Backend, None, "requires Cargo PyO3 dependencies and Python";
                node: Node, NapiBackend, None, "requires Cargo NAPI dependencies";
                ruby: Ruby, MagnusBackend, None, "requires Ruby with development headers";
                php: Php, PhpBackend, None, "requires PHP with development headers";
                wasm: Wasm, WasmBackend, Some("wasm32-unknown-unknown"), "requires the wasm32 target";
                dart: Dart, DartBackend, None, "requires Cargo flutter_rust_bridge dependencies";
                elixir: Elixir, RustlerBackend, None, "requires Cargo Rustler dependencies";
                c: Ffi, FfiBackend, None, "requires Cargo FFI dependencies";
                jni: Jni, JniBackend, None, "requires Cargo JNI dependencies";
                swift: Swift, SwiftBackend, None, "requires Cargo swift-bridge dependencies";
                $($extra: $extra_language, $extra_backend, None, $extra_needs;)?
            }
        }
    };
    (@each $core:expr; $($name:ident: $language:ident, $backend:expr, $target:expr, $needs:literal;)*) => {
        $(
            #[test]
            #[ignore = $needs]
            fn $name() {
                binding_compile::compile(Language::$language, &$backend, $core, $target);
            }
        )*
    };
}

compile_tests!(value_lists, VALUE_LISTS, r: R, ExtendrBackend, "requires R with development headers");
// R holds a `u64` as `f64` and converts no list of them, so its methods taking lists stay refused.
compile_tests!(list_methods, LIST_METHODS);
compile_tests!(map_methods, MAP_METHODS, r: R, ExtendrBackend, "requires R with development headers");
compile_tests!(integer_maps, INTEGER_MAPS, r: R, ExtendrBackend, "requires R with development headers");
compile_tests!(own_name, OWN_NAME, r: R, ExtendrBackend, "requires R with development headers");

const KEYED_VALUES: &str = include_str!("fixtures/binding_gaps/keyed_values.rs");
const SHARED_MAP: &str = include_str!("fixtures/newtype_containers/shared_map.rs");

#[test]
#[ignore = "requires R with development headers"]
fn should_compile_the_r_binding_with_struct_and_integer_newtype_maps() {
    binding_compile::compile(Language::R, &ExtendrBackend, KEYED_VALUES, None);
}

#[test]
#[ignore = "requires Cargo flutter_rust_bridge dependencies"]
fn should_compile_the_dart_binding_with_a_shared_newtype_map() {
    binding_compile::compile(Language::Dart, &DartBackend, SHARED_MAP, None);
}

#[test]
#[ignore = "requires Cargo swift-bridge dependencies"]
fn should_compile_the_swift_binding_with_a_shared_newtype_map() {
    binding_compile::compile(Language::Swift, &SwiftBackend, SHARED_MAP, None);
}

const SHARED_NUMBERS: &str = include_str!("fixtures/binding_gaps/shared_numbers.rs");

#[test]
#[ignore = "requires R with development headers"]
fn should_compile_the_r_binding_with_shared_and_newtype_numeric_maps() {
    binding_compile::compile(Language::R, &ExtendrBackend, SHARED_NUMBERS, None);
}

fn binding_source(language: Language, backend: &dyn alef::core::backend::Backend, core: &str) -> String {
    let root = tempfile::tempdir().expect("tempdir");
    let manifest = binding_compile::generate(root.path(), language, backend, core);
    // The Ruby crate keeps its manifest one directory below its sources.
    let beside = manifest.with_file_name("src").join("lib.rs");
    let source = if beside.exists() {
        beside
    } else {
        manifest.with_file_name("..").join("src").join("lib.rs")
    };
    std::fs::read_to_string(source).expect("binding source")
}

#[test]
fn should_generate_every_php_struct_method_taking_a_list() {
    let source = binding_source(Language::Php, &PhpBackend, LIST_METHODS);

    for method in ["pick", "narrow", "mix", "borrow", "maybe", "stack"] {
        assert!(
            source.contains(&format!("pub fn {method}(&self")),
            "{method} is missing"
        );
    }
}

#[test]
fn should_delegate_every_python_struct_method_taking_a_map() {
    let source = binding_source(Language::Python, &Pyo3Backend, MAP_METHODS);

    assert!(!source.contains("compile_error!"), "a method was not delegated");
}

#[test]
fn should_delegate_every_ruby_struct_method_taking_a_map() {
    let source = binding_source(Language::Ruby, &MagnusBackend, MAP_METHODS);

    assert!(!source.contains("compile_error!"), "a method was not delegated");
}

#[test]
fn should_parse_the_elements_of_a_dart_json_list() {
    let source = binding_source(Language::Dart, &DartBackend, VALUE_LISTS);

    // Text that is not JSON stays a string rather than becoming `null`.
    let parsed = "serde_json::from_str(&s).unwrap_or(serde_json::Value::String(s))";
    assert!(
        source.contains(&format!("{parsed}).map(sample_core::Schema)")),
        "{source}"
    );
    assert!(source.contains(&format!("{parsed}).collect()")), "{source}");
}

#[test]
fn should_rename_an_elixir_parameter_named_like_its_function() {
    let source = binding_source(Language::Elixir, &RustlerBackend, OWN_NAME);

    assert!(source.contains("fn holder(holder_arg: rustler::Term)"), "{source}");
}

const ASYNC_STRUCT_METHODS: &str = include_str!("fixtures/binding_gaps/async_struct_methods.rs");
compile_tests!(async_struct_methods, ASYNC_STRUCT_METHODS, r: R, ExtendrBackend, "requires R with development headers");

const JSON_AND_BYTES_RETURNS: &str = include_str!("fixtures/binding_gaps/json_and_bytes_returns.rs");

// Only Swift: the other backends have their own gaps with returned JSON containers.
#[test]
#[ignore = "requires Cargo swift-bridge dependencies"]
fn should_compile_the_swift_binding_returning_json_and_bytes() {
    binding_compile::compile(Language::Swift, &SwiftBackend, JSON_AND_BYTES_RETURNS, None);
}

const RETURNED_MAPS: &str = include_str!("fixtures/binding_gaps/returned_maps.rs");
compile_tests!(returned_maps, RETURNED_MAPS, r: R, ExtendrBackend, "requires R with development headers");

const JSON_ARGUMENTS: &str = include_str!("fixtures/binding_gaps/json_arguments.rs");
compile_tests!(json_arguments, JSON_ARGUMENTS, r: R, ExtendrBackend, "requires R with development headers");

#[test]
fn should_reject_invalid_json_for_a_top_level_value_argument() {
    let python = binding_source(Language::Python, &Pyo3Backend, JSON_ARGUMENTS);
    let ruby = binding_source(Language::Ruby, &MagnusBackend, JSON_ARGUMENTS);
    let r = binding_source(Language::R, &ExtendrBackend, JSON_ARGUMENTS);
    let dart = binding_source(Language::Dart, &DartBackend, JSON_ARGUMENTS);

    for source in [&python, &ruby] {
        assert!(source.contains("alef_require_json(\"value\", &value)"), "{source}");
    }
    // Ruby binds no static method of an opaque type, so only Python takes `seed`. ~keep
    assert!(python.contains("alef_require_json(\"seed\", &seed)"), "{python}");
    assert!(r.contains("`value` is not valid JSON"), "{r}");
    for name in ["value", "seed"] {
        assert!(dart.contains(&format!("{name} is not valid JSON")), "{dart}");
    }
    for source in [&python, &ruby, &r] {
        for silent in ["serde_json::from_str(&value)", "serde_json::from_str(s).ok()"] {
            assert!(!source.contains(silent), "{source}");
        }
    }
}

#[test]
fn should_keep_the_json_values_of_a_returned_map_where_the_binding_holds_them() {
    for source in [
        binding_source(Language::Node, &NapiBackend, RETURNED_MAPS),
        binding_source(Language::Wasm, &WasmBackend, RETURNED_MAPS),
    ] {
        assert!(!source.contains("(k, v.to_string())"), "{source}");
    }
    let python = binding_source(Language::Python, &Pyo3Backend, RETURNED_MAPS);
    assert!(python.contains("(k, v.to_string())"), "{python}");
}
