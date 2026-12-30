# ruff: noqa: S101, INP001, D103 ~keep A test probe asserts.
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
