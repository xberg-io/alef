//! Compile a real Magnus extension from `MagnusBackend::generate_bindings` and verify
//! Ruby runtime behavior for `undef_default_alloc_func` (issue #1038):
//! - `.new` and `.allocate` on opaque/empty classes without a registered constructor fail fast
//!   with `TypeError` ("allocator undefined") instead of returning a broken `T_OBJECT`.
//! - `.allocate` on classes with a registered singleton `new` also fails fast.
//! - Factory-created opaque objects and registered singleton `new` constructors work normally.

#[path = "support/managed_tool.rs"]
mod managed_tool;
#[path = "support/mise_task.rs"]
mod mise_task;

use alef::backends::magnus::MagnusBackend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;
use alef::core::ir::{
    ApiSurface, FieldDef, FunctionDef, MethodDef, ParamDef, PrimitiveType, ReceiverKind, TypeDef, TypeRef,
};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn pack_api() -> ApiSurface {
    ApiSurface {
        crate_name: "pack_core".into(),
        version: "0.1.0".into(),
        types: vec![
            TypeDef {
                name: "PackConfig".into(),
                rust_path: "pack_core::PackConfig".into(),
                is_clone: true,
                has_default: true,
                fields: vec![FieldDef {
                    name: "cache_dir".into(),
                    ty: TypeRef::String,
                    ..Default::default()
                }],
                ..Default::default()
            },
            TypeDef {
                name: "Pack".into(),
                rust_path: "pack_core::Pack".into(),
                is_opaque: true,
                methods: vec![
                    MethodDef {
                        name: "has_language".into(),
                        receiver: Some(ReceiverKind::Ref),
                        params: vec![ParamDef {
                            name: "lang".into(),
                            ty: TypeRef::String,
                            ..Default::default()
                        }],
                        return_type: TypeRef::Primitive(PrimitiveType::Bool),
                        ..Default::default()
                    },
                    MethodDef {
                        name: "cache_dir".into(),
                        receiver: Some(ReceiverKind::Ref),
                        return_type: TypeRef::String,
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
            TypeDef {
                name: "Marker".into(),
                rust_path: "pack_core::Marker".into(),
                is_clone: true,
                ..Default::default()
            },
        ],
        functions: vec![FunctionDef {
            name: "pack_with_config".into(),
            rust_path: "pack_core::pack_with_config".into(),
            params: vec![ParamDef {
                name: "config".into(),
                ty: TypeRef::Named("PackConfig".into()),
                ..Default::default()
            }],
            return_type: TypeRef::Named("Pack".into()),
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn generated_binding_source() -> String {
    let toml_src = "[workspace]\nlanguages = [\"ruby\"]\n[[crates]]\nname = \"pack-core\"\n\
                    sources = [\"src/lib.rs\"]\n[crates.ruby]\ngem_name = \"pack_core\"\n";
    let config: NewAlefConfig = toml::from_str(toml_src).unwrap();
    let resolved = config.resolve().unwrap().remove(0);
    let files = MagnusBackend.generate_bindings(&pack_api(), &resolved).unwrap();
    let lib_rs = files
        .into_iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .expect("generate_bindings must emit lib.rs")
        .content;
    syn::parse_file(&lib_rs).expect("generated Magnus lib.rs must parse");
    lib_rs
}

fn write_fixture(directory: &Path) {
    let core_dir = directory.join("core");
    std::fs::create_dir_all(core_dir.join("src")).unwrap();
    std::fs::write(
        core_dir.join("Cargo.toml"),
        "[package]\nname = \"pack_core\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    std::fs::write(
        core_dir.join("src/lib.rs"),
        r#"#[derive(Clone, Default)]
pub struct PackConfig {
    pub cache_dir: String,
}

#[derive(Clone, Default)]
pub struct Marker {}

pub struct Pack {
    cache_dir: String,
}

impl Pack {
    pub fn has_language(&self, lang: String) -> bool {
        lang == "json"
    }

    pub fn cache_dir(&self) -> String {
        self.cache_dir.clone()
    }
}

pub fn pack_with_config(config: PackConfig) -> Pack {
    Pack {
        cache_dir: config.cache_dir,
    }
}
"#,
    )
    .unwrap();

    std::fs::create_dir_all(directory.join("src")).unwrap();
    let manifest = format!(
        "[package]\n\
         name = \"ruby_opaque_alloc_fixture\"\n\
         version = \"0.1.0\"\n\
         edition = \"2024\"\n\
         \n\
         [lib]\n\
         crate-type = [\"cdylib\"]\n\
         \n\
         [dependencies]\n\
         magnus = \"{}\"\n\
         rb-sys = {{ version = \"{}\", default-features = false }}\n\
         serde = {{ version = \"1\", features = [\"derive\"] }}\n\
         serde_json = \"1\"\n\
         pack_core = {{ path = \"core\" }}\n\
         \n\
         [profile.dev]\n\
         debug = 0\n\
         \n\
         [workspace]\n",
        alef::core::template_versions::cargo::MAGNUS,
        alef::core::template_versions::cargo::RB_SYS,
    );
    std::fs::write(directory.join("Cargo.toml"), manifest).unwrap();
    std::fs::write(directory.join("src/lib.rs"), generated_binding_source()).unwrap();
    std::fs::write(
        directory.join("mise.toml"),
        "[tasks.build]\nrun = 'cargo build --quiet'\n",
    )
    .unwrap();
    if cfg!(target_os = "macos") {
        std::fs::write(
            directory.join("build.rs"),
            "fn main() { println!(\"cargo:rustc-link-arg=-Wl,-undefined,dynamic_lookup\"); }\n",
        )
        .unwrap();
    }
    std::fs::write(
        directory.join("check.rb"),
        r#"require File.expand_path(ARGV.fetch(0))

def assert_alloc_undefined(label)
  yield
  abort("FAIL #{label}: expected TypeError (allocator undefined), but succeeded")
rescue TypeError => e
  unless e.message.include?("allocator undefined")
    abort("FAIL #{label}: unexpected TypeError message: #{e.message.inspect}")
  end
end

def assert_eq(label, actual, expected)
  return if actual == expected
  abort("FAIL #{label}: expected #{expected.inspect}, got #{actual.inspect}")
end

# 1. Opaque class with no constructor fails fast on .new and .allocate
assert_alloc_undefined("Pack.new") { PackCore::Pack.new }
assert_alloc_undefined("Pack.allocate") { PackCore::Pack.allocate }

# 2. Empty struct with no constructor fails fast on .new and .allocate
assert_alloc_undefined("Marker.new") { PackCore::Marker.new }
assert_alloc_undefined("Marker.allocate") { PackCore::Marker.allocate }

# 3. Class with registered singleton .new still rejects .allocate
assert_alloc_undefined("PackConfig.allocate") { PackCore::PackConfig.allocate }

# 4. Registered singleton .new works normally (default and keyword args)
default_cfg = PackCore::PackConfig.new
assert_eq("PackConfig.new default cache_dir", default_cfg.cache_dir, "")

cfg = PackCore::PackConfig.new(cache_dir: "/tmp/tslp")
assert_eq("PackConfig.new kwarg cache_dir", cfg.cache_dir, "/tmp/tslp")

# 5. Factory-created Pack works and dispatches instance methods cleanly
pack = PackCore.pack_with_config(cfg)
assert_eq("pack.is_a?(Pack)", pack.is_a?(PackCore::Pack), true)
assert_eq("pack.has_language('json')", pack.has_language("json"), true)
assert_eq("pack.has_language('unknown')", pack.has_language("unknown"), false)
assert_eq("pack.cache_dir", pack.cache_dir, "/tmp/tslp")

puts "PASS: alloc-undefined guards and working constructors verified"
"#,
    )
    .unwrap();
}

fn ruby_configuration(ruby: &Path, directory: &Path) -> serde_json::Value {
    let query = directory.join("ruby-configuration.rb");
    std::fs::write(
        &query,
        "print({arch:RbConfig::CONFIG.fetch('arch'),extension:RbConfig::CONFIG.fetch('DLEXT')}.to_json)\n",
    )
    .unwrap();
    let output = Command::new(ruby)
        .args(["-rjson", "-rrbconfig"])
        .arg(&query)
        .output()
        .expect("selected Ruby is required");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    serde_json::from_slice(&output.stdout).expect("Ruby architecture and extension suffix")
}

fn build_extension(directory: &Path, ruby: &Path, config: &serde_json::Value) -> PathBuf {
    let target = match config["arch"].as_str().unwrap() {
        "x64-mingw-ucrt" | "x64-mingw32" | "x86_64-mingw32" => Some("x86_64-pc-windows-gnu"),
        _ => None,
    };
    let mut command = mise_task::mise_run_without_lock(directory, "build");
    command
        .env("RUBY", ruby)
        .env("CARGO_TARGET_DIR", directory.join("target"))
        .env("CARGO_BUILD_JOBS", "1")
        .env("CARGO_PROFILE_DEV_DEBUG", "0")
        .env("CARGO_INCREMENTAL", "0")
        .env("RUSTC_WRAPPER", "")
        .env("RUSTC_WORKSPACE_WRAPPER", "")
        .env_remove("CARGO_BUILD_TARGET");
    if let Some(target) = target {
        command.env("CARGO_BUILD_TARGET", target);
    }
    let output = command.output().expect("build isolated Magnus fixture");
    assert_success(&output);
    install_extension(directory, target, config["extension"].as_str().unwrap())
}

fn install_extension(directory: &Path, target: Option<&str>, suffix: &str) -> PathBuf {
    assert!(!suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_alphanumeric()));
    let mut artifacts = directory.join("target");
    if let Some(target) = target {
        artifacts.push(target);
    }
    let library = if cfg!(target_os = "macos") {
        "libruby_opaque_alloc_fixture.dylib"
    } else if cfg!(windows) {
        "ruby_opaque_alloc_fixture.dll"
    } else {
        "libruby_opaque_alloc_fixture.so"
    };
    let destination = directory.join(format!("ruby_opaque_alloc_fixture.{suffix}"));
    std::fs::copy(artifacts.join("debug").join(library), &destination).expect("copy freshly built fixture");
    destination
}

fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn opaque_and_wrapped_classes_reject_default_alloc_while_factories_and_new_work_in_ruby() {
    let ruby = managed_tool::executable("ruby");
    let directory = tempfile::tempdir().expect("isolated native fixture dir");
    write_fixture(directory.path());
    let config = ruby_configuration(&ruby, directory.path());
    let extension = build_extension(directory.path(), &ruby, &config);
    let output = Command::new(&ruby)
        .arg(directory.path().join("check.rb"))
        .arg(&extension)
        .output()
        .expect("execute Ruby runtime check");
    assert_success(&output);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "PASS: alloc-undefined guards and working constructors verified"
    );
}
