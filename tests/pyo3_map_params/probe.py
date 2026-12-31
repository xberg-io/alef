# ruff: noqa: S101, INP001, D103, F821, PT017 ~keep A test probe asserts.
import asyncio

import sample

retries = {"a": sample.Retry(attempts=2), "b": sample.Retry(attempts=3)}
assert sample.count(retries) == 5
assert sample.count_ordered(retries) == 5
assert sample.count_borrowed(retries) == 5
assert sample.count_optional(retries) == 5
assert sample.count_optional() == 0
assert sample.count_slow({"a": sample.Mode.SLOW, "b": "fast"}) == 1


async def main() -> None:
    assert await sample.count_later(retries) == 5


asyncio.run(main())

assert sample.count_after(retries=retries) == 5
# A required parameter after an optional one must not arrive as an empty map.
try:
    _sample.count_after()
except BaseException as error:  # ~keep A Rust panic is not an Exception.
    assert "'retries' is required" in str(error), error
else:
    raise AssertionError("an omitted required map was accepted")

counts = {"a": 2, "b": 3}
assert sample.tally(counts=counts) == 5
assert sample.tally_ordered(counts=counts) == 5
assert sample.tally_owned(counts=counts) == 5
assert sample.tally_maybe(counts) == 5
assert sample.tally_maybe() == 0
assert sample.tally_beside(counts=counts, retry=sample.Retry(attempts=1)) == 6
for omitted in (_sample.tally, _sample.tally_ordered, _sample.tally_owned):
    try:
        omitted()
    except BaseException as error:  # ~keep A Rust panic is not an Exception.
        assert "'counts' is required" in str(error), error
    else:
        raise AssertionError("an omitted required map was accepted")

assert sample.tally_hashed(counts) == 5
assert sample.tally_hashed_owned(counts) == 5
assert sample.tally_hashed_maybe(counts) == 5
assert sample.tally_hashed_maybe() == 0
assert sample.tally_hashed_after(counts=counts) == 5
assert sample.tally_interned(counts) == 5
assert sample.count_hashed(retries) == 5
assert sample.count_interned(retries) == 5
