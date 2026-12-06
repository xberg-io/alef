//! Compile a real Magnus extension and verify that a Ruby keyword holding a Float for an
//! integer field raises `TypeError` naming the field instead of truncating silently (issue
//! #1036). Ruby's `to_int` turns `1.5` into `1`, which magnus's `Integer::try_convert`
//! follows, so the generated kwargs constructor must reject a non-Integer value up front.

#[path = "support/managed_tool.rs"]
mod managed_tool;
#[path = "support/mise_task.rs"]
mod mise_task;

use alef::backends::magnus::MagnusBackend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;
use alef::core::ir::{ApiSurface, FieldDef, PrimitiveType, TypeDef, TypeRef};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn config_api() -> ApiSurface {
    ApiSurface {
        crate_name: "config_core".into(),
        version: "0.1.0".into(),
        types: vec![TypeDef {
            name: "ExtractOptions".into(),
            rust_path: "config_core::ExtractOptions".into(),
            is_clone: true,
            has_default: true,
            fields: vec![
                FieldDef {
                    name: "pdf_page_limit".into(),
                    ty: TypeRef::Primitive(PrimitiveType::U64),
                    optional: true,
                    ..Default::default()
                },
                FieldDef {
                    name: "name".into(),
                    ty: TypeRef::String,
                    ..Default::default()
                },
            ],
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn generated_binding_source() -> String {
    let toml_src = "[workspace]\nlanguages = [\"ruby\"]\n[[crates]]\nname = \"config-core\"\n\
                    sources = [\"src/lib.rs\"]\n[crates.ruby]\ngem_name = \"config_core\"\n";
    let config: NewAlefConfig = toml::from_str(toml_src).unwrap();
    let resolved = config.resolve().unwrap().remove(0);
    let files = MagnusBackend.generate_bindings(&config_api(), &resolved).unwrap();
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
        "[package]\nname = \"config_core\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    std::fs::write(
        core_dir.join("src/lib.rs"),
        r#"#[derive(Clone, Default)]
pub struct ExtractOptions {
    pub pdf_page_limit: Option<u64>,
    pub name: String,
}
"#,
    )
    .unwrap();

    std::fs::create_dir_all(directory.join("src")).unwrap();
    let manifest = format!(
        "[package]\n\
         name = \"ruby_integer_kwarg_fixture\"\n\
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
         config_core = {{ path = \"core\" }}\n\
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

def assert_type_error(label)
  yield
  abort("FAIL #{label}: expected TypeError, but succeeded")
rescue TypeError => e
  unless e.message.include?("pdf_page_limit")
    abort("FAIL #{label}: TypeError must name the field, got: #{e.message.inspect}")
  end
end

def assert_eq(label, actual, expected)
  return if actual == expected
  abort("FAIL #{label}: expected #{expected.inspect}, got #{actual.inspect}")
end

# A fractional Float must not be truncated to an integer limit.
assert_type_error("fractional Float") { ConfigCore::ExtractOptions.new(pdf_page_limit: 1.5) }

# A Float that happens to be integral is still not a Ruby Integer.
assert_type_error("integral Float") { ConfigCore::ExtractOptions.new(pdf_page_limit: 2.0) }

# Out of range for the unsigned field type.
assert_type_error("out of range") { ConfigCore::ExtractOptions.new(pdf_page_limit: 2**64) }

# A real Integer still works through the same constructor.
opts = ConfigCore::ExtractOptions.new(pdf_page_limit: 42, name: "ok")
assert_eq("integer limit", opts.pdf_page_limit, 42)
assert_eq("string field", opts.name, "ok")

# Absent optional field keeps its None/default.
empty = ConfigCore::ExtractOptions.new
assert_eq("absent optional field", empty.pdf_page_limit, nil)

puts "PASS: integer kwargs reject Floats and keep Integer values"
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
        "libruby_integer_kwarg_fixture.dylib"
    } else if cfg!(windows) {
        "ruby_integer_kwarg_fixture.dll"
    } else {
        "libruby_integer_kwarg_fixture.so"
    };
    let destination = directory.join(format!("ruby_integer_kwarg_fixture.{suffix}"));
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
fn integer_option_kwargs_reject_floats_and_keep_integers() {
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
        "PASS: integer kwargs reject Floats and keep Integer values"
    );
}
