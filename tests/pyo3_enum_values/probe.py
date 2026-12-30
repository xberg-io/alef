# ruff: noqa: S101, F821, PT018, INP001, D103 ~keep The Rust harness injects `_sample` into this probe's globals.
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
    "returns_slice",
    "returns_char",
    "takes_char",
    "takes_borrowed_words",
    "returns_words",
    "returns_borrowed_vec",
    "returns_box",
    "takes_mutable",
    "dangerous",
    "takes_py",
    "boxed_receiver",
]
assert [name for name in unbound if hasattr(shapes, name)] == []

assert _sample.make_hidden(1) == _sample.make_hidden(1)
assert _sample.make_gated(1) != _sample.make_gated(1)
assert not hasattr(_sample.GatedEnum.OFF, "extra")
assert _sample.GatedEnum.level(level=1) != _sample.GatedEnum.level(level=1)
