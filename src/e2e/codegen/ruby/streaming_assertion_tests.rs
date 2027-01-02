use super::*;

/// A stream count field is already a number, so a count assertion must not count it again.
#[test]
fn a_stream_count_field_is_not_counted_twice() {
    for (assertion_type, expected) in [
        ("count_min", "    expect(chunks.length).to be >= 2\n"),
        ("count_equals", "    expect(chunks.length).to eq(2)\n"),
    ] {
        let assertion = Assertion {
            assertion_type: assertion_type.to_string(),
            field: Some("chunks.length".to_string()),
            value: Some(serde_json::json!(2)),
            ..Default::default()
        };
        let mut out = String::new();
        emit_chat_stream_assertion(&mut out, &assertion, &E2eConfig::default(), None, true);
        assert_eq!(out, expected);
    }
}
