use crate::backends::php::PhpBackend;
use crate::core::backend::Backend;
use crate::test_support::{dynamic_wrappers, toolchain};

#[test]
fn generated_php_tests_run_and_catch_broken_wrappers() {
    let config = dynamic_wrappers::config("php", "");
    let files = PhpBackend
        .generate_public_api(&dynamic_wrappers::surface(), &config)
        .expect("generate");
    let Some(php) = toolchain::PHP.open() else {
        return;
    };
    let directory = tempfile::tempdir().expect("temporary project");
    dynamic_wrappers::write(directory.path(), &files);
    let project = directory.path().join("crates/demo-php");
    let facade = project.join("src/Demo.php");
    dynamic_wrappers::assert_suite_catches(
        &php,
        &["-n", "tests/alef_wrappers_test.php"],
        &project,
        &[
            (
                &facade,
                "DemoApi::build($title, $count, $label)",
                "DemoApi::build($title, $count)",
            ),
            (
                &facade,
                "DemoApi::build($title, $count",
                "DemoApi::build($count, $title",
            ),
            (&facade, "DemoApi::render", "DemoApi::fetch"),
            (
                &facade,
                "DemoApi::toggle($first, $second)",
                "DemoApi::toggle($second, $first)",
            ),
        ],
    );
}
