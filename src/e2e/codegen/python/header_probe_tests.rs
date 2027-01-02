//! The generated pytest header assertions, run with a real interpreter.

use super::render_http_test_function;
use crate::e2e::codegen::client::header_probe;

#[test]
fn header_expectations_hold_against_a_real_server() {
    header_probe::assert_cases(|_, (_, _, header, expected, _), url| {
        let mut test = String::new();
        render_http_test_function(&mut test, &header_probe::fixture("probe", header, expected));
        let script = format!("import json, os, re, urllib.error, urllib.request\n\n{test}\ntest_probe()\n");
        header_probe::outcome(
            std::process::Command::new("python3")
                .args(["-c", &script])
                .env("SUT_URL", url),
        )
    });
}
