//! Newtypes inside lists and maps, and struct methods taking containers. Compile the binding crate
//! each backend generates for them.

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

const CORE: &str = include_str!("fixtures/newtype_containers/core.rs");
const VALUE_LISTS: &str = include_str!("fixtures/newtype_containers/value_lists.rs");
const METHODS: &str = include_str!("fixtures/newtype_containers/methods.rs");

#[test]
fn should_generate_every_struct_method_of_the_php_binding() {
    let root = tempfile::tempdir().expect("tempdir");
    let manifest = binding_compile::generate(root.path(), Language::Php, &PhpBackend, METHODS);
    let source = std::fs::read_to_string(manifest.with_file_name("src").join("lib.rs")).expect("binding source");

    for method in ["count", "total", "weigh"] {
        assert!(
            source.contains(&format!("pub fn {method}(&self")),
            "{method} is missing"
        );
    }
}

#[test]
#[ignore = "requires PHP with development headers"]
fn should_compile_the_php_binding_with_struct_methods_taking_maps() {
    binding_compile::compile(Language::Php, &PhpBackend, METHODS, None);
}

#[test]
#[ignore = "requires PHP with development headers"]
fn should_compile_the_php_binding_with_lists_of_json_newtypes() {
    binding_compile::compile(Language::Php, &PhpBackend, VALUE_LISTS, None);
}

#[test]
#[ignore = "requires Cargo NAPI dependencies"]
fn should_compile_the_node_binding_with_lists_of_json_newtypes() {
    binding_compile::compile(Language::Node, &NapiBackend, VALUE_LISTS, None);
}

#[test]
fn should_rewrap_newtype_map_keys_and_values() {
    let root = tempfile::tempdir().expect("tempdir");
    let manifest = binding_compile::generate(root.path(), Language::Php, &PhpBackend, CORE);
    let source = std::fs::read_to_string(manifest.with_file_name("src").join("lib.rs")).expect("binding source");

    assert!(
        source.contains("(sample_core::Id(key), value)"),
        "a map key lost its newtype"
    );
    assert!(
        source.contains("(key, sample_core::Id(value))"),
        "a map value lost its newtype"
    );
}

macro_rules! compile_tests {
    ($($name:ident: $language:ident, $backend:expr, $target:expr, $needs:literal;)*) => {
        $(
            #[test]
            #[ignore = $needs]
            fn $name() {
                binding_compile::compile(Language::$language, &$backend, CORE, $target);
            }
        )*
    };
}

compile_tests! {
    should_compile_the_python_binding: Python, Pyo3Backend, None, "requires Cargo PyO3 dependencies and Python";
    should_compile_the_node_binding: Node, NapiBackend, None, "requires Cargo NAPI dependencies";
    should_compile_the_ruby_binding: Ruby, MagnusBackend, None, "requires Ruby with development headers";
    should_compile_the_php_binding: Php, PhpBackend, None, "requires PHP with development headers";
    should_compile_the_wasm_binding: Wasm, WasmBackend, Some("wasm32-unknown-unknown"), "requires the wasm32 target";
    should_compile_the_r_binding: R, ExtendrBackend, None, "requires R with development headers";
    should_compile_the_dart_binding: Dart, DartBackend, None, "requires Cargo flutter_rust_bridge dependencies";
    should_compile_the_elixir_binding: Elixir, RustlerBackend, None, "requires Cargo Rustler dependencies";
    should_compile_the_c_binding: Ffi, FfiBackend, None, "requires Cargo FFI dependencies";
    should_compile_the_jni_binding: Jni, JniBackend, None, "requires Cargo JNI dependencies";
    should_compile_the_swift_binding: Swift, SwiftBackend, None, "requires Cargo swift-bridge dependencies";
}
