//! Runtime proof that the cached getters preserve the pre-cache mutation semantics.
//!
//! The shape-level tests assert what the generator emits; this builds the emitted binding against
//! a tiny core crate and exercises it from Ruby, where object identity and GC marking are
//! observable. A mirrored wrapper is immutable and shared across reads, so `equal?` is true. A
//! container of mirrors is mutable Ruby and must be copied on every read, so appending to it or
//! replacing an element cannot reach the document. Scalars keep the plain getter and are rebuilt.

use crate::backends::magnus::MagnusBackend;
use crate::core::backend::Backend;
use crate::core::config::new_config::NewAlefConfig;
use crate::core::ir::{ApiSurface, FieldDef, FunctionDef, TypeDef, TypeRef};

fn field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        ..Default::default()
    }
}

fn typedef(name: &str, fields: Vec<FieldDef>) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("sample_core::{name}"),
        fields,
        serde_deserialization: Default::default(),
        ..Default::default()
    }
}

fn generated_crate() -> String {
    let config: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["ruby"]

[[crates]]
name = "sample-core"
sources = ["src/lib.rs"]

[crates.ruby]
gem_name = "sample_core"
"#,
    )
    .unwrap();
    let api = ApiSurface {
        crate_name: "sample_core".to_string(),
        version: "0.1.0".to_string(),
        types: vec![
            typedef(
                "Document",
                vec![
                    field("content", TypeRef::String),
                    field("tags", TypeRef::Vec(Box::new(TypeRef::String))),
                ],
            ),
            typedef(
                "QueryResult",
                vec![
                    field("results", TypeRef::Vec(Box::new(TypeRef::Named("Document".into())))),
                    field("primary", TypeRef::Named("Document".into())),
                    field("count", TypeRef::Primitive(crate::core::ir::PrimitiveType::U64)),
                    field("summary", TypeRef::Optional(Box::new(TypeRef::String))),
                ],
            ),
        ],
        functions: vec![FunctionDef {
            name: "make_result".to_string(),
            rust_path: "sample_core::make_result".to_string(),
            return_type: TypeRef::Named("QueryResult".to_string()),
            ..Default::default()
        }],
        ..Default::default()
    };
    MagnusBackend
        .generate_bindings(&api, &config.resolve().unwrap().remove(0))
        .unwrap()
        .into_iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .unwrap()
        .content
}

const CORE_LIB: &str = r#"
pub struct Document {
    pub content: String,
    pub tags: Vec<String>,
}

pub struct QueryResult {
    pub results: Vec<Document>,
    pub primary: Document,
    pub count: u64,
    pub summary: Option<String>,
}

pub fn make_result() -> QueryResult {
    QueryResult {
        results: vec![Document {
            content: "hello".to_string(),
            tags: vec!["a".to_string(), "b".to_string()],
        }],
        primary: Document {
            content: "primary".to_string(),
            tags: vec![],
        },
        count: 1,
        summary: Some("done".to_string()),
    }
}
"#;

const CHECK_RB: &str = r#"
require ARGV[0]

result = SampleCore.make_result
raise "count=#{result.count}" unless result.count == 1
raise "content=#{result.results.first.content.inspect}" unless result.results.first.content == "hello"
raise "summary=#{result.summary.inspect}" unless result.summary == "done"
raise "tags=#{result.results.first.tags.inspect}" unless result.results.first.tags == ["a", "b"]

# A mirrored wrapper has no setters and its Rust value never changes, so it is shared across reads.
raise "result.primary is rebuilt per read" unless result.primary.equal?(result.primary)
raise "a result element is rebuilt per read" unless result.results.first.equal?(result.results.first)

# A container of mirrors is mutable Ruby, so every read must hand back a fresh Array.
raise "result.results is shared across reads" if result.results.equal?(result.results)
copy = result.results
copy << :junk
copy[0] = nil
raise "appending to the returned array changed the document" unless result.results.length == 1
raise "replacing an element changed the document" unless result.results.first.content == "hello"

# A scalar keeps the plain getter, so it is rebuilt per read and never cached.
raise "a String getter was cached" if result.results.first.content.equal?(result.results.first.content)
raise "a Vec<String> getter was cached" if result.results.first.tags.equal?(result.results.first.tags)

# The cached objects are reachable only through the wrapped Rust struct, so a full GC (and a
# compacting pass where supported) must see them through DataTypeFunctions::mark. If they were
# unmarked the VALUE would dangle after this point.
copy = nil
first = nil
document = nil
GC.start
GC.compact if GC.respond_to?(:compact)
raise "result.primary did not survive GC" unless result.primary.equal?(result.primary)
raise "result.results did not survive GC" unless result.results.first.content == "hello"

puts "PASS: cached getters share wrappers and copy containers"
"#;

fn write_fixture(directory: &std::path::Path) {
    std::fs::create_dir_all(directory.join("src")).unwrap();
    std::fs::create_dir_all(directory.join("core/src")).unwrap();
    std::fs::write(directory.join("src/lib.rs"), generated_crate()).unwrap();
    std::fs::write(
        directory.join("Cargo.toml"),
        r#"[package]
name = "cached_value_fixture"
version = "0.1.0"
edition = "2024"

[lib]
crate-type = ["cdylib"]

[dependencies]
magnus = "0.10"
rb-sys = "0.9"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
sample-core = { path = "core" }

[workspace]
members = ["core"]
"#,
    )
    .unwrap();
    std::fs::write(
        directory.join("core/Cargo.toml"),
        r#"[package]
name = "sample-core"
version = "0.1.0"
edition = "2024"
"#,
    )
    .unwrap();
    std::fs::write(directory.join("core/src/lib.rs"), CORE_LIB).unwrap();
    std::fs::write(directory.join("check.rb"), CHECK_RB).unwrap();
    std::fs::write(directory.join("mise.toml"), "[tasks.build]\nrun = \"cargo build\"\n").unwrap();
    if cfg!(target_os = "macos") {
        std::fs::write(
            directory.join("build.rs"),
            "fn main() { println!(\"cargo:rustc-link-arg=-Wl,-undefined,dynamic_lookup\"); }",
        )
        .unwrap();
    }
}

#[test]
fn cached_getters_share_wrappers_and_copy_containers() {
    let Some(ruby_binary) = crate::test_support::toolchain::RUBY.open() else {
        return;
    };
    let fixture = tempfile::tempdir().unwrap();
    write_fixture(fixture.path());

    let mut command = crate::test_support::mise_task::mise_run(fixture.path(), "build");
    command
        .env("RUBY", &ruby_binary)
        .env("CARGO_INCREMENTAL", "0")
        .env("CARGO_TARGET_DIR", fixture.path().join("target"));
    // A Windows Ruby is a MinGW build, so the fixture must compile for the matching GNU target;
    // rb-sys refuses to generate bindings from MinGW headers for the MSVC host target.
    let target = crate::test_support::ruby_native::ruby_native_target(&ruby_binary);
    crate::test_support::ruby_native::configure_build_target(&mut command, target);
    let build = command.output().unwrap();
    assert!(
        build.status.success(),
        "generated binding must compile:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );

    let filename = if cfg!(target_os = "macos") {
        "libcached_value_fixture.dylib"
    } else if cfg!(target_os = "windows") {
        "cached_value_fixture.dll"
    } else {
        "libcached_value_fixture.so"
    };
    let extension_name = if cfg!(target_os = "macos") {
        "cached_value_fixture.bundle"
    } else {
        "cached_value_fixture.so"
    };
    let extension = fixture.path().join(extension_name);
    let artifact = crate::test_support::ruby_native::artifact_directory(&fixture.path().join("target"), target);
    std::fs::copy(artifact.join(filename), &extension).unwrap();

    let ruby = std::process::Command::new(ruby_binary)
        .arg(fixture.path().join("check.rb"))
        .arg(extension)
        .output()
        .unwrap();
    assert!(ruby.status.success(), "{}", String::from_utf8_lossy(&ruby.stderr));
    assert_eq!(
        String::from_utf8(ruby.stdout).unwrap().trim(),
        "PASS: cached getters share wrappers and copy containers"
    );
}
