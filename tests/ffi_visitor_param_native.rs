//! The C ABI wrappers of a function that takes its visitor as a parameter compile.

#[path = "support/ffi_cancel.rs"]
mod ffi_cancel;

const FIXTURE: &str = include_str!("fixtures/ffi_visitor_param/core.rs.txt");

const CONFIG: &str = r#"
[[crates.trait_bridges]]
trait_name = "Visitor"
type_alias = "VisitorHandle"
param_name = "visitor"
context_type = "NodeContext"
result_type = "VisitResult"
options_type = "RenderOptions"
"#;

fn compile(core: &str) {
    let directory = tempfile::tempdir().expect("native fixture");
    let root = directory.path();
    let (api, mut config) = ffi_cancel::prepare_with(root, core, CONFIG);
    config.ffi.as_mut().expect("[crates.ffi]").visitor_callbacks = true;
    assert!(ffi_cancel::build_library(root, &api, &config).is_file());
}

#[test]
#[ignore = "requires Cargo FFI dependencies"]
fn should_compile_the_c_wrappers_of_a_visitor_function_returning_a_string() {
    compile(FIXTURE);
}

#[test]
#[ignore = "requires Cargo FFI dependencies"]
fn should_compile_the_c_wrappers_of_a_visitor_function_returning_a_named_type() {
    let core = FIXTURE
        .replace("Result<String, RenderError>", "Result<NodeContext, RenderError>")
        .replace(
            "Ok(format!(\"{text}:{width}:{}\", visitor.is_some()))",
            "Ok(NodeContext { name: format!(\"{text}:{}\", visitor.is_some()), depth: width as usize })",
        );
    assert_ne!(core, FIXTURE);
    compile(&core);
}
