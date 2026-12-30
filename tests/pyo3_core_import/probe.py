# ruff: noqa: S101, F821, INP001 ~keep The Rust harness injects `_sample` into this probe's globals.
import sample

assert _sample.holder() == _sample.holder()
assert sample.Holder() == sample.Holder()
assert sample.Holder() != sample.Holder(mode=sample.Mode.OFF)
