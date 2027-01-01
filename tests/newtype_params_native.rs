//! Functions and methods taking a tuple newtype inside a slice or list. Compile the binding crate each
//! backend generates for them.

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

const CORE: &str = include_str!("fixtures/newtype_params/core.rs");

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
