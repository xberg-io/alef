# ruff: noqa: D103, INP001, S101, F821 ~keep The Rust harness injects `package_root` into this probe's globals.
import asyncio
import sys

sys.path.insert(0, package_root)

import sample
from sample import Config, Engine, Report

built = Engine.new()
made = sample.engine()
assert type(made) is Engine
assert isinstance(built, Engine)

for subject in (built, made):
    report = subject.process("src", Config(label="a"))
    assert type(report) is Report, type(report)
    assert report.label == "src:a"

assert subject.process(source="kw", config=Config(label="k")).label == "kw:k"
assert subject.process("n", sys.modules["sample._sample"].Config(label="native")).label == "n:native"

configuration = made.configuration()
assert type(configuration) is Config, type(configuration)
assert configuration.label == "made"

with_config = Engine.with_config(Config(label="w"))
assert type(with_config) is Engine
assert with_config.name() == "w"

assert built.maybe(None) is None
assert built.maybe() is None
assert type(built.maybe(Config(label="m"))) is Report

batch = built.batch([Config(label="x"), Config(label="y")])
assert [type(item) for item in batch] == [Report, Report]
assert [item.label for item in batch] == ["x", "y"]


async def drive():
    return await built.run(Config(label="later"))


later = asyncio.run(drive())
assert type(later) is Report, type(later)
assert later.label == "later"
