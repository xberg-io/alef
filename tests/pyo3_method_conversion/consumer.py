# ruff: noqa: D103, INP001 ~keep A consumer of the generated package, type-checked by the Rust harness.
from sample import Config, Engine, Report, engine


def consume() -> list[Report]:
    built = Engine.with_config(Config(label="w"))
    configuration: Config = built.configuration()
    first: Report = built.process("src", configuration)
    second: Report | None = engine().maybe(Config())
    return [first, *built.batch([configuration]), *([second] if second else [])]


async def consume_async() -> Report:
    return await engine().run(Config())
