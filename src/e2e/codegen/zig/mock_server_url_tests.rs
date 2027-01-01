//! A generated Zig test without a mock server address fails; it never calls a built-in address
//! (alef #1442 did the same for HTTP fixtures). ~keep

use super::*;

fn arg(name: &str, arg_type: &str) -> crate::e2e::config::ArgMapping {
    crate::e2e::config::ArgMapping {
        name: name.into(),
        field: format!("input.{name}"),
        arg_type: arg_type.into(),
        optional: false,
        owned: false,
        element_type: None,
        go_type: None,
        vec_inner_is_ref: false,
        trait_name: None,
    }
}

fn render(args: Vec<crate::e2e::config::ArgMapping>, client_factory: bool) -> String {
    let fixture = Fixture {
        id: "fetch_page".into(),
        input: serde_json::json!({"url": "/page", "config": {"base_url": "$mock_url/v1"}}),
        mock_response: serde_json::from_value(serde_json::json!({"status": 200})).expect("mock response"),
        assertions: vec![crate::e2e::fixture::Assertion {
            assertion_type: "equals".into(),
            field: Some("mock.requests.total".into()),
            value: Some(serde_json::json!(1)),
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut e2e = E2eConfig::default();
    e2e.call.function = "fetch".into();
    e2e.call.args = args;
    if client_factory {
        e2e.call.overrides.insert(
            "zig".into(),
            crate::e2e::config::CallOverride {
                client_factory: Some("create_client".into()),
                ..Default::default()
            },
        );
    }
    render_test_file(
        "mock",
        &[&fixture],
        &e2e,
        "fetch",
        "result",
        &[],
        "sample",
        "sample",
        &ResolvedCrateConfig::default(),
        &[],
        &[],
        crate::e2e::codegen::call_ir::CallIr::default(),
        &[],
    )
}

fn assert_every_lookup_fails_when_unset(out: &str, lookups: usize) {
    let lines: Vec<&str> = out
        .lines()
        .filter(|line| line.contains("getenv(\"MOCK_SERVER_URL\")"))
        .collect();
    assert!(lines.len() >= lookups, "expected {lookups} lookups:\n{out}");
    for line in lines {
        assert!(line.contains("else return error.MissingMockServer"), "{line}");
    }
    assert!(!out.contains("localhost"), "{out}");
}

#[test]
fn mock_url_arguments_and_request_counts_fail_without_a_server() {
    let out = render(vec![arg("url", "mock_url"), arg("config", "json_object")], false);
    assert_every_lookup_fails_when_unset(&out, 3);
}

#[test]
fn client_factory_tests_fail_without_a_server() {
    let out = render(Vec::new(), true);
    assert_every_lookup_fails_when_unset(&out, 2);
}
