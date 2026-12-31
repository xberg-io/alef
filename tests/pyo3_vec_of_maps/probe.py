# ruff: noqa: S101, INP001 ~keep A test probe asserts.
import sample

options = sample.Options(
    listed=[{"a": sample.Retry(attempts=1)}],
    optional=[{"b": sample.Retry(attempts=2)}],
)
assert sample.total(options) == 21, sample.total(options)
assert sample.total(sample.Options()) == 0

made = sample.make()
assert made.rows[0]["a"].attempts == 3
assert made.extra is not None
assert made.extra[0]["a"].attempts == 3
assert sample.total(sample.Options(listed=made.rows)) == 3
