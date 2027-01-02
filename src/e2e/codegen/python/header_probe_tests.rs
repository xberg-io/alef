//! The generated pytest header assertions, run with a real interpreter.

use super::render_http_test_function;
use crate::e2e::codegen::client::header_probe;
use crate::e2e::codegen::python::test_file::render_test_file;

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

/// Run a whole generated test file, imports included, against one response.
fn run_file(expected: serde_json::Value, response: &'static [(&'static str, &'static str)]) -> (bool, String) {
    let mut fixture = header_probe::fixture("probe", "x-unused", "<<absent>>");
    fixture.http.as_mut().expect("HTTP fixture").expected_response =
        serde_json::from_value(expected).expect("expected response");
    let file = render_test_file(
        "headers",
        &[&fixture],
        &crate::e2e::config::E2eConfig::default(),
        &crate::core::config::ResolvedCrateConfig::default(),
        &[],
        &[],
        &[],
        &[],
        false,
    );
    header_probe::outcome(
        std::process::Command::new("python3")
            .args(["-c", &format!("{file}\ntest_probe()\n")])
            .env("SUT_URL", header_probe::serve(response)),
    )
}

#[test]
fn a_repeated_header_is_compared_by_its_first_value() {
    let (passed, output) = run_file(
        serde_json::json!({"status_code": 200, "headers": {"x-token": "abc"}}),
        &[("X-Token", "abc"), ("x-token", "def")],
    );
    assert!(passed, "{output}");
}

#[test]
fn a_gzip_body_is_decoded_before_it_is_compared() {
    for encoding in ["gzip", "<<present>>"] {
        let (passed, output) = run_file(
            serde_json::json!({"status_code": 200, "headers": {"content-encoding": encoding}, "body": "a"}),
            &[("Content-Encoding", "gzip")],
        );
        assert!(passed, "{encoding}: {output}");
    }
}
