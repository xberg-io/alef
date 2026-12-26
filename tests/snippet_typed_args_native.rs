//! The C and Zig snippets for calls taking enums and configs compile against the generated bindings
//! and pass the values through, and the C FFI trait bridge takes a bare enum name from its host.

#[path = "support/ffi_fixture.rs"]
mod ffi_fixture;

use alef::backends::ffi::FfiBackend;
use alef::backends::zig::ZigBackend;
use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig};
use alef::e2e::codegen::E2eCodegen;
use alef::e2e::codegen::c::CCodegen;
use alef::e2e::codegen::zig::ZigE2eCodegen;
use alef::e2e::fixture::Fixture;
use ffi_fixture::{run, run_c_consumer, write};
use std::process::Command;

const CORE: &str = r#"
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Debug, thiserror::Error)]
pub enum SampleError {
    #[error("invalid: {0}")]
    Invalid(String),
}

#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EmbedRole {
    #[default]
    Query,
    Document,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct EmbeddingConfig {
    pub model: String,
}

pub fn embed_texts(texts: Vec<String>, config: EmbeddingConfig, role: EmbedRole) -> Result<Vec<String>, SampleError> {
    println!("embed {role:?} {}", config.model);
    Ok(texts)
}

pub fn rerank(query: String, config: EmbeddingConfig) -> Result<Vec<String>, SampleError> {
    println!("rerank {query} {}", config.model);
    Ok(vec![query])
}

pub fn clear_engine_caches() -> u64 {
    println!("cleared");
    7
}

#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum ProcessingStage {
    #[default]
    Early,
    Middle,
}

pub trait PostProcessor: Send + Sync {
    fn processing_stage(&self) -> ProcessingStage;
}

pub struct ProcessorRegistry {
    items: Vec<Arc<dyn PostProcessor>>,
}

impl ProcessorRegistry {
    pub fn register(&mut self, processor: Arc<dyn PostProcessor>) -> Result<(), SampleError> {
        self.items.push(processor);
        Ok(())
    }

    pub fn remove(&mut self, _name: &str) -> Result<(), SampleError> {
        Ok(())
    }
}

static REGISTRY: Mutex<ProcessorRegistry> = Mutex::new(ProcessorRegistry { items: Vec::new() });

pub struct Shared;

impl Shared {
    pub fn write(&self) -> MutexGuard<'static, ProcessorRegistry> {
        REGISTRY.lock().unwrap()
    }
}

pub fn registry() -> Shared {
    Shared
}

pub fn processor_stages() -> Vec<String> {
    let registry = REGISTRY.lock().unwrap();
    registry.items.iter().map(|p| format!("{:?}", p.processing_stage())).collect()
}
"#;

const ALEF_TOML: &str = r#"
[workspace]
languages = ["ffi", "zig"]

[[crates]]
name = "sample-core"
sources = ["crates/sample-core/src/lib.rs"]
error_type = "SampleError"

[crates.ffi]
prefix = "sample"
exclude_types = ["ProcessorRegistry", "Shared"]
exclude_functions = ["registry"]

[[crates.trait_bridges]]
trait_name = "PostProcessor"
register_fn = "register_post_processor"
registry_getter = "sample_core::registry"

[crates.e2e]
fixtures = "fixtures"
output = "e2e"

[crates.e2e.call]
function = "clear_engine_caches"

[crates.e2e.calls.embed_texts]
function = "embed_texts"
args = [
  { name = "texts", field = "input.texts", type = "json_object" },
  { name = "config", field = "input.config", type = "json_object" },
  { name = "role", field = "input.role", type = "json_object" },
]

[crates.e2e.calls.rerank]
function = "rerank"
args = [
  { name = "query", field = "input.query", type = "string" },
  { name = "config", field = "input.config", type = "json_object" },
]

[crates.e2e.calls.clear_engine_caches]
function = "clear_engine_caches"

[crates.e2e.calls.clear_engine_caches.overrides.c]
raw_c_result_type = "uint64_t"
"#;

const BRIDGE_CONSUMER: &str = r#"
// `strdup` is POSIX, which `-std=c11` hides on Linux.
#define _POSIX_C_SOURCE 200809L
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "sample.h"

static int32_t stage(const void *user_data, char **out_result, char **out_error) {
    (void)out_error;
    *out_result = strdup((const char *)user_data);
    return 0;
}

static void release(char *value) { free(value); }

int main(void) {
    const char *names[] = {"Middle", "\"Middle\""};
    SamplePostProcessorVTable vtable = {0};
    vtable.struct_size = sizeof(vtable);
    vtable.processing_stage = stage;
    vtable.free_string = release;
    for (int i = 0; i < 2; i++) {
        char *error = NULL;
        if (sample_register_post_processor(i ? "quoted" : "bare", &vtable, names[i], &error) != 0) {
            return 1;
        }
    }
    char *stages = sample_processor_stages();
    printf("%s\n", stages);
    sample_free_string(stages);
    return 0;
}
"#;

const ZIG_BUILD: &str = r#"const std = @import("std");

pub fn build(b: *std.Build) void {
    const target = b.standardTargetOptions(.{});
    const optimize = b.standardOptimizeOption(.{});
    const translate_c = b.addTranslateC(.{
        .root_source_file = b.path("sample.h"),
        .target = target,
        .optimize = optimize,
    });
    const binding = b.createModule(.{
        .root_source_file = b.path("binding.zig"),
        .target = target,
        .optimize = optimize,
        .link_libc = true,
    });
    binding.addImport("c", translate_c.createModule());
    binding.addLibraryPath(.{ .cwd_relative = "@LIBRARY_DIR@" });
    binding.addRPath(.{ .cwd_relative = "@LIBRARY_DIR@" });
    binding.linkSystemLibrary("sample_ffi", .{});
    const root = b.createModule(.{
        .root_source_file = b.path("snippet.zig"),
        .target = target,
        .optimize = optimize,
        .link_libc = true,
    });
    root.addImport("@MODULE@", binding);
    const probe = b.addExecutable(.{ .name = "probe", .root_module = root });
    b.step("run", "Run the snippet").dependOn(&b.addRunArtifact(probe).step);
}
"#;

fn fixture(id: &str, input: serde_json::Value) -> Fixture {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "description": id,
        "call": id,
        "input": input,
        "docs": {"topic": "guides"}
    }))
    .expect("fixture")
}

#[test]
#[ignore = "requires Cargo FFI dependencies, a C compiler and Zig"]
fn should_run_typed_snippets_and_accept_bare_enum_names() {
    let directory = tempfile::tempdir().expect("native fixture");
    let native = ffi_fixture::Fixture::new(
        directory.path(),
        CORE,
        "serde = { version = \"1\", features = [\"derive\"] }\nthiserror = \"2\"\n",
        ALEF_TOML,
    );
    native.generate(Language::Ffi, &FfiBackend);
    let library_dir = native.build_ffi("snippet-typed-args-probe");
    // The library's install name and the Zig binding both say `sample_ffi`, whatever Cargo called
    // the artifact.
    let artifact = |name| format!("{}{name}{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX);
    std::fs::copy(
        library_dir.join(artifact("sample_core_ffi")),
        library_dir.join(artifact("sample_ffi")),
    )
    .expect("name the library as its consumers do");

    let stages = run_c_consumer(&native, &library_dir, "sample_ffi", BRIDGE_CONSUMER);
    assert_eq!(stages.trim(), r#"["Middle","Middle"]"#);

    let raw: NewAlefConfig = toml::from_str(ALEF_TOML).expect("configuration");
    let e2e = raw.crates[0].e2e.clone().expect("e2e configuration");
    let api = &native.api;
    let binding = ZigBackend
        .generate_bindings(api, &native.config)
        .expect("generates Zig")
        .into_iter()
        .find(|file| file.path.ends_with("sample_core.zig"))
        .expect("Zig binding");

    let config = serde_json::json!({"model": "m"});
    let cases = [
        (
            fixture(
                "embed_texts",
                serde_json::json!({"texts": ["a"], "config": config, "role": "document"}),
            ),
            "embed Document m",
        ),
        (
            fixture("rerank", serde_json::json!({"query": "q", "config": config})),
            "rerank q m",
        ),
        (fixture("clear_engine_caches", serde_json::json!({})), "cleared"),
    ];
    for (case, expected) in cases {
        let render = |codegen: &dyn E2eCodegen| {
            codegen
                .render_snippet_body_with_functions(
                    &case,
                    &e2e,
                    &native.config,
                    &api.types,
                    &api.enums,
                    &api.functions,
                    &api.errors,
                )
                .unwrap_or_else(|error| panic!("{}: {error:#}", case.id))
        };

        let c = render(&CCodegen);
        let output = run_c_consumer(&native, &library_dir, "sample_ffi", &c);
        assert!(output.contains(expected), "{output}\n{c}");

        let zig = render(&ZigE2eCodegen);
        let project = directory.path().join("zig").join(&case.id);
        write(&project.join("snippet.zig"), &zig);
        write(&project.join("binding.zig"), &binding.content);
        std::fs::copy(native.header_path(), project.join("sample.h")).expect("copy C header");
        let module = zig
            .lines()
            .find_map(|line| line.split_once("@import(\"").filter(|_| !line.contains("\"std\"")))
            .and_then(|(_, rest)| rest.split_once('"'))
            .map(|(module, _)| module)
            .expect("the snippet imports the binding");
        let build = ZIG_BUILD
            .replace("@MODULE@", module)
            .replace("@LIBRARY_DIR@", &library_dir.display().to_string());
        write(&project.join("build.zig"), &build);
        let output = run(Command::new("zig")
            .args(["build", "run"])
            .current_dir(&project)
            .env("DYLD_LIBRARY_PATH", &library_dir)
            .env("LD_LIBRARY_PATH", &library_dir));
        assert!(output.contains(expected), "{output}\n{zig}");
    }
}
