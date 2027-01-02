//! #1619: a variant-level `#[serde(untagged)]` catch-all survives into the Ruby binding.
//! Extracts a real core crate, builds the generated Magnus extension and drives it from Ruby.

use alef::backends::magnus::MagnusBackend;
use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig};
use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "support/managed_tool.rs"]
mod managed_tool;

const CORE: &str = r#"#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    #[default]
    Plain,
    Markdown,
    #[serde(untagged)]
    Custom(String),
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Render {
    pub format: Format,
}

pub fn describe(render: Render) -> String {
    serde_json::to_string(&render).unwrap_or_default()
}
"#;

const PROBE: &str = r##"
library = Dir[File.join(ARGV.fetch(0), "*.{dylib,so}")].fetch(0)
name = File.basename(library, ".*").delete_prefix("lib")
extension = File.join(ARGV.fetch(0), "#{name}.#{RbConfig::CONFIG.fetch("DLEXT")}")
require "fileutils"
FileUtils.cp(library, extension)
require extension
{ "plain" => "plain", "docx" => "docx", "say \"hi\"" => "say \\\"hi\\\"" }.each do |input, wire|
  actual = Sample.describe(Sample::Render.new(format: input))
  expected = %({"format":"#{wire}"})
  abort "#{input}: #{actual}" unless actual == expected
end
puts "PASS"
"##;

fn write(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("fixture directories");
    std::fs::write(path, content).expect("fixture file");
}

#[test]
#[ignore = "requires Cargo magnus dependencies and Ruby headers"]
fn should_accept_a_custom_name_through_a_variant_level_untagged_catch_all() {
    let ruby = managed_tool::executable("ruby");
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let source = root.join("crates/sample/src/lib.rs");
    write(&source, CORE);
    write(
        &root.join("crates/sample/Cargo.toml"),
        "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
         [dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\nserde_json = \"1\"\n",
    );
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample", "0.1.0", None).expect("extracts");
    let raw: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"ruby\"]\n\
         [[crates]]\nname = \"sample\"\nsources = [\"crates/sample/src/lib.rs\"]\n\
         [crates.package_metadata]\nauthors = [\"Sample Author\"]\nlicense = \"MIT\"\n",
    )
    .expect("configuration");
    let mut config = raw.resolve().expect("resolves").remove(0);
    config.workspace_root = Some(root.to_path_buf());
    let scaffold = alef::scaffold::scaffold(&api, &config, &[Language::Ruby]).expect("scaffolds");
    let bindings = MagnusBackend.generate_bindings(&api, &config).expect("generates");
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
    let target = std::env::var_os("ALEF_UNTAGGED_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from);
    let output = Command::new("cargo")
        .args(["build", "--quiet", "--manifest-path"])
        .arg(&manifest)
        .current_dir(manifest.parent().expect("crate directory"))
        .env("RUBY", &ruby)
        .env("CARGO_TARGET_DIR", &target)
        .env("CARGO_INCREMENTAL", "0")
        .env("RUSTC_WRAPPER", "")
        .output()
        .expect("spawns cargo");
    assert!(
        output.status.success(),
        "Ruby binding does not build:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let script = root.join("probe.rb");
    write(&script, PROBE);
    let output = Command::new(&ruby)
        .arg("-rrbconfig")
        .arg(&script)
        .arg(target.join("debug"))
        .output()
        .expect("runs Ruby");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(stdout.trim(), "PASS");
}
