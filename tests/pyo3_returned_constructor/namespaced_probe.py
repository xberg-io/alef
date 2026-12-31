# ruff: noqa: S101, INP001 ~keep A test probe asserts.
import vendor.sample

built = vendor.sample.Options(retry=vendor.sample.Retry(attempts=1))
assert built.retry.attempts == 1
