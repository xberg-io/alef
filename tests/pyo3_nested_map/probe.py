# ruff: noqa: S101, INP001 ~keep A test probe asserts.
import sample

assert sample.total(sample.Options()) == 0

one = sample.Retry(attempts=1)
options = sample.Options(
    retries={"a": one},
    optional={"b": sample.Retry(attempts=2)},
    grouped={"c": [sample.Retry(attempts=3)]},
    modes={"e": sample.Mode.SLOW},
)
assert sample.total(options) == 10321, sample.total(options)

# The converted object is cached, so an edit inside a map must be seen.
options.retries["a"] = sample.Retry(attempts=5)
assert sample.total(options) == 10325, sample.total(options)

assert sample.total(sample.Options(modes={"e": "slow"})) == 10000

seeded = sample.Options(seeded={"f": sample.Retry(attempts=2)}, seeded_modes={"g": "fast"})
assert sample.total(seeded) == 1_200_000, sample.total(seeded)
