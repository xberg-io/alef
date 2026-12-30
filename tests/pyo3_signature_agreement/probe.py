# ruff: noqa: S101, F821, INP001, D103 ~keep The Rust harness injects `_sample`, `stubs` and `facade` here.
import ast
import inspect

ast.parse(facade)


def stub_params(node):
    args = node.args.args
    first_default = len(args) - len(node.args.defaults)
    return [(arg.arg, index >= first_default) for index, arg in enumerate(args) if arg.arg != "self"]


def runtime_params(function):
    parameters = inspect.signature(function).parameters.values()
    return [(p.name, p.default is not p.empty) for p in parameters if p.name != "self"]


checked = 0
for node in ast.parse(stubs).body:
    if isinstance(node, ast.FunctionDef):
        assert stub_params(node) == runtime_params(getattr(_sample, node.name)), node.name
        checked += 1
    elif isinstance(node, ast.ClassDef) and node.name in ("Calc", "Mode"):
        for member in node.body:
            decorators = [ast.unparse(d) for d in getattr(member, "decorator_list", [])]
            if not isinstance(member, ast.FunctionDef) or member.name.startswith("__") or "property" in decorators:
                continue
            function = getattr(getattr(_sample, node.name), member.name)
            assert stub_params(member) == runtime_params(function), (node.name, member.name)
            checked += 1
assert checked == 9, checked

calc = _sample.make_calc(base=0)
assert calc.add(5, 1) == 6
assert calc.add(b=1) == 101
assert calc.add(b=1, a=2) == 3
assert calc.keywords(from_=1, class_=2, lambda_=3) == 6
assert _sample.Calc.of(from_=4) == 4
assert _sample.Mode.range(from_=1, to=2).keywords(from_=3) == 3
assert _sample.shift(from_=1, class_=2) == 3
