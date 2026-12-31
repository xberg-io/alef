# ruff: noqa: S101, F821, PT018, INP001, D103 ~keep The Rust harness injects `_sample` into this probe's globals.
import asyncio
import sys

cpu = _sample.Backend.CPU
cuda = _sample.Backend.cuda(threads=256)
assert _sample.is_cpu(cpu)
assert not _sample.is_cpu(cuda)

assert cpu.threads() == 1
assert cuda.threads() == 256
assert cpu.label() is None
assert cuda.label() == "cuda"
assert cuda.scaled(2).threads() == 512
assert cuda.into_threads() == 256
assert _sample.Backend.fastest().threads() == 64

message_revision = _sample.Revision(42)
assert _sample.Message.from_text(message_revision).value() == 42
assert _sample.Message.from_image(message_revision).value() == 42

a, b, c = _sample.Revision(1), _sample.Revision(1), _sample.Revision(2)
assert a == b and not (a != b)
assert a != c and a < c and a <= b < c and c > b and c >= a
assert sorted([c, a, b]) == [a, b, c]
assert a != 1


def raises_type_error(action):
    try:
        action()
    except TypeError:
        return True
    return False


assert raises_type_error(lambda: hash(a))
assert raises_type_error(lambda: a < 1)

assert _sample.make_version(1, 1) < _sample.make_version(1, 2) < _sample.make_version(1, None)

assert _sample.make_key(7) == _sample.make_key(7)
assert hash(_sample.make_key(7)) == hash(_sample.make_key(7))
assert raises_type_error(lambda: _sample.make_key(1) < _sample.make_key(2))

assert cpu == _sample.Backend.CPU and cpu < cuda
assert raises_type_error(lambda: hash(cpu))

plain = _sample.make_plain(1)
assert plain != _sample.make_plain(1) and hash(plain) == hash(plain)
assert _sample.Message.from_text(a) != _sample.Message.from_text(a)

stdin = _sample.Source.STDIN
path = _sample.Source.path(name="x")
assert stdin.describe("in:") == "in:-" and path.parts() == ["x"]
assert stdin == _sample.Source.STDIN and stdin != path

assert _sample.make_token(1) == _sample.make_token(1) < _sample.make_token(2)
assert len({_sample.make_token(3), _sample.make_token(3)}) == 1

assert _sample.make_release(1, 0.5) == _sample.make_release(1, 0.5)
assert _sample.make_release(1, 0.5) != _sample.make_release(1, 0.6)
nan = float("nan")
assert _sample.make_release(1, nan) != _sample.make_release(1, nan)

assert _sample.make_partial(1) != _sample.make_partial(1)

shapes = _sample.Shapes.sized(size=1)
assert shapes.takes_scalars(True, 2, 0.5, 3) == 6.5
assert shapes.takes_text("a", "b") == "ab"
assert shapes.takes_options(1, "b", None) == 2
assert shapes.takes_lists([1], ["a", "b"]) == 3
assert shapes.returns_static() == "static"
assert shapes.returns_slice() == [] and shapes.returns_words() == []
assert shapes.returns_borrowed_vec() is None
assert shapes.returns_char() == "a" and shapes.takes_char("x") is None
assert shapes.takes_slice([1, 2]) == 2
assert shapes.takes_byte_slice(bytes([1])) == 1
assert shapes.returns_borrowed().value() == 11
assert shapes.returns_cow() == "cow"
assert shapes.returns_numbers() == [1]
assert bytes(shapes.returns_bytes()) == bytes([2])
assert shapes.returns_option() == 3
assert shapes.returns_result(False) == 4
assert shapes.returns_record().value() == 5
assert [r.value() for r in shapes.returns_records()] == [6]
unbound = [
    "takes_borrowed_words",
    "returns_box",
    "takes_mutable",
    "dangerous",
    "takes_py",
    "boxed_receiver",
]
assert [name for name in unbound if hasattr(shapes, name)] == []

assert _sample.make_hidden(1) == _sample.make_hidden(1)
assert (_sample.make_gated(1) == _sample.make_gated(1)) is EXTRA
assert _sample.make_gated(1) != _sample.make_gated(2)
assert hasattr(_sample.GatedEnum.OFF, "extra") is EXTRA
assert (_sample.GatedEnum.level(level=1) == _sample.GatedEnum.level(level=2)) is EXTRA
assert _sample.Tier.FREE == _sample.Tier.FREE and _sample.Tier.FREE != _sample.Tier.PAID
assert _sample.Tier.PAID == 1 and hash(_sample.Tier.PAID) == 1
assert raises_type_error(lambda: _sample.Tier.FREE < _sample.Tier.PAID) is not EXTRA

high, low, minimum = _sample.Level.HIGH, _sample.Level.LOW, _sample.Level.MINIMUM
assert low == minimum and not (low != minimum) and high != low
assert hash(low) == hash(minimum) and len({low, minimum, high}) == 2
assert low < high and high > minimum and low <= minimum and minimum >= low
assert not (low < minimum)
assert high == 0 and high != 1 and low == 1
assert raises_type_error(lambda: low < 1)
assert high.weight() == 20 and low.weight() == 10
raised = low.raise_()
assert raised == high and low.weight() == 10
assert _sample.Level.lowest() == low

busy = _sample.Job.busy(count=2)
assert busy.count() == 2
assert busy.add(3).count() == 5 and busy.count() == 2
assert busy.try_add(1).count() == 3
try:
    busy.try_add(0)
    raise AssertionError("expected an error")
except Exception as error:
    message = str(error)
assert "nothing to add" in message
assert busy.with_revision(_sample.Revision(40)) == 42
assert busy.with_revisions([_sample.Revision(1), _sample.Revision(2)]) == 3
assert busy.with_optional_revision() == 0
assert busy.with_optional_revision(_sample.Revision(9)) == 9
assert busy.with_level(high) == 20
assert busy.with_job(_sample.Job.busy(count=5)) == 7
assert busy.with_token(_sample.make_token(8)) == 8
assert busy.with_map({"b": 2, "a": 1}) == "a=1;b=2;"
assert busy.with_hash_map({"b": 2, "a": 1}) == 3
assert busy.with_path("a/b") == "a/b"
assert busy.with_path_buf() is False and busy.with_path_buf("x") is True
assert busy.with_json('{"name": 1}') == "1"
try:
    busy.with_json("not json")
    raise AssertionError("expected an error")
except ValueError:
    pass
assert busy.with_char("a") == "A"
assert raises_type_error(lambda: busy.with_map({"a": "b"}))
assert busy.after_optional(None, 4) == 4
assert raises_type_error(lambda: busy.after_optional(1))
assert list(busy.as_map().items()) == [("a", 2), ("b", 2)]
assert busy.as_path() == "jobs"
assert busy.as_json() == '{"count":2}'
assert busy.level() == low
assert busy.opt_slice() == 0 and busy.opt_slice([1], ["a", "b"]) == 3
assert busy.opt_vec() == 0 and busy.opt_vec([1, 2]) == 2
assert busy.borrowed_structs([_sample.Revision(1)], _sample.Revision(2)) == 3
assert busy.borrowed_level(high, low) == 30
assert busy.borrowed_optionals() == 0
assert busy.borrowed_optionals("p", "1", {"a": 1}, _sample.Job.busy(count=4)) == 7
assert busy.letters(["a"], ["b"], "c") == "abc"
assert busy.maybe_map() == {1: "a"} and busy.borrowed_map() == {1: 2}
assert busy.maybe_path(False) is None
assert [r.value() for r in busy.revisions()] == [2]
assert _sample.Job.static_path() == "s"


async def run_async():
    assert await busy.path_later("n") == "n"
    assert await busy.json_later() == "1"
    assert await busy.unit_later(_sample.Revision(1)) is None
    assert await high.later() == 2
    assert await busy.count_later(1) == 3
    assert (await busy.checked_later(False)).count() == 2
    try:
        await busy.checked_later(True)
        raise AssertionError("expected an error")
    except Exception as error:
        message = str(error)
    assert "failed later" in message
    assert (await busy.add_later(5)).count() == 7 and busy.count() == 2
    assert (await _sample.Job.spawn(6)).count() == 6


asyncio.run(run_async())

minor, major = _sample.Priority.MINOR, _sample.Priority.MAJOR
assert minor < major and major >= minor and minor == _sample.Priority.MINOR and minor == 0
assert {minor: 1}[0] == 1
assert int(major) == 1

sys.modules["sample._sample"] = _sample
sys.path.insert(0, "__PUBLIC__")
import sample  # noqa: E402

assert sample.Level is _sample.Level and sample.Job is _sample.Job

one, same, two = sample.Limit(size=1), sample.Limit(size=1), sample.Limit(size=2)
assert sample.Limit is not _sample.Limit
assert one == same and one != two and one != 1
assert one < two and one <= same and two > one and two >= two
assert sorted([two, one]) == [one, two]
assert hash(one) == hash(same) and len({one, same, two}) == 2
assert raises_type_error(lambda: one < 1)

narrow, relabelled = sample.Window(size=1, label="a"), sample.Window(size=1, label="b")
assert narrow == relabelled and hash(narrow) == hash(relabelled)
assert narrow != sample.Window(size=2, label="a")

assert busy.with_limit(sample.Limit(size=3)) == 5
assert busy.limit().__class__ is sample.Limit and busy.limit() == two

backends = sample.Backend.cuda(threads=4)
assert backends.threads() == 4

assert busy.borrowed_token() == 0 and busy.borrowed_token(_sample.make_token(4)) == 4
ticket = _sample.Ticket.from_open(_sample.Revision(6))
assert busy.borrowed_ticket() == 0 and busy.borrowed_ticket(ticket) == 6
badges = [_sample.make_badge(2), _sample.make_badge(3)]
assert busy.borrowed_badges(badges) == 5
assert busy.optional_badges() == 0 and busy.optional_badges(badges) == 2
assert not hasattr(busy, "token_slice") and not hasattr(busy, "ticket_slice")

failed = []


def check(name, holds):
    try:
        if not holds():
            failed.append(name)
    except Exception as error:
        failed.append(f"{name}: {error!r}")


# The native constructor rejects these, which comparing the dataclasses must not surface.
bad, also_bad = sample.Limit(size=-1), sample.Limit(size=-1)
check("rejected eq", lambda: bad == also_bad and bad != sample.Limit(size=-2) and bad != one and one != bad)
check("rejected hash", lambda: hash(bad) == hash(also_bad) and len({bad, also_bad, one}) == 2)
check("rejected order", lambda: raises_type_error(lambda: bad < one) and raises_type_error(lambda: one < bad))

unset, preset = sample.Retry(attempts=None), sample.Retry(attempts=3)
check("map default", lambda: sample.Policy(rules={"a": unset}) != sample.Policy(rules={"a": preset}))

check("minimum int", lambda: minimum == 1 and minimum != 2 and hash(minimum) == hash(1))
check(
    "int hash",
    lambda: all(hash(v) == hash(i) for v in (high, low, minimum) for i in range(3) if v == i),
)
assert failed == [], failed
