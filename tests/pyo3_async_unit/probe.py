# ruff: noqa: S101, F821, INP001, D103 ~keep The Rust harness injects `_sample` into this probe's globals.
import asyncio


async def main() -> None:
    job = _sample.Job(count=1)
    client = _sample.Client.new()
    calls = {
        "Job.warm": _sample.Job.warm,
        "Job.probe": _sample.Job.probe,
        "Client.run": client.run,
        "Client.check": client.check,
        "Client.warm": _sample.Client.warm,
        "Client.probe": _sample.Client.probe,
        "run_all": _sample.run_all,
        "check_all": lambda: _sample.check_all(job),
        "run_named": lambda: _sample.run_named(["a"]),
        "check_named": lambda: _sample.check_named(["a"]),
        "check_borrowed": lambda: _sample.check_borrowed(job),
    }
    results = {name: await call() for name, call in calls.items()}
    assert all(result is None for result in results.values()), results


asyncio.run(main())
