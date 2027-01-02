use crate::backends::extendr::ExtendrBackend;
use crate::core::backend::Backend;
use crate::test_support::{dynamic_wrappers, toolchain};

#[test]
fn generated_r_tests_run_and_catch_broken_wrappers() {
    let config = dynamic_wrappers::config("r", "");
    let files = ExtendrBackend
        .generate_public_api(&dynamic_wrappers::surface(), &config)
        .expect("generate");
    let Some(rscript) = toolchain::R.open() else {
        return;
    };
    let directory = tempfile::tempdir().expect("temporary project");
    dynamic_wrappers::write(directory.path(), &files);
    let project = directory.path().join("packages/r");
    let wrappers = project.join("R/extendr-wrappers.R");
    dynamic_wrappers::assert_suite_catches(
        &rscript,
        &["tools/alef_wrappers.R"],
        &project,
        &[
            (
                &wrappers,
                "\"wrap__build\", title, count",
                "\"wrap__build\", count, title",
            ),
            (&wrappers, "\"wrap__fetch\"", "\"wrap__render\""),
            (
                &wrappers,
                "\"wrap__Session__push\", self, values, flag",
                "\"wrap__Session__push\", self, values",
            ),
            (&wrappers, "func <- Session[[name]]", "func <- Session[[\"new\"]]"),
            (&wrappers, "options = Options$default()", "options = Options$missing()"),
        ],
    );
}
