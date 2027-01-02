use crate::backends::napi::NapiBackend;
use crate::core::backend::Backend;
use crate::test_support::{dynamic_wrappers, toolchain};

#[test]
fn generated_node_tests_run_and_catch_broken_wrappers() {
    let config = dynamic_wrappers::config("node", "");
    let files = NapiBackend
        .generate_type_stubs(&dynamic_wrappers::surface(), &config)
        .expect("generate");
    let Some(node) = toolchain::NODE.open() else {
        return;
    };
    let directory = tempfile::tempdir().expect("temporary project");
    dynamic_wrappers::write(directory.path(), &files);
    let project = directory.path().join("crates/demo-node");
    let shim = project.join("binding.cjs");
    let esm = project.join("index.mjs");
    dynamic_wrappers::assert_suite_catches(
        &node,
        &["--test", "alef_wrappers.test.mjs"],
        &project,
        &[
            (
                &shim,
                "result = fn.apply(this, args);",
                "result = fn.apply(this, args.slice(1));",
            ),
            (&shim, "delete error.cause;", ""),
            (&shim, "if (signal.aborted) cancellation.cancel();", ""),
            (&esm, "export const fetch = binding.fetch;", ""),
            (&esm, "binding.render;", "binding.build;"),
        ],
    );
}
