# ruff: noqa: S101, INP001, F821 ~keep The Rust harness injects `_sample` into this probe's globals.
import sample

retry = sample.Retry(attempts=1)
built = sample.Options(
    retry=retry,
    policy=sample.Policy(retry=retry),
    maybe=retry,
    listed=[retry],
    named={"a": retry},
)
assert sample.total(built) == 11111, sample.total(built)

# The native classes are still accepted, alone and beside the public ones.
native = _sample.Retry(attempts=2)
mixed = sample.Options(retry=native, listed=[native, retry], named={"a": native})
assert sample.total(mixed) == 23002, sample.total(mixed)
assert sample.total(sample.Options(maybe=None)) == 0

try:
    sample.Options(retry=object())
except TypeError:
    pass
else:
    raise AssertionError("an unrelated object was accepted as a Retry")
