use super::render_assertion;
use super::tests::{empty_resolver, make_assertion};

/// A stream count field is already a number, so a count assertion must not count it again.
#[test]
fn a_stream_count_field_is_not_counted_twice() {
    for field in ["stream.event_count_min", "chunks.length", "stream.items.length"] {
        for (assertion_type, expected) in [
            (
                "count_min",
                "    assert!(chunks.len() >= 2 as usize, \"expected >= 2 chunks\");\n",
            ),
            (
                "count_equals",
                "    assert_eq!(chunks.len(), 2 as usize, \"expected exactly 2 chunks\");\n",
            ),
        ] {
            let resolver = empty_resolver();
            let assertion = make_assertion(assertion_type, Some(field), Some(serde_json::json!(2)));
            let mut out = String::new();
            render_assertion(
                &mut out,
                &assertion,
                "result",
                "my_mod",
                "dep",
                false,
                &[],
                &resolver,
                false,
                false,
                false,
                false,
                true,
                None,
            );
            assert_eq!(out, expected);
        }
    }
}
