# ruff: noqa: S101, F821, INP001, D103, PT017 ~keep The Rust harness injects `_sample` into this probe's globals.
import asyncio


async def main() -> None:
    job = _sample.Job(count=2)
    assert await job.total() == 2
    assert await job.add(1, "a") == "3:a"
    assert await job.add(1) == "3:"
    assert await job.greet("hi") == "hi 2"
    assert (await job.next()).count == 3
    assert await job.touch() is None
    assert await job.check(False) == 2
    try:
        await job.check(True)
        raise AssertionError("expected an error")
    except RuntimeError as error:
        assert "job failed" in str(error)
    assert (await job.bump(5)).count == 7
    assert (await job.try_bump(1)).count == 3
    assert job.count == 2
    try:
        await job.try_bump(0)
        raise AssertionError("expected an error")
    except RuntimeError as error:
        assert "job failed" in str(error)


asyncio.run(main())
