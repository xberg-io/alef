//! Generated Python bindings that build and behave: data enums without serde (#1289) and typed
//! exceptions from methods (#1291), borrowed struct
//! arguments on signatures returning opaque types (#1290, #1293).

#[path = "support/python_native.rs"]
mod python_native;

use alef::backends::pyo3::Pyo3Backend;
use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::ApiSurface;
use alef::core::validation::validate_api_surface_for_resolved_languages;

const CORE_MANIFEST: &str = "[package]\nname='sample-core'\nversion='0.1.0'\nedition='2024'\n\
    [dependencies]\nserde={version='1',features=['derive']}\nthiserror='2'\n";

const BINDING_MANIFEST: &str = "[package]\nname='sample-py'\nversion='0.1.0'\nedition='2024'\n\
    [dependencies]\nsample-core={path='../sample-core'}\nserde={version='1',features=['derive']}\n\
    serde_json='1'\npyo3={version='0.29',features=['auto-initialize']}\n\
    pyo3-async-runtimes={version='0.29',features=['tokio-runtime']}\n\
    tokio={version='1',features=['full']}\n[workspace]\n";

/// Appended to the generated module: runs `probe.py` against it in an embedded interpreter.
const HARNESS: &str = r#"
#[cfg(test)]
mod generated_crate_tests {
    use super::*;
    #[test]
    fn probe() {
        Python::initialize();
        Python::attach(|py| {
            let module = PyModule::new(py, "_sample").unwrap();
            _sample(&module).unwrap();
            let globals = pyo3::types::PyDict::new(py);
            globals.set_item("native", module).unwrap();
            let script = std::ffi::CString::new(include_str!("probe.py")).unwrap();
            py.run(&script, Some(&globals), None).unwrap();
        });
    }
}
"#;

/// Generate the bindings for `core_source`, build them and run `probe` against the module.
/// `python` adds lines to the `[crates.python]` table.
fn run_probe(core_source: &str, python: &str, probe: &str) {
    Fixture::new(core_source, python).build_and_run(probe);
}

/// A core crate on disk, its extracted surface and the configuration that binds it.
struct Fixture {
    directory: tempfile::TempDir,
    api: ApiSurface,
    config: ResolvedCrateConfig,
}

impl Fixture {
    fn new(core_source: &str, python: &str) -> Self {
        let directory = tempfile::tempdir().expect("fixture directory");
        let core = directory.path().join("sample-core");
        std::fs::create_dir_all(core.join("src")).expect("core directory");
        std::fs::write(core.join("Cargo.toml"), CORE_MANIFEST).expect("core manifest");
        std::fs::write(core.join("src/lib.rs"), core_source).expect("core source");

        let raw: NewAlefConfig = toml::from_str(&format!(
            "[workspace]\nlanguages=['python']\n[[crates]]\nname='sample-core'\nsources=['src/lib.rs']\n\
             [crates.python]\nmodule_name='_sample'\n{python}"
        ))
        .expect("configuration");
        let config = raw.resolve().expect("resolved configuration").remove(0);
        let api = alef::extract::extractor::extract(&[&core.join("src/lib.rs")], "sample_core", "0.1.0", None)
            .expect("public extraction");
        Self { directory, api, config }
    }

    fn build_and_run(&self, probe: &str) {
        let Self { directory, api, config } = self;
        let binding = directory.path().join("sample-py");
        std::fs::create_dir_all(binding.join("src")).expect("binding directory");
        let report = validate_api_surface_for_resolved_languages(api, &Default::default(), Some(&[Language::Python]));
        assert!(!report.has_errors(), "{}", report.format_errors());
        let mut source = Pyo3Backend
            .generate_bindings(api, config)
            .expect("bindings")
            .into_iter()
            .find(|file| file.path.ends_with("lib.rs"))
            .expect("native source")
            .content;
        source.push_str(HARNESS);
        std::fs::write(binding.join("Cargo.toml"), BINDING_MANIFEST).expect("binding manifest");
        std::fs::write(binding.join("src/lib.rs"), source).expect("binding source");
        std::fs::write(binding.join("src/probe.py"), probe).expect("probe");

        let mut command = std::process::Command::new("cargo");
        python_native::configure_python(&mut command);
        let output = command
            .args(["test", "--manifest-path"])
            .arg(binding.join("Cargo.toml"))
            .args(["--", "--nocapture"])
            .current_dir(&binding)
            .env("CARGO_TARGET_DIR", directory.path().join("target"))
            .env("RUSTC_WRAPPER", "")
            // The fixture manifest names every dependency any scenario needs, and CI denies warnings. ~keep
            .env("CARGO_BUILD_WARNINGS", "warn")
            .output()
            .expect("cargo");
        let diagnostics = format!(
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.status.success(), "{diagnostics}");
        assert!(diagnostics.contains("probe: passed"), "{diagnostics}");
    }
}

const PLAIN_ENUM_CORE: &str = r#"
#[derive(Clone)]
pub enum Algorithm {
    Single { key: u64 },
    Dual { key: u64, alpha: f64 },
}

#[derive(Clone)]
pub enum Source {
    Named(String),
    Empty,
}

#[derive(Clone)]
pub struct Profile {
    pub algorithm: Algorithm,
    pub sources: Vec<Source>,
}

#[derive(Clone)]
pub struct Batch {
    pub profiles: Vec<Profile>,
}

pub fn inspect(profile: Profile) -> bool {
    matches!(profile.algorithm, Algorithm::Single { .. })
}

pub fn count(batch: Batch) -> usize {
    batch.profiles.len()
}
"#;

const PLAIN_ENUM_PROBE: &str = r#"
single = native.Profile(native.Algorithm.single(key=1), [])
assert native.inspect(single) is True
dual = native.Profile(native.Algorithm.dual(key=1, alpha=0.5), [])
assert native.inspect(dual) is False
assert native.count(native.Batch([single, dual])) == 2
print("probe: passed", flush=True)
"#;

#[test]
#[ignore = "requires Python and cached PyO3 dependencies"]
fn a_record_holding_a_data_enum_without_serde_compiles() {
    run_probe(PLAIN_ENUM_CORE, "", PLAIN_ENUM_PROBE);
}

const TYPED_ERROR_CORE: &str = r#"
#[derive(Debug, thiserror::Error)]
pub enum BuildError {
    #[error("invalid width")]
    InvalidWidth,
}

pub struct Detector {
    width: u32,
}

impl Detector {
    pub fn from_width(width: u32) -> Result<Self, BuildError> {
        if width == 0 {
            return Err(BuildError::InvalidWidth);
        }
        Ok(Self { width })
    }
    pub async fn connect(width: u32) -> Result<Self, BuildError> {
        Self::from_width(width)
    }
    pub fn parse(width: u32) -> Result<u32, BuildError> {
        Self::from_width(width).map(|d| d.width)
    }
    pub fn check(&self, width: u32) -> Result<u32, BuildError> {
        Self::parse(width)
    }
    pub async fn recheck(&self, width: u32) -> Result<u32, BuildError> {
        Self::parse(width)
    }
    pub fn resize(&mut self, width: u32) -> Result<(), BuildError> {
        self.width = Self::parse(width)?;
        Ok(())
    }
}

#[derive(Clone)]
pub struct Limits {
    pub width: u32,
}

impl Limits {
    pub fn check(&self, width: u32) -> Result<u32, BuildError> {
        Detector::parse(width)
    }
    pub fn narrowed(mut self, width: u32) -> Result<Limits, BuildError> {
        self.width = Detector::parse(width)?;
        Ok(self)
    }
    pub fn widen(&mut self, width: u32) -> Result<(), BuildError> {
        self.width = Detector::parse(width)?;
        Ok(())
    }
}

pub fn validate(width: u32) -> Result<(), BuildError> {
    Detector::from_width(width).map(|_| ())
}

/// Shares its short name with the foreign errors below, which must not be converted as this one.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("broken")]
    Broken,
}

pub struct Disk;

pub mod foreign {
    use std::io::Error;

    pub struct Port;

    impl Port {
        pub fn bare() -> Result<u32, Error> {
            Err(Error::other("bare"))
        }
    }
}

use std::fmt;

pub fn render() -> Result<u32, fmt::Error> {
    Err(fmt::Error)
}

impl Disk {
    pub fn read() -> Result<u32, std::io::Error> {
        Err(std::io::Error::other("unreadable"))
    }
    pub fn format(&self) -> Result<u32, fmt::Error> {
        Err(fmt::Error)
    }
    pub async fn flush() -> Result<u32, fmt::Error> {
        Err(fmt::Error)
    }
    pub fn own() -> Result<u32, Error> {
        Err(Error::Broken)
    }
    pub fn open() -> Disk {
        Disk
    }
}
"#;

const TYPED_ERROR_PROBE: &str = r#"
import asyncio

detector = native.Detector.from_width(1)
limits = native.Limits(1)


async def connect():
    await native.Detector.connect(0)


async def recheck():
    await detector.recheck(0)


calls = {
    "free": lambda: native.validate(0),
    "constructor": lambda: native.Detector.from_width(0),
    "static": lambda: native.Detector.parse(0),
    "method": lambda: detector.check(0),
    "mutating": lambda: detector.resize(0),
    "async static": lambda: asyncio.run(connect()),
    "async method": lambda: asyncio.run(recheck()),
    "record method": lambda: limits.check(0),
    "record consuming": lambda: limits.narrowed(0),
    "record mutating": lambda: limits.widen(0),
}
raised = {}
for name, call in calls.items():
    try:
        call()
    except Exception as error:
        raised[name] = type(error).__name__
assert raised == dict.fromkeys(calls, "InvalidWidthError"), raised


async def flush():
    await native.Disk.flush()


foreign = {
    "unreadable": native.Disk.read,
    "bare": native.Port.bare,
    "an error occurred when formatting an argument": native.render,
}
for message, call in foreign.items():
    try:
        call()
    except RuntimeError as error:
        assert str(error) == message, error
    else:
        raise AssertionError(f"{message!r} was not raised")
for call in (native.Disk.open().format, lambda: asyncio.run(flush())):
    try:
        call()
    except RuntimeError:
        pass
    else:
        raise AssertionError("a foreign error was not raised")
try:
    native.Disk.own()
except native.BrokenError:
    pass
else:
    raise AssertionError("the crate's own Error was not typed")
print("probe: passed", flush=True)
"#;

#[test]
#[ignore = "requires Python and cached PyO3 dependencies"]
fn every_method_shape_raises_the_typed_exception() {
    run_probe(TYPED_ERROR_CORE, "", TYPED_ERROR_PROBE);
}

const BORROWED_ARGUMENT_CORE: &str = r#"
#[derive(Clone)]
pub struct Profile {
    pub width: u32,
}

pub struct Detector {
    width: u32,
}

impl Detector {
    pub fn from_profile(profile: &Profile) -> Self {
        Self { width: profile.width }
    }
    pub fn try_from_profile(profile: &Profile) -> Result<Self, BuildError> {
        if profile.width == 0 {
            return Err(BuildError::InvalidWidth);
        }
        Ok(Self::from_profile(profile))
    }
    pub async fn connect(profile: &Profile) -> Self {
        Self::from_profile(profile)
    }
    pub fn from_either(fallback: &Profile, preferred: Option<&Profile>) -> Self {
        Self::from_profile(preferred.unwrap_or(fallback))
    }
    pub fn resized(&self, profile: &Profile) -> Detector {
        Self { width: self.width + profile.width }
    }
    pub fn width(&self) -> u32 {
        self.width
    }
}

#[derive(Debug, thiserror::Error)]
pub enum BuildError {
    #[error("invalid width")]
    InvalidWidth,
}

pub fn detect(profile: &Profile) -> Detector {
    Detector::from_profile(profile)
}
"#;

const BORROWED_ARGUMENT_PROBE: &str = r#"
import asyncio

profile = native.Profile(3)
assert native.Detector.from_profile(profile).width() == 3
assert native.Detector.try_from_profile(profile).width() == 3


async def connect():
    return await native.Detector.connect(profile)


assert asyncio.run(connect()).width() == 3
assert native.Detector.from_either(profile).width() == 3
assert native.Detector.from_either(profile, native.Profile(5)).width() == 5
assert native.Detector.from_profile(profile).resized(profile).width() == 6
assert native.detect(profile).width() == 3
assert profile.width == 3, "the caller keeps its argument"
try:
    native.Detector.try_from_profile(native.Profile(0))
except native.InvalidWidthError:
    pass
else:
    raise AssertionError("a zero width was accepted")
print("probe: passed", flush=True)
"#;

#[test]
#[ignore = "requires Python and cached PyO3 dependencies"]
fn borrowed_struct_arguments_build_opaque_values() {
    // `connect` builds its handle on a runtime thread, so the handle must be sendable.
    run_probe(
        BORROWED_ARGUMENT_CORE,
        "send_sync_types=['Detector']\n",
        BORROWED_ARGUMENT_PROBE,
    );
}

const BORROWED_ENUM_CORE: &str = r#"
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Options {
    pub width: u32,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub enum Profile {
    One(Options),
    Two(Options),
}

#[derive(Clone)]
pub enum Shape {
    Narrow { width: u32 },
    Wide { width: u32 },
}

#[derive(Clone, Copy)]
pub enum Mode {
    Fast,
    Slow,
}

pub enum Level {
    Low,
    High,
}

pub struct Detector {
    width: u32,
}

impl Detector {
    pub fn from_profile(profile: &Profile) -> Self {
        match profile {
            Profile::One(o) | Profile::Two(o) => Self { width: o.width },
        }
    }
    pub fn from_shape(shape: &Shape) -> Self {
        match shape {
            Shape::Narrow { width } | Shape::Wide { width } => Self { width: *width },
        }
    }
    pub fn from_mode(mode: &Mode) -> Self {
        Self {
            width: match mode {
                Mode::Fast => 1,
                Mode::Slow => 2,
            },
        }
    }
    pub fn from_level(level: &Level) -> Self {
        Self {
            width: match level {
                Level::Low => 7,
                Level::High => 8,
            },
        }
    }
    pub fn try_from_profile(profile: &Profile) -> Result<Self, BuildError> {
        Ok(Self::from_profile(profile))
    }
    pub async fn connect(profile: &Profile, mode: &Mode) -> Self {
        Self {
            width: Self::from_profile(profile).width + Self::from_mode(mode).width,
        }
    }
    pub fn from_either(fallback: &Profile, preferred: Option<&Profile>) -> Self {
        Self::from_profile(preferred.unwrap_or(fallback))
    }
    pub fn resized(&self, profile: &Profile, mode: &Mode) -> Detector {
        Self {
            width: self.width + Self::from_profile(profile).width + Self::from_mode(mode).width,
        }
    }
    pub fn width(&self) -> u32 {
        self.width
    }
}

#[derive(Debug, thiserror::Error)]
pub enum BuildError {
    #[error("invalid width")]
    InvalidWidth,
}

pub fn detect(profile: &Profile, mode: &Mode) -> Detector {
    Detector::from_profile(profile).resized(profile, mode)
}
"#;

const BORROWED_ENUM_PROBE: &str = r#"
import asyncio

one = native.Profile({"One": {"width": 3}})
two = native.Profile({"Two": {"width": 5}})
assert native.Detector.from_profile(one).width() == 3
assert native.Detector.from_profile(two).width() == 5
assert native.Detector.from_shape(native.Shape.wide(width=9)).width() == 9
assert native.Detector.from_mode(native.Mode.SLOW).width() == 2
assert native.Detector.from_level(native.Level.HIGH).width() == 8
assert native.Detector.try_from_profile(one).width() == 3


async def connect():
    return await native.Detector.connect(one, native.Mode.FAST)


assert asyncio.run(connect()).width() == 4
assert native.Detector.from_either(one).width() == 3
assert native.Detector.from_either(one, two).width() == 5
assert native.Detector.from_profile(one).resized(two, native.Mode.SLOW).width() == 10
assert native.detect(one, native.Mode.FAST).width() == 7
assert native.Detector.from_profile(one).width() == 3, "the caller keeps its argument"
print("probe: passed", flush=True)
"#;

#[test]
#[ignore = "requires Python and cached PyO3 dependencies"]
fn borrowed_enum_arguments_build_opaque_values() {
    run_probe(
        BORROWED_ENUM_CORE,
        "send_sync_types=['Detector']\n",
        BORROWED_ENUM_PROBE,
    );
}

const STUB_SHAPES_CORE: &str = r#"
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Options {
    pub width: u32,
}

#[derive(Clone)]
pub struct Odd {
    pub property: u32,
    pub size: u32,
}

#[derive(Clone)]
pub struct Size {
    pub side: u32,
}

impl Size {
    pub fn new(side: u32) -> Size {
        Size { side }
    }
}

pub struct Detector {
    width: u32,
}

impl Detector {
    pub fn from_profile(profile: &Options) -> Self {
        Self { width: profile.width }
    }
    pub fn width(&self) -> u32 {
        self.width
    }
}

pub struct Builder {
    limit: u32,
}

impl Builder {
    pub fn new(limit: u32, extra: Option<u32>) -> Self {
        Self {
            limit: limit + extra.unwrap_or(0),
        }
    }
    pub fn limit(&self) -> u32 {
        self.limit
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind")]
pub enum Shape {
    Square { side: u32 },
    Round(Options),
}

#[derive(Clone)]
pub enum Plain {
    One { key: u64 },
    Two { key: u64 },
}

#[derive(Clone, Copy)]
pub enum Mode {
    Fast,
    Slow,
}

#[derive(Debug, thiserror::Error)]
pub enum Failure {
    #[error("rejected")]
    Rejected { status: u16 },
}

impl Failure {
    pub fn is_transient(&self) -> bool {
        false
    }
}

pub fn run(_options: Options, _odd: Odd, _shape: Shape, _plain: Plain, _mode: Mode) -> Result<(), Failure> {
    Ok(())
}
"#;

/// One statement per line. The type checker must reject, and the module must raise on, exactly the
/// lines marked `# rejected`.
const STUB_SHAPES_CONSUMER: &str = r##"import _sample as native

options = native.Options(2)
assert options.width == 2
options.width = 3  # rejected
odd = native.Odd(1, 2)
odd.property = 3  # rejected
odd.size = 3  # rejected
size = native.Size.new(4)
assert size.side == 4
size.side = 5  # rejected
native.Size(4)  # rejected
detector = native.Detector.from_profile(options)
assert detector.width() == 2
native.Detector()  # rejected
assert native.Builder(3, None).limit() == 3
assert native.Builder(3, 4).limit() == 7
native.Builder(3)  # rejected
native.Builder()  # rejected
shape = native.Shape.square(side=1)
shape.kind = "Round"  # rejected
shape.round = None  # rejected
plain = native.Plain.one(key=1)
native.Plain()  # rejected
plain.one_payload = None  # rejected
mode = native.Mode("fast")
assert mode != native.Mode.SLOW
info = native.failure_info(ValueError())
assert info.code == 0
info.code = 1  # rejected
info.is_transient = True  # rejected
native.FailureInfo()  # rejected
error = native.RejectedError("rejected")
error.status = 1
"##;

/// Runs each consumer line against the built module and checks which of them raise.
const STUB_SHAPES_PROBE: &str = r##"
import sys

sys.modules["_sample"] = native
scope = {}
wrong = []
for number, line in enumerate(CONSUMER.splitlines(), 1):
    try:
        exec(line, scope)
        failed = None
    except (AttributeError, TypeError) as error:
        failed = error
    if (failed is not None) != line.endswith("# rejected"):
        wrong.append((number, line, failed))
assert not wrong, wrong
print("probe: passed", flush=True)
"##;

/// The consumer lines pyrefly reports against the generated stub must be the marked ones.
fn assert_type_checker_rejects_marked_lines(fixture: &Fixture) {
    let checked = fixture.directory.path().join("typed");
    std::fs::create_dir_all(&checked).expect("type check directory");
    let stubs = Pyo3Backend
        .generate_type_stubs(&fixture.api, &fixture.config)
        .expect("stubs");
    std::fs::write(checked.join("_sample.pyi"), &stubs[0].content).expect("stub");
    std::fs::write(checked.join("consumer.py"), STUB_SHAPES_CONSUMER).expect("consumer");
    std::fs::write(
        checked.join("pyrefly.toml"),
        "project-includes=['consumer.py']\nsearch-path=['.']\npreset='strict'\n",
    )
    .expect("pyrefly configuration");
    let output = std::process::Command::new("pyrefly")
        .args(["check", "--output-format=min-text"])
        .current_dir(&checked)
        .output()
        .expect("pyrefly on PATH");
    let report = String::from_utf8_lossy(&output.stdout);
    let mut reported: Vec<usize> = report
        .lines()
        .filter(|line| line.starts_with("ERROR "))
        .map(|line| {
            let (_, location) = line.split_once("consumer.py:").expect(line);
            location.split(':').next().and_then(|row| row.parse().ok()).expect(line)
        })
        .collect();
    reported.sort_unstable();
    reported.dedup();
    let marked: Vec<usize> = STUB_SHAPES_CONSUMER
        .lines()
        .enumerate()
        .filter(|(_, line)| line.ends_with("# rejected"))
        .map(|(index, _)| index + 1)
        .collect();
    assert_eq!(marked.len(), 15);
    assert_eq!(reported, marked, "{report}\n{}", stubs[0].content);
}

#[test]
#[ignore = "requires Python, pyrefly and cached PyO3 dependencies"]
fn stubs_reject_exactly_what_the_native_module_rejects() {
    let mut fixture = Fixture::new(STUB_SHAPES_CORE, "[crates.python.stubs]\noutput='sample'\n");
    // Service extraction marks the types a registration variant constructs. ~keep
    let builder = fixture.api.types.iter_mut().find(|typ| typ.name == "Builder");
    builder.expect("builder").is_variant_wrapper = true;
    let consumer = format!("CONSUMER = {STUB_SHAPES_CONSUMER:?}\n");
    fixture.build_and_run(&format!("{consumer}{STUB_SHAPES_PROBE}"));
    assert_type_checker_rejects_marked_lines(&fixture);
}

/// `Size` has a `Default` and `Tile` a required field; both have their own `new`, whose parameters
/// take the fields in another order.
const OWN_NEW_CORE: &str = r#"
#[derive(Clone, Default)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

impl Size {
    pub fn new(height: u32, width: u32) -> Size {
        Size { width, height }
    }
}

#[derive(Clone)]
pub struct Tile {
    pub size: Size,
    pub count: u32,
}

impl Tile {
    pub fn new(count: u32, size: Size) -> Tile {
        Tile { size, count }
    }
}

pub fn area(size: Size) -> u32 {
    size.width * size.height
}

pub fn cover(tile: Tile) -> u32 {
    area(tile.size) * tile.count
}

/// Neither an opaque handle nor a fieldless struct can be constructed from Python.
#[derive(Clone, Default)]
pub struct Engine {
    state: u32,
}

impl Engine {
    pub fn start() -> Engine {
        Engine { state: 7 }
    }
}

#[derive(Clone, Default)]
pub struct Marker {}

pub fn state(engine: &Engine) -> u32 {
    engine.state
}

pub fn marker() -> Marker {
    Marker {}
}

pub fn accept(_marker: &Marker) -> bool {
    true
}
"#;

const OWN_NEW_PROBE: &str = r#"
import inspect
import sys

sys.path.insert(0, PACKAGE_ROOT)
sys.modules["sample._sample"] = native

from sample import api, options

assert api.area(options.Size(width=2, height=3)) == 6
assert api.area() == 0
assert api.cover(options.Tile(size=options.Size(width=2, height=3), count=4)) == 24
assert native.area(native.Size.new(3, 2)) == 6, "the crate's own constructor stays"
assert native.cover(native.Tile.new(4, native.Size.new(3, 2))) == 24
assert api.state(native.Engine.start()) == 7
assert api.accept(api.marker()) is True
for call in (api.state, api.accept):
    parameter = next(iter(inspect.signature(call).parameters.values()))
    assert parameter.default is inspect.Parameter.empty, (call, parameter)
print("probe: passed", flush=True)
"#;

#[test]
#[ignore = "requires Python, pyrefly and cached PyO3 dependencies"]
fn the_public_package_constructs_only_what_the_native_module_can() {
    let fixture = Fixture::new(OWN_NEW_CORE, "[crates.python.stubs]\noutput='sample'\n");
    let root = fixture.directory.path().join("public");
    let package = root.join("sample");
    std::fs::create_dir_all(&package).expect("package directory");
    let stubs = Pyo3Backend
        .generate_type_stubs(&fixture.api, &fixture.config)
        .expect("stubs");
    std::fs::write(package.join("_sample.pyi"), &stubs[0].content).expect("stub");
    let public = Pyo3Backend
        .generate_public_api(&fixture.api, &fixture.config)
        .expect("public package");
    for file in public {
        let name = file.path.file_name().expect("file name");
        std::fs::write(package.join(name), file.content).expect("public module");
    }
    std::fs::write(package.join("__init__.py"), "").expect("package marker");

    let root_literal = format!("PACKAGE_ROOT = {:?}\n", root.to_str().expect("utf-8 path"));
    fixture.build_and_run(&format!("{root_literal}{OWN_NEW_PROBE}"));

    std::fs::write(
        root.join("pyrefly.toml"),
        "project-includes=['sample/api.py','sample/options.py']\nsearch-path=['.']\n",
    )
    .expect("pyrefly configuration");
    let output = std::process::Command::new("pyrefly")
        .args(["check", "--output-format=min-text"])
        .current_dir(&root)
        .output()
        .expect("pyrefly on PATH");
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

const NON_EXHAUSTIVE_CORE: &str = r#"
#[derive(Clone)]
#[non_exhaustive]
pub enum Event {
    #[non_exhaustive]
    Count { n: u32 },
    #[non_exhaustive]
    Idle,
}

#[derive(Clone)]
#[non_exhaustive]
pub enum Signal {
    Level { value: u32 },
}

#[derive(Clone)]
pub struct Report {
    pub event: Option<Event>,
    pub signal: Option<Signal>,
}

pub fn report() -> Report {
    Report { event: Some(Event::Count { n: 7 }), signal: None }
}
"#;

const NON_EXHAUSTIVE_PROBE: &str = r#"
event = native.report().event
assert isinstance(event, native.Event)
assert not callable(native.Event.__dict__["count"]), "no factory"
assert event.count == {"n": 7}
assert native.Signal.level(value=1).level_payload == {"value": 1}
print("probe: passed", flush=True)
"#;

#[test]
#[ignore = "requires Python and cached PyO3 dependencies"]
fn a_non_exhaustive_variant_is_readable_but_has_no_factory() {
    run_probe(NON_EXHAUSTIVE_CORE, "", NON_EXHAUSTIVE_PROBE);
}

const PAYLOAD_CORE: &str = r#"
#[derive(Clone)]
pub enum Event {
    Count { n: usize, fraction: Option<f64> },
    Tags { r#type: String, values: Vec<String> },
    Empty,
}

#[derive(Clone)]
pub struct Report {
    pub event: Option<Event>,
}

pub fn report() -> Report {
    Report { event: Some(Event::Count { n: 7, fraction: Some(0.5) }) }
}
"#;

const PAYLOAD_PROBE: &str = r#"
event = native.report().event
assert event.count_payload == {"n": 7, "fraction": 0.5}
assert event.tags_payload is None
assert native.Event.count(0, None).count_payload == {"n": 0, "fraction": None}
made = native.Event.tags("a", ["b"])
assert made.tags_payload == {"type": "a", "values": ["b"]}
assert native.Report().event is None
print("probe: passed", flush=True)
"#;

#[test]
#[ignore = "requires Python and cached PyO3 dependencies"]
fn named_variant_fields_are_readable_without_serde() {
    run_probe(PAYLOAD_CORE, "", PAYLOAD_PROBE);
}

#[test]
fn a_unit_variant_is_matched_without_a_struct_pattern() {
    let fixture = Fixture::new(PAYLOAD_CORE, "");
    let files = Pyo3Backend
        .generate_bindings(&fixture.api, &fixture.config)
        .expect("bindings");
    let source = &files
        .iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .expect("native source")
        .content;

    assert!(source.contains(r#"Event::Empty => "Empty""#), "{source}");
    assert!(source.contains(r#"Event::Count { .. } => "Count""#), "{source}");
}

#[test]
fn the_stub_declares_the_payload_getters_of_an_enum_without_serde() {
    let fixture = Fixture::new(PAYLOAD_CORE, "[crates.python.stubs]\noutput='stubs/'\n");
    let stubs = Pyo3Backend
        .generate_type_stubs(&fixture.api, &fixture.config)
        .expect("stubs");
    let stub = stubs.iter().map(|file| file.content.as_str()).collect::<String>();

    assert!(stub.contains("def count_payload(self) -> Any | None"), "{stub}");
    assert!(stub.contains("def tags_payload(self) -> Any | None"), "{stub}");
    assert!(stub.contains("def count(n: int"), "{stub}");
}

const FIELD_AND_FACTORY_CORE: &str = r#"
#[derive(Clone)]
pub struct Item {
    pub code: Option<u32>,
}

impl Item {
    pub fn code(n: u32) -> Self {
        Self { code: Some(n) }
    }
}
"#;

const FIELD_AND_FACTORY_PROBE: &str = r#"
assert native.Item(7).code == 7
assert native.Item().code is None
assert native.Item.from_code(9).code == 9
print("probe: passed", flush=True)
"#;

#[test]
#[ignore = "requires Python and cached PyO3 dependencies"]
fn a_static_method_named_like_a_field_leaves_the_field_readable() {
    run_probe(FIELD_AND_FACTORY_CORE, "", FIELD_AND_FACTORY_PROBE);
}

#[test]
fn the_stub_declares_one_property_and_the_renamed_factory() {
    let fixture = Fixture::new(FIELD_AND_FACTORY_CORE, "[crates.python.stubs]\noutput='stubs/'\n");
    let stubs = Pyo3Backend
        .generate_type_stubs(&fixture.api, &fixture.config)
        .expect("stubs");
    let stub = stubs.iter().map(|file| file.content.as_str()).collect::<String>();

    assert!(stub.contains("def from_code(n: int) -> Item"), "{stub}");
    assert!(!stub.contains("def code(n: int)"), "{stub}");
}

const WRAPPED_FACTORY_CORE: &str = r#"
#[derive(Clone, Default)]
pub struct Options {
    pub width: u32,
}

#[derive(Clone)]
pub struct Item {
    pub code: Option<u32>,
}

impl Item {
    pub fn code(options: Options) -> Self {
        Self {
            code: Some(options.width),
        }
    }
}

pub fn width(options: Options) -> u32 {
    options.width
}
"#;

const WRAPPED_FACTORY_PROBE: &str = r#"
import sys

sys.path.insert(0, PACKAGE_ROOT)
sys.modules["sample._sample"] = native

from sample import api, options

assert native.Item(7).code == 7, "the field getter survives the public wrappers"
assert native.Item.from_code(options.Options(width=9)).code == 9
print("probe: passed", flush=True)
"#;

#[test]
#[ignore = "requires Python and cached PyO3 dependencies"]
fn a_wrapped_factory_named_like_a_field_is_installed_under_its_new_name() {
    let fixture = Fixture::new(WRAPPED_FACTORY_CORE, "[crates.python.stubs]\noutput='sample'\n");
    let root = fixture.directory.path().join("public");
    let package = root.join("sample");
    std::fs::create_dir_all(&package).expect("package directory");
    let public = Pyo3Backend
        .generate_public_api(&fixture.api, &fixture.config)
        .expect("public package");
    for file in public {
        let name = file.path.file_name().expect("file name");
        std::fs::write(package.join(name), file.content).expect("public module");
    }
    std::fs::write(package.join("__init__.py"), "").expect("package marker");

    let root_literal = format!("PACKAGE_ROOT = {:?}\n", root.to_str().expect("utf-8 path"));
    fixture.build_and_run(&format!("{root_literal}{WRAPPED_FACTORY_PROBE}"));
}
