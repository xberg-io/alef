//! A generated C# test without a mock server address fails; it never calls a built-in address or a
//! relative URL (alef #1442 did the same for HTTP fixtures). ~keep

use crate::core::config::ResolvedCrateConfig;
use crate::e2e::config::{ArgMapping, CallOverride, E2eConfig};
use crate::e2e::field_access::FieldResolver;
use crate::e2e::fixture::{Assertion, Fixture};
use std::collections::HashMap;

fn arg(name: &str, arg_type: &str) -> ArgMapping {
    ArgMapping {
        name: name.to_string(),
        field: format!("input.{name}"),
        arg_type: arg_type.to_string(),
        optional: false,
        owned: false,
        element_type: None,
        go_type: None,
        vec_inner_is_ref: false,
        trait_name: None,
    }
}

fn fixture(input: serde_json::Value) -> Fixture {
    Fixture {
        id: "fetch_page".to_string(),
        input,
        mock_response: serde_json::from_value(serde_json::json!({"status": 200})).expect("mock response"),
        assertions: vec![Assertion {
            assertion_type: "equals".to_string(),
            field: Some("mock.requests.total".to_string()),
            value: Some(serde_json::json!(1)),
            ..Assertion::default()
        }],
        ..Fixture::default()
    }
}

fn render(fixture: &Fixture, args: Vec<ArgMapping>, client_factory: bool, streaming: bool) -> String {
    let mut e2e_config = E2eConfig::default();
    e2e_config.call.function = "fetch".to_string();
    e2e_config.call.args = args;
    if streaming {
        e2e_config.call.streaming = Some(crate::core::config::e2e::StreamingConfig::Enabled(true));
    }
    if client_factory {
        e2e_config.call.overrides.insert(
            "csharp".to_string(),
            CallOverride {
                client_factory: Some("create_client".to_string()),
                ..Default::default()
            },
        );
    }
    let adapters = vec![crate::core::config::AdapterConfig {
        name: "fetch".into(),
        pattern: crate::core::config::AdapterPattern::Streaming,
        core_path: "sample::Client::fetch".into(),
        params: Vec::new(),
        returns: None,
        error_type: None,
        owner_type: Some("Client".into()),
        item_type: Some("Page".into()),
        gil_release: false,
        trait_name: None,
        trait_method: None,
        detect_async: false,
        request_type: None,
        skip_languages: Vec::new(),
    }];
    let empty = std::collections::HashSet::new();
    let field_resolver = FieldResolver::new(&HashMap::new(), &empty, &empty, &empty, &empty);
    let config = ResolvedCrateConfig {
        name: "sample".to_string(),
        ..ResolvedCrateConfig::default()
    };
    let mut out = String::new();
    super::render_test_method(
        &mut out,
        &mut Vec::new(),
        fixture,
        "SampleClass",
        "Fetch",
        "SampleException",
        "result",
        &[],
        &field_resolver,
        false,
        true,
        &e2e_config,
        &HashMap::new(),
        &HashMap::new(),
        &HashMap::new(),
        if streaming { &adapters } else { &[] },
        &config,
        &[],
        &[],
        &[],
        &[],
    );
    out
}

fn assert_every_lookup_fails_when_unset(out: &str, lookups: usize) {
    let mut parts = out.split("GetEnvironmentVariable(\"MOCK_SERVER_URL\")");
    parts.next();
    let followers: Vec<&str> = parts.collect();
    assert!(followers.len() >= lookups, "expected {lookups} lookups:\n{out}");
    for follower in followers {
        assert!(
            follower.starts_with(" ?? throw new System.InvalidOperationException(\"MOCK_SERVER_URL is not set"),
            "a lookup does not fail when unset:\n{out}"
        );
    }
    assert!(!out.contains("localhost"), "{out}");
}

#[test]
fn mock_url_arguments_and_request_counts_fail_without_a_server() {
    let input = serde_json::json!({"url": "/page", "urls": ["/a"], "config": {"base_url": "$mock_url/v1"}});
    for extra in [None, Some("host_root")] {
        let mut fixture = fixture(input.clone());
        if extra.is_some() {
            fixture.input["mock_responses"] = serde_json::json!([{"path": "/robots.txt"}]);
        }
        let out = render(
            &fixture,
            vec![
                arg("url", "mock_url"),
                arg("urls", "mock_url_list"),
                arg("config", "json_object"),
            ],
            false,
            false,
        );
        assert_every_lookup_fails_when_unset(&out, 3);
    }
}

#[test]
fn client_factory_and_streaming_tests_fail_without_a_server() {
    for streaming in [false, true] {
        for api_key in [false, true] {
            for host_root in [false, true] {
                let mut fixture = fixture(serde_json::json!({}));
                if host_root {
                    fixture.input["mock_responses"] = serde_json::json!([{"path": "/robots.txt"}]);
                }
                if api_key {
                    fixture.env = serde_json::from_value(serde_json::json!({"api_key_var": "SAMPLE_API_KEY"}))
                        .expect("fixture env");
                }
                let out = render(&fixture, Vec::new(), true, streaming);
                assert_every_lookup_fails_when_unset(&out, 2);
            }
        }
    }
}
