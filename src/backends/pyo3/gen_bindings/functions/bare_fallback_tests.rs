//! Regression coverage for the None-fallback bare-constructor defect: `default_types` (the map
//! `emit_function_wrappers` consults to decide which params get a facade `= None` convenience
//! default) is wider than "has a usable no-argument constructor" -- it is unioned with
//! `options_dataclass_types`, so a type reachable only as a *required* nested field (no core
//! `Default` impl of its own, e.g. `ChunkPlan { seed: RunConfig }` below) is still a member. The
//! pre-fix emitter granted every `default_types` param a facade `= None` and synthesized the
//! fallback as a bare `_rust.{Type}()` call, which raises `TypeError: missing N required
//! positional arguments` for a type whose fields are all required -- exactly the shape reported
//! against the real `ChunkClassificationConfig`. Every assertion here fails against the pre-fix
//! code.

use std::collections::HashMap;

use super::gen_api_py;
use crate::backends::pyo3::gen_bindings::types::gen_options_py;
use crate::core::config::DtoConfig;
use crate::core::ir::{ApiSurface, FieldDef, FunctionDef, ParamDef, TypeDef, TypeRef};

const MODULE_NAME: &str = "_internal_bindings";
const PACKAGE_NAME: &str = "sample_pkg";

/// `RunConfig`: has a core `Default` impl -- the one case a bare `_rust.RunConfig()` fallback is
/// actually safe to synthesize.
const RUN_CONFIG: &str = "RunConfig";
/// `ChunkPlan`: no core `Default` impl of its own (its `seed` field is required, mirroring
/// `ChunkClassificationConfig`'s required `definitions`/`llm`/`batch_size`/`max_concurrency`),
/// but joins `default_types` anyway through the `options_dataclass_types` closure because `seed`
/// points at the already-`has_default` `RunConfig`.
const CHUNK_PLAN: &str = "ChunkPlan";

fn api_surface() -> ApiSurface {
    let run_config = TypeDef {
        name: RUN_CONFIG.to_owned(),
        rust_path: format!("sample_core::{RUN_CONFIG}"),
        has_default: true,
        fields: vec![FieldDef {
            name: "label".to_owned(),
            ty: TypeRef::String,
            ..FieldDef::default()
        }],
        ..TypeDef::default()
    };
    let chunk_plan = TypeDef {
        name: CHUNK_PLAN.to_owned(),
        rust_path: format!("sample_core::{CHUNK_PLAN}"),
        has_default: false,
        fields: vec![FieldDef {
            name: "seed".to_owned(),
            ty: TypeRef::Named(RUN_CONFIG.to_owned()),
            optional: false,
            ..FieldDef::default()
        }],
        ..TypeDef::default()
    };

    // Two single-param functions, each the ONLY param of its own function, so Python's
    // no-default-after-default rule (`python_signature_params`' suffix-defaulting) cannot make
    // one function's outcome depend on the other's -- `configure` proves the `RunConfig` (real
    // `has_default`) case is untouched, `plan_chunks` proves the `ChunkPlan` (closure-only) case
    // is fixed, independently of each other.
    let configure = FunctionDef {
        name: "configure".to_owned(),
        rust_path: "sample_core::configure".to_owned(),
        params: vec![ParamDef {
            name: "config".to_owned(),
            ty: TypeRef::Named(RUN_CONFIG.to_owned()),
            optional: false,
            ..ParamDef::default()
        }],
        return_type: TypeRef::Unit,
        ..FunctionDef::default()
    };
    let plan_chunks = FunctionDef {
        name: "plan_chunks".to_owned(),
        rust_path: "sample_core::plan_chunks".to_owned(),
        params: vec![ParamDef {
            name: "plan".to_owned(),
            ty: TypeRef::Named(CHUNK_PLAN.to_owned()),
            optional: false,
            ..ParamDef::default()
        }],
        return_type: TypeRef::Unit,
        ..FunctionDef::default()
    };

    ApiSurface {
        types: vec![run_config, chunk_plan],
        functions: vec![configure, plan_chunks],
        ..ApiSurface::default()
    }
}

fn render(api: &ApiSurface) -> String {
    gen_api_py(
        api,
        MODULE_NAME,
        PACKAGE_NAME,
        &[],
        &DtoConfig::default(),
        &HashMap::new(),
        &std::collections::BTreeMap::new(),
        &[],
        &[],
        &ahash::AHashSet::new(),
        &crate::core::config::ResolvedCrateConfig::default(),
    )
}

/// A required field with no `Default` of its own (`ChunkPlan`) must NOT be granted a facade
/// `= None` default: the only fallback the facade could synthesize, `_rust.ChunkPlan()`, would
/// raise `TypeError` the instant a caller actually relies on the default.
#[test]
fn closure_only_param_is_not_granted_a_facade_default() {
    let api_py = render(&api_surface());
    assert!(
        api_py.contains("def plan_chunks(plan: ChunkPlan)"),
        "a `ChunkPlan` param must render as required (no `| None = None`), matching the native \
         constructor's real required fields:\n{api_py}"
    );
}

/// No bare `_rust.ChunkPlan()` fallback -- ternary or `if x is None:` guard -- may appear
/// anywhere in the generated facade: every variant fabricates an instance the native
/// constructor's required `seed` field would reject.
#[test]
fn closure_only_param_never_calls_the_bare_native_constructor() {
    let api_py = render(&api_surface());
    assert!(
        !api_py.contains("_rust.ChunkPlan()"),
        "no code path may call the bare, argument-less native constructor for a type with \
         required fields:\n{api_py}"
    );
}

/// The conversion still runs unconditionally -- `plan` is required, so there is nothing to
/// guard against `None` for.
#[test]
fn closure_only_param_converts_unconditionally() {
    let api_py = render(&api_surface());
    assert!(
        api_py.contains("_rust_plan = _to_rust_chunk_plan(plan)\n"),
        "the required param must convert straight through with no ternary/None-guard:\n{api_py}"
    );
}

/// CONTROL: a type that genuinely has an all-defaults (`has_default`) constructor must keep the
/// exact pre-fix behaviour -- a facade `= None` default backed by a real bare-constructor
/// fallback. This is the case the emitter's fallback mechanism exists for.
#[test]
fn has_default_param_keeps_its_facade_default_and_bare_fallback() {
    let api_py = render(&api_surface());
    assert!(
        api_py.contains("def configure(config: RunConfig | None = None)"),
        "a `has_default` param must keep its facade `= None` convenience default:\n{api_py}"
    );
    assert!(
        api_py.contains("_rust_config = _to_rust_run_config(config) if config is not None else _rust.RunConfig()"),
        "a `has_default` param must keep the bare-constructor fallback -- it is safe here \
         because `RunConfig` has no required fields:\n{api_py}"
    );
}

/// #1052: the facade rebuilt the whole native config tree from the dataclass on every call (and
/// every batch input), and pyo3 then cloned the pyclass at the boundary. The converter now reuses
/// the native object cached in the generated module's private identity map: a second conversion
/// of the same options object is a type check plus a return, not a new `_rust.RunConfig(...)`
/// graph. Nothing is written on the frozen dataclass, so its wire contract is untouched.
#[test]
fn config_converter_reuses_the_module_level_native_cache() {
    let api_py = render(&api_surface());
    assert!(
        !api_py.contains("getattr(value, \"_alef_native_cache\""),
        "the converter must not look for an instance-attribute cache:\n{api_py}"
    );
    assert!(
        api_py.contains("_ALEF_NATIVE_CACHE: dict[int, tuple[Any, object, Any]] = {}\n"),
        "the generated module must declare the private identity cache:\n{api_py}"
    );
    assert!(
        api_py.contains("_ALEF_NATIVE_CACHE.get(id(value))"),
        "the converter must look the value up by identity:\n{api_py}"
    );
    assert!(
        api_py.contains("_alef_cached[0]() is value"),
        "a dead or recycled id must be rejected by the weakref identity check:\n{api_py}"
    );
    assert!(
        api_py.contains("isinstance(_alef_cached[1], _rust.RunConfig)"),
        "a cached object of the wrong native type must be rebuilt:\n{api_py}"
    );
    assert!(
        api_py.contains("_ALEF_NATIVE_CACHE[id(value)] = (weakref.ref(value), _alef_native, _alef_fingerprint)"),
        "the built object must be stored under the value's id with a weakref and fingerprint:\n{api_py}"
    );
    assert!(
        api_py.contains("_alef_cached[2] == _alef_fingerprint"),
        "the cache must be rejected when a mutable nested value changes:\n{api_py}"
    );
    assert!(
        api_py.contains(
            "def _alef_cache_fingerprint(value: Any, _path: frozenset[int] = _alef_builtins.frozenset()) -> Any:"
        ),
        "the module must define a recursive mutable-container fingerprint:\n{api_py}"
    );
    assert!(
        api_py.contains("return (\"cycle\", _alef_builtins.id(value))"),
        "the fingerprint must guard against cyclic containers:\n{api_py}"
    );
    assert!(
        api_py.contains("return _AlefIdentity(value)"),
        "a non-scalar leaf must be matched by identity while being held:\n{api_py}"
    );
    assert!(
        api_py.contains("for name in fields or ()))"),
        "iterating the dataclass fields must not be a mypy union-attr error:\n{api_py}"
    );
    assert!(
        api_py.contains("import weakref\n"),
        "the generated module must import weakref:\n{api_py}"
    );
    assert!(
        api_py.contains("    return _alef_native\n"),
        "the converter must return the same object it cached:\n{api_py}"
    );
}

/// The module-level cache must not change the generated `@dataclass` contract. Build the emitted
/// dataclass, convert it twice (proving a real cache hit), and check `asdict()`/`replace()` stay
/// clean. A different instance must miss. Runs only on the package floor (Python 3.11, where
/// `weakref_slot=True` exists); the interpreter is resolved loudly so the check never passes by
/// examining nothing.
#[test]
fn module_level_cache_keeps_the_dataclass_contract_and_hits_on_reuse() {
    let api = api_surface();
    let options_py = gen_options_py(
        &api,
        "test_lib",
        MODULE_NAME,
        &DtoConfig::default(),
        &[],
        false,
        &[],
        &[],
        false,
    );
    let api_py = render(&api);

    let python = crate::backends::pyo3::gen_bindings::probe_python();
    let version_gate = std::process::Command::new(&python)
        .args(["-c", "import sys; sys.exit(0 if sys.version_info >= (3, 11) else 1)"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap_or_else(|error| panic!("the native-cache probe requires a working `{python}`: {error}"));
    assert!(
        version_gate.success(),
        "the native-cache probe requires Python 3.11 or newer (ADR 0012's package floor); `{python}` failed the version gate"
    );

    let directory = tempfile::tempdir().expect("temporary Python package");
    let package = directory.path().join(PACKAGE_NAME);
    std::fs::create_dir_all(&package).expect("temporary package directory");
    std::fs::write(package.join("__init__.py"), "").expect("package marker");
    std::fs::write(
        package.join(format!("{MODULE_NAME}.py")),
        "class RunConfig:\n    def __init__(self, label=None):\n        self.label = label\n\nclass ChunkPlan:\n    def __init__(self, seed=None):\n        self.seed = seed\n\ndef configure(config):\n    return config\n\ndef plan_chunks(plan):\n    return plan\n",
    )
    .expect("native stub module");
    std::fs::write(package.join("options.py"), options_py).expect("generated options module");
    std::fs::write(package.join("api.py"), api_py).expect("generated facade module");

    let probe = r#"
import dataclasses

from sample_pkg import api
from sample_pkg._internal_bindings import RunConfig as NativeRunConfig
from sample_pkg.options import RunConfig

instance = RunConfig(label="first")
assert {field.name for field in dataclasses.fields(instance)} == {"label"}

first = api._to_rust_run_config(instance)
assert isinstance(first, NativeRunConfig)
assert api._to_rust_run_config(instance) is first, "a second conversion must reuse the cached native object"

other = RunConfig(label="first")
assert api._to_rust_run_config(other) is not first, "a different instance must not hit the same cache entry"

replaced = dataclasses.replace(instance, label="second")
assert id(replaced) not in api._ALEF_NATIVE_CACHE, "replace() must not carry a cache entry"
assert api._to_rust_run_config(replaced) is not first

# The cache lives in the module, not on the dataclass: asdict() still succeeds after a native
# object has been cached for this exact instance, and it exposes only the declared wire fields.
data = dataclasses.asdict(instance)
assert set(data) == {"label"}, data
assert data == {"label": "first"}, data
"#;
    let output = std::process::Command::new(&python)
        .arg("-c")
        .arg(probe)
        .current_dir(directory.path())
        .env("PYTHONPATH", directory.path())
        .output()
        .expect("Python native-cache probe must start");

    assert!(
        output.status.success(),
        "generated Python native-cache probe failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// The native `bytes` field extracts only `bytes`/`bytearray`, while the dataclass accepts any
/// buffer or int sequence; the converter must coerce a list into `bytes` before building the
/// native object through a helper that rejects bare ints (whose `bytes(n)` would allocate).
#[test]
fn converter_coerces_non_bytes_buffers_for_bytes_fields() {
    let payload = TypeDef {
        name: "Payload".to_owned(),
        rust_path: "sample_core::Payload".to_owned(),
        has_default: true,
        fields: vec![
            FieldDef {
                name: "data".to_owned(),
                ty: TypeRef::Bytes,
                ..FieldDef::default()
            },
            FieldDef {
                name: "extra".to_owned(),
                ty: TypeRef::Bytes,
                optional: true,
                ..FieldDef::default()
            },
        ],
        ..TypeDef::default()
    };
    let submit = FunctionDef {
        name: "submit".to_owned(),
        rust_path: "sample_core::submit".to_owned(),
        params: vec![ParamDef {
            name: "payload".to_owned(),
            ty: TypeRef::Named("Payload".to_owned()),
            ..ParamDef::default()
        }],
        return_type: TypeRef::Unit,
        ..FunctionDef::default()
    };
    let api_py = render(&ApiSurface {
        types: vec![payload],
        functions: vec![submit],
        ..ApiSurface::default()
    });
    assert!(
        api_py.contains("def _alef_to_bytes(value: Any) -> bytes | bytearray:"),
        "the generated module must define the bytes coercion helper:\n{api_py}"
    );
    assert!(
        api_py.contains("data=(_alef_to_bytes(value.data))"),
        "a required bytes field must be coerced through the helper:\n{api_py}"
    );
    assert!(
        api_py.contains("extra=(None if value.extra is None else _alef_to_bytes(value.extra))"),
        "an optional bytes field must pass None through and coerce the rest:\n{api_py}"
    );
    let without_helper_calls = api_py
        .replace("_alef_to_bytes(value.data)", "")
        .replace("_alef_to_bytes(value.extra)", "");
    assert!(
        !without_helper_calls.contains("bytes(value.data)") && !without_helper_calls.contains("bytes(value.extra)"),
        "no bytes field may call bytes(...) without the int guard:\n{api_py}"
    );
}

/// #1119: a bare `int` (including `bool`) passed to a `bytes` field must raise `TypeError`
/// instead of reaching `bytes(n)` and allocating an `n`-byte zero-filled buffer. Lists of ints
/// and buffer objects keep converting.
#[test]
fn bytes_field_converter_rejects_int_and_accepts_lists_and_buffers() {
    let payload = TypeDef {
        name: "Payload".to_owned(),
        rust_path: "sample_core::Payload".to_owned(),
        has_default: true,
        fields: vec![
            FieldDef {
                name: "data".to_owned(),
                ty: TypeRef::Bytes,
                ..FieldDef::default()
            },
            FieldDef {
                name: "extra".to_owned(),
                ty: TypeRef::Bytes,
                optional: true,
                ..FieldDef::default()
            },
        ],
        ..TypeDef::default()
    };
    let submit = FunctionDef {
        name: "submit".to_owned(),
        rust_path: "sample_core::submit".to_owned(),
        params: vec![ParamDef {
            name: "payload".to_owned(),
            ty: TypeRef::Named("Payload".to_owned()),
            ..ParamDef::default()
        }],
        return_type: TypeRef::Unit,
        ..FunctionDef::default()
    };
    let api = ApiSurface {
        types: vec![payload],
        functions: vec![submit],
        ..ApiSurface::default()
    };
    let api_py = render(&api);

    let python = crate::backends::pyo3::gen_bindings::probe_python();
    let directory = tempfile::tempdir().expect("temporary Python package");
    let package = directory.path().join(PACKAGE_NAME);
    std::fs::create_dir_all(&package).expect("temporary package directory");
    std::fs::write(package.join("__init__.py"), "").expect("package marker");
    std::fs::write(
        package.join("options.py"),
        "from dataclasses import dataclass\n\n@dataclass(frozen=True)\nclass Payload:\n    data: bytes = b\"\"\n    extra: bytes | None = None\n",
    )
    .expect("options stub module");
    std::fs::write(package.join("api.py"), api_py).expect("generated facade module");
    std::fs::write(
        package.join(format!("{MODULE_NAME}.py")),
        "class Payload:\n    def __init__(self, data=None, extra=None):\n        self.data = data\n        self.extra = extra\n",
    )
    .expect("native stub module");

    let probe = r#"
from sample_pkg.api import _alef_to_bytes, _to_rust_payload
from sample_pkg.options import Payload

assert _alef_to_bytes(b"abc") == b"abc"
assert _alef_to_bytes(bytearray(b"ab")) == bytearray(b"ab")
assert _alef_to_bytes([1, 2, 3]) == b"\x01\x02\x03"
assert _alef_to_bytes(memoryview(b"\x04\x05")) == b"\x04\x05"

for bad in (1073741824, 0, 1, True, False):
    try:
        _alef_to_bytes(bad)
    except TypeError:
        pass
    else:
        raise AssertionError(f"{bad!r} must raise TypeError")

native = _to_rust_payload(Payload(data=[1, 2], extra=None))
assert native.data == b"\x01\x02", native.data
assert native.extra is None, native.extra

try:
    _to_rust_payload(Payload(data=1073741824, extra=None))
except TypeError:
    pass
else:
    raise AssertionError("an int bytes field must not allocate a zero-filled buffer")

native = _to_rust_payload(Payload(data=memoryview(bytearray(b"ab")), extra=memoryview(bytearray(b"c"))))
assert native.data == b"ab", native.data
assert native.extra == b"c", native.extra

# A public wrapper named like a builtin lives in the same module and must not be called.
def shadow(*args, **kwargs):
    raise AssertionError("fingerprinting called a module global instead of the builtin")

import sample_pkg.api as api
for name in ("hash", "getattr", "frozenset", "isinstance", "id", "type", "list", "tuple", "dict", "set", "bytes"):
    setattr(api, name, shadow)
fingerprint = api._alef_cache_fingerprint([{"a": {1}}, "b"])
assert fingerprint[0] == "seq", fingerprint

class EqualToAll:
    def __eq__(self, other):
        return True

first, second = EqualToAll(), EqualToAll()
assert api._alef_cache_fingerprint([first]) == api._alef_cache_fingerprint([first])
assert api._alef_cache_fingerprint([first]) != api._alef_cache_fingerprint([second])
"#;
    let output = std::process::Command::new(&python)
        .arg("-c")
        .arg(probe)
        .current_dir(directory.path())
        .env("PYTHONPATH", directory.path())
        .output()
        .expect("Python bytes-guard probe must start");

    assert!(
        output.status.success(),
        "generated Python bytes coercion rejected a valid input or accepted an int:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
