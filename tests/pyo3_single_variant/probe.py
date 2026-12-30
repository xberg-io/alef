# ruff: noqa: S101, F821, INP001 ~keep The Rust harness injects `_sample` into this probe's globals.
assert _sample.named().at.line == 1
assert _sample.tagged().at.line == 2
assert _sample.untagged().text == "b"
assert _sample.untagged_pair().pair == [3, 4]
assert _sample.fields().span_payload == {"start": 5}
assert _sample.open().at.line == 6
assert _sample.gated().at.line == 7
