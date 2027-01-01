//! A Ruby callback that calls back into the object running it must raise, not wait for its own lock,
//! and a call of another thread must wait.

use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const CORE: &str = r#"use std::sync::{Arc, Mutex};

pub trait Processor: Send + Sync {
    fn process(&self, input: String) -> String;
}

pub trait Visitor: Send {
    fn visit(&mut self, text: String) -> String;
}

pub type VisitorHandle = Arc<Mutex<dyn Visitor>>;

#[derive(Clone, Default)]
pub struct RenderOptions {
    pub width: u32,
    pub visitor: Option<VisitorHandle>,
}

#[derive(Debug)]
pub struct SampleError;

impl std::fmt::Display for SampleError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("sample")
    }
}

impl std::error::Error for SampleError {}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Tick {
    pub value: u64,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct TickRequest {
    pub count: u64,
}

pub struct Registry {
    processors: Vec<Arc<dyn Processor>>,
    label: String,
}

impl Registry {
    pub fn register(&mut self, processor: Arc<dyn Processor>) {
        self.processors.push(processor);
    }

    pub fn run(&mut self, input: String) -> String {
        self.processors.iter().fold(input, |text, processor| processor.process(text))
    }

    pub fn run_on_a_thread(&mut self, input: String) -> String {
        std::thread::scope(|scope| scope.spawn(|| self.run(input)).join().unwrap_or_default())
    }

    pub fn count(&self) -> u64 {
        self.processors.len() as u64
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub async fn drain(&mut self) -> u64 {
        self.count()
    }

    pub async fn ticks(
        &self,
        request: TickRequest,
    ) -> Result<futures::stream::BoxStream<'static, Result<Tick, SampleError>>, SampleError> {
        let ticks = (0..request.count).map(|value| Ok(Tick { value }));
        Ok(Box::pin(futures::stream::iter(ticks)))
    }
}

pub fn registry() -> Registry {
    Registry {
        processors: Vec::new(),
        label: "registry".to_string(),
    }
}

pub fn size(registry: &Registry) -> u64 {
    registry.count()
}

pub async fn drained(registry: &Registry) -> u64 {
    registry.count()
}

pub fn apply(processor: Arc<dyn Processor>, registry: &Registry) -> String {
    let text = processor.process("apply".to_string());
    format!("{text} ({})", registry.count())
}

pub fn apply_both(processor: Arc<dyn Processor>, first: &Registry, second: &Registry) -> String {
    let text = processor.process("pair".to_string());
    format!("{text} {}", first.count() + second.count())
}

pub fn render(registry: &Registry, options: RenderOptions) -> String {
    let text = options.visitor.map_or_else(String::new, |visitor| {
        visitor
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .visit("render".to_string())
    });
    format!("{text} ({})", registry.count())
}
"#;

const PROBE: &str = r##"require File.expand_path(ARGV.fetch(0))

require "timeout"

BUSY = "the object is busy with another call"

def outcome
  yield
  "waited"
rescue RuntimeError => e
  e.message
end

class Reentrant
  def initialize(&call) = @call = call
  def process(input) = "#{input}: #{outcome { @call.call }}"
  def visit(text) = process(text)
end

def check(label, actual, expected)
  puts "#{label}: #{actual == expected ? "ok" : actual.inspect}"
end

# Re-entry raises at every place that takes the lock.
{
  "method" => ->(registry) { registry.count },
  "borrowed return" => ->(registry) { registry.label },
  "argument" => ->(registry) { Sample.size(registry) },
  "async method" => ->(registry) { registry.drain_async },
  "async argument" => ->(registry) { Sample.drained(registry) },
  "stream" => ->(registry) { registry.ticks(Sample::TickRequest.new(count: 1)) { |_| } },
}.each do |label, call|
  registry = Sample.registry
  registry.register(Reentrant.new { call.call(registry) })
  check(label, registry.run(label), "#{label}: #{BUSY}")
  check("#{label} afterwards", registry.count, 1)
end

registry = Sample.registry
registry.register(Reentrant.new { registry.count })
check("core thread", registry.run_on_a_thread("input"), "input: #{BUSY}")

registry = Sample.registry
check("bridge function", Sample.apply(Reentrant.new { registry.drain_async }, registry), "apply: #{BUSY} (0)")
check("options bridge", Sample.render(registry, Reentrant.new { registry.drain_async }), "render: #{BUSY} (0)")

# A call of another thread waits, whether or not it is made from a callback.
def with_running(registry)
  entered = Queue.new
  registry.register(Reentrant.new { entered << true; sleep 0.3 })
  runner = Thread.new { registry.run("held") }
  entered.pop
  result = yield
  [result, runner.value]
end

held = "held: waited"
registry = Sample.registry
check("concurrent method", with_running(registry) { registry.count }, [1, held])
registry = Sample.registry
check("concurrent borrowed return", with_running(registry) { registry.label }, ["registry", held])
registry = Sample.registry
check("concurrent argument", with_running(registry) { Sample.size(registry) }, [1, held])
registry = Sample.registry
check("concurrent async", with_running(registry) { registry.drain_async }, [1, held])

other = Sample.registry
outer = Sample.registry
seen = nil
outer.register(Reentrant.new { seen = other.count })
result = with_running(other) { outer.run("outer") }
check("concurrent call from a callback", [result, seen], [["outer: waited", held], 1])

# An interrupt that arrives while a call waits for one of two handles leaves neither locked. The
# handles are locked in address order, so holding each in turn covers a wait behind a held lock.
[0, 1].each do |busy|
  pair = [Sample.registry, Sample.registry]
  interrupted, ran = with_running(pair[busy]) do
    Timeout.timeout(0.05) { Sample.apply_both(Reentrant.new { "unused" }, pair[0], pair[1]) }
    "returned"
  rescue Timeout::Error
    "interrupted"
  end
  check("interrupted wait #{busy}", [interrupted, ran], ["interrupted", held])
  check("after interrupt #{busy}", Sample.apply_both(Reentrant.new { "free" }, pair[0], pair[1]), "pair: waited 1")
  check("after interrupt #{busy} elsewhere", Thread.new { pair.map(&:count) }.value.sum, 1)
end
"##;

fn write(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("fixture directories");
    std::fs::write(path, content).expect("fixture file");
}

fn build_extension(root: &Path) -> PathBuf {
    let source = root.join("crates/sample/src/lib.rs");
    write(&source, CORE);
    write(
        &root.join("crates/sample/Cargo.toml"),
        "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
         [dependencies]\nfutures = \"0.3\"\nserde = { version = \"1\", features = [\"derive\"] }\n\
         serde_json = \"1\"\ntokio = { version = \"1\", features = [\"rt\", \"sync\"] }\n",
    );
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample", "0.1.0", None).expect("extracts");
    let raw: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"ruby\"]\n\
         [[crates]]\nname = \"sample\"\nsources = [\"crates/sample/src/lib.rs\"]\n\
         [crates.package_metadata]\nauthors = [\"Sample Author\"]\nlicense = \"MIT\"\n\
         [[crates.trait_bridges]]\ntrait_name = \"Processor\"\nparam_name = \"processor\"\n\
         [[crates.trait_bridges]]\ntrait_name = \"Visitor\"\ntype_alias = \"VisitorHandle\"\nparam_name = \"visitor\"\n\
         bind_via = \"options_field\"\noptions_type = \"RenderOptions\"\n\
         [[crates.adapters]]\nname = \"ticks\"\npattern = \"streaming\"\ncore_path = \"ticks\"\nowner_type = \"Registry\"\n\
         item_type = \"Tick\"\nerror_type = \"SampleError\"\nrequest_type = \"sample::TickRequest\"\n\
         [[crates.adapters.params]]\nname = \"request\"\ntype = \"TickRequest\"\n",
    )
    .expect("configuration");
    let mut config = raw.resolve().expect("resolves").remove(0);
    config.workspace_root = Some(root.to_path_buf());
    let scaffold = alef::scaffold::scaffold(&api, &config, &[Language::Ruby]).expect("scaffolds");
    let bindings = alef::backends::magnus::MagnusBackend
        .generate_bindings(&api, &config)
        .expect("generates");
    let mut manifests = Vec::new();
    for file in scaffold.into_iter().chain(bindings) {
        let path = root.join(&file.path);
        write(&path, &file.content);
        if path.ends_with("Cargo.toml") && file.content.contains("[lib]") {
            manifests.push(path);
        }
    }
    assert_eq!(manifests.len(), 1, "{manifests:?}");
    let manifest = manifests.remove(0);
    let content = std::fs::read_to_string(&manifest).expect("manifest");
    if !content.contains("\n[workspace]") {
        write(&manifest, &format!("{content}\n[workspace]\n"));
    }
    let target = std::env::var_os("ALEF_MIXED_SHAPES_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from);
    let target = target.join("ruby-reentrant");
    let mut command = Command::new("cargo");
    command
        .args(["build", "--quiet", "--manifest-path"])
        .arg(&manifest)
        .current_dir(manifest.parent().expect("crate directory"))
        .env("CARGO_TARGET_DIR", &target)
        .env("CARGO_INCREMENTAL", "0")
        .env("RUSTC_WRAPPER", "");
    if cfg!(target_os = "macos") {
        command.env("RUSTFLAGS", "-C link-arg=-Wl,-undefined,dynamic_lookup");
    }
    let result = command.output().expect("spawns cargo");
    assert!(
        result.status.success(),
        "binding does not compile:\n{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let (built, loadable) = if cfg!(target_os = "macos") {
        ("libsample_rb.dylib", "sample_rb.bundle")
    } else {
        ("libsample_rb.so", "sample_rb.so")
    };
    let extension = root.join(loadable);
    std::fs::copy(target.join("debug").join(built), &extension).expect("built extension");
    extension
}

#[test]
#[ignore = "requires Cargo magnus dependencies and Ruby"]
fn should_raise_when_a_callback_reenters_the_object_running_it() {
    let dir = tempfile::tempdir().expect("tempdir");
    let extension = build_extension(dir.path());
    let probe = dir.path().join("probe.rb");
    write(&probe, PROBE);
    let mut child = Command::new("ruby")
        .arg(&probe)
        .arg(&extension)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawns ruby");
    let started = Instant::now();
    while child.try_wait().expect("polls ruby").is_none() {
        if started.elapsed() > Duration::from_secs(30) {
            child.kill().expect("kills the deadlocked probe");
            panic!("the callback deadlocked on the object running it");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let output = child.wait_with_output().expect("ruby output");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let report = String::from_utf8_lossy(&output.stdout);
    let failed: Vec<&str> = report.lines().filter(|line| !line.ends_with(": ok")).collect();
    assert!(
        failed.is_empty(),
        "{failed:#?}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(report.lines().count(), 26, "{report}");
}
