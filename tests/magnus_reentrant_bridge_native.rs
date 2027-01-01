//! A Ruby callback that calls back into the object running it must raise, not wait for its own lock.

use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const CORE: &str = r#"use std::sync::Arc;

pub trait Processor: Send + Sync {
    fn process(&self, input: String) -> String;
}

pub struct Registry {
    processors: Vec<Arc<dyn Processor>>,
}

impl Registry {
    pub fn register(&mut self, processor: Arc<dyn Processor>) {
        self.processors.push(processor);
    }

    pub fn run(&mut self, input: String) -> String {
        self.processors.iter().fold(input, |text, processor| processor.process(text))
    }

    pub fn count(&self) -> u64 {
        self.processors.len() as u64
    }

    pub async fn drain(&mut self) -> u64 {
        self.count()
    }
}

pub async fn drained(registry: &Registry) -> u64 {
    registry.count()
}

pub fn registry() -> Registry {
    Registry { processors: Vec::new() }
}

pub fn size(registry: &Registry) -> u64 {
    registry.count()
}
"#;

const PROBE: &str = r##"require File.expand_path(ARGV.fetch(0))

class Reentrant
  def initialize(&call) = @call = call

  def process(input)
    @call.call
    "#{input}: waited"
  rescue RuntimeError => e
    "#{input}: #{e.message}"
  end
end

{
  "method" => ->(registry) { registry.count },
  "argument" => ->(registry) { Sample.size(registry) },
  "async method" => ->(registry) { registry.drain_async },
  "async argument" => ->(registry) { Sample.drained(registry) },
}.each do |label, call|
  registry = Sample.registry
  registry.register(Reentrant.new { call.call(registry) })
  puts registry.run(label)
  puts registry.count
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
         [dependencies]\ntokio = { version = \"1\", features = [\"rt\"] }\n",
    );
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample", "0.1.0", None).expect("extracts");
    let raw: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"ruby\"]\n\
         [[crates]]\nname = \"sample\"\nsources = [\"crates/sample/src/lib.rs\"]\n\
         [crates.package_metadata]\nauthors = [\"Sample Author\"]\nlicense = \"MIT\"\n\
         [[crates.trait_bridges]]\ntrait_name = \"Processor\"\n",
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
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        ["method", "argument", "async method", "async argument"]
            .map(|label| format!("{label}: the object is busy with another call\n1\n"))
            .concat()
    );
}
