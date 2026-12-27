//! `repeat` (#1263) and `follow_up` (#1264) for the Rust, C and Zig suites. Each generated test is
//! compiled and run against a stand-in binding that logs its calls.

use std::path::Path;
use std::process::Command;

use alef::core::config::NewAlefConfig;

const REPEAT: &str = r#"{"id":"reuses_config","description":"config is reused","repeat":3,
  "input":{"path":"a.txt","config":{"output_format":"markdown"}},
  "assertions":[{"type":"equals","field":"result","value":"stub text"}]}"#;

/// Only the follow-up steps assert anything.
const FOLLOW_UP: &str = r#"{"id":"drives_backend","description":"the registered backend is called",
  "call":"register_backend","input":{"name":"test-backend"},
  "follow_up":[
    {"call":"extract","input":{"path":"image.png","config":{"output_format":"plain"}},
     "assertions":[{"type":"equals","field":"result","value":"stub text"}]},
    {"call":"unregister_backend","input":{"name":"test-backend"}},
    {"call":"extract","input":{"path":"plain.txt","config":{"output_format":"plain"}},
     "assertions":[{"type":"equals","field":"result","value":"plain text"}]}
  ]}"#;

/// A visitor conversion, repeated and followed up.
const VISITOR: &str = r#"{"id":"visits_twice","description":"the visitor options are reused","repeat":2,
  "input":{"html":"page","options":{}},
  "visitor":{"callbacks":{"visit_link":{"action":"skip"}}},
  "follow_up":[{"call":"register_backend","input":{"name":"after"}}],
  "assertions":[{"type":"contains","field":"content","value":"page"}]}"#;

/// A call through an engine built from a config.
const ENGINE: &str = r#"{"id":"scrapes_twice","description":"the engine is reused","repeat":2,
  "preserve_input_urls":true,"input":{"url":"page.html"},
  "assertions":[{"type":"not_error"}]}"#;

const REPEAT_LOG: &str = "extract a.txt markdown\nextract a.txt markdown\nextract a.txt markdown\n";
const FOLLOW_UP_LOG: &str = "register test-backend\nextract image.png plain\nunregister test-backend\n\
                             extract plain.txt plain\n";

/// Generate the `language` suite for `fixture` into `directory/e2e/<language>`.
fn generate(directory: &Path, language: &str, fixture: &str, extract: &str, registry: &str) {
    let fixtures = directory.join("fixtures/contract");
    std::fs::create_dir_all(&fixtures).expect("fixtures directory");
    std::fs::write(fixtures.join("case.json"), fixture).expect("fixture");
    let call = |name: &str, argument: &str, extra: &str| {
        format!(
            r#"
[crates.e2e.calls.{name}]
function = "{name}"
result_var = "result"
returns_void = true

[[crates.e2e.calls.{name}.args]]
name = "{argument}"
field = "input.{argument}"
type = "string"

{extra}
"#
        )
    };
    // The Rust `extract` is async and its registry calls are not, so one test mixes both.
    let is_async = language == "rust";
    let extract_call = |table: &str| {
        format!(
            r#"
[{table}]
function = "extract"
result_var = "result"
result_is_simple = true
returns_result = true
async = {is_async}

[[{table}.args]]
name = "path"
field = "input.path"
type = "string"

[[{table}.args]]
name = "config"
field = "input.config"
type = "json_object"
owned = true

[{table}.overrides.{language}]
{extract}
"#
        )
    };
    // The C symbols carry the crate prefix.
    let registry_override = |name: &str| {
        let symbol = if language == "c" {
            format!("function = \"sample_{name}\"\n")
        } else {
            String::new()
        };
        format!("[crates.e2e.calls.{name}.overrides.{language}]\n{symbol}{registry}")
    };
    let config: NewAlefConfig = toml::from_str(&format!(
        r#"
[workspace]
languages = ["ffi", "{language}"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[crates.e2e]
fixtures = '{fixtures}'
output = "e2e"

[crates.e2e.packages.rust]
path = "../../sample"
{}{}{}{}"#,
        extract_call("crates.e2e.call"),
        extract_call("crates.e2e.calls.extract"),
        call("register_backend", "name", &registry_override("register_backend")),
        call("unregister_backend", "name", &registry_override("unregister_backend")),
        fixtures = directory.join("fixtures").display()
    ))
    .expect("config parses");
    let resolved = config.clone().resolve().expect("config resolves").remove(0);
    let e2e = config.crates[0].e2e.clone().expect("e2e config");
    let (files, error) = alef::e2e::generate_e2e(&resolved, &e2e, Some(&[language.to_string()]), &[], &[], &[], &[])
        .expect("generation succeeds");
    assert!(error.is_none(), "{language}: {error:?}");
    for file in files {
        let path = directory.join(&file.path);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
        std::fs::write(path, file.content).expect("generated file");
    }
}

fn write(directory: &Path, path: &str, content: &str) {
    let path = directory.join(path);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
    std::fs::write(path, content).expect("stand-in source");
}

/// Whether `tool` runs. A missing toolchain fails the test only when `required` is set.
fn available(tool: &str, version_argument: &str, required: &str) -> bool {
    let found = Command::new(tool)
        .arg(version_argument)
        .output()
        .is_ok_and(|output| output.status.success());
    assert!(
        found || std::env::var_os(required).is_none(),
        "{required} is set but {tool} is unavailable"
    );
    found
}

fn run(command: &mut Command, source: &Path) {
    let output = command.output().expect("run toolchain");
    assert!(
        output.status.success(),
        "{}\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
        std::fs::read_to_string(source).unwrap_or_default()
    );
}

const RUST_STUB: &str = r#"use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};

static REGISTERED: AtomicBool = AtomicBool::new(false);

fn log(line: String) {
    let path = std::env::var("ALEF_CALL_LOG").expect("log path");
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path).expect("log");
    writeln!(file, "{line}").expect("log line");
}

#[derive(serde::Deserialize)]
pub struct ExtractionConfig {
    output_format: String,
}

impl Clone for ExtractionConfig {
    fn clone(&self) -> Self {
        Self { output_format: self.output_format.clone() }
    }
}

pub fn register_backend(name: &str) {
    REGISTERED.store(true, Ordering::SeqCst);
    log(format!("register {name}"));
}

pub fn unregister_backend(name: &str) {
    REGISTERED.store(false, Ordering::SeqCst);
    log(format!("unregister {name}"));
}

pub async fn extract(path: &str, config: ExtractionConfig) -> Result<String, String> {
    log(format!("extract {path} {}", config.output_format));
    let registered = REGISTERED.load(Ordering::SeqCst);
    Ok(if registered || path == "a.txt" { "stub text" } else { "plain text" }.to_string())
}
"#;

fn run_rust(fixture: &str, expected_log: &str) {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    generate(root, "rust", fixture, r#"options_type = "ExtractionConfig""#, "");
    if !available("cargo", "--version", "ALEF_REQUIRE_RUST") {
        return;
    }
    write(
        root,
        "sample/Cargo.toml",
        "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\n\
         serde = { version = \"1\", features = [\"derive\"] }\n\n[workspace]\n",
    );
    write(root, "sample/src/lib.rs", RUST_STUB);
    let log = root.join("calls.log");
    let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join("e2e_repeat_follow_up_rust");
    run(
        Command::new("cargo")
            .args(["test", "--offline", "--quiet", "--tests"])
            .current_dir(root.join("e2e/rust"))
            .env("CARGO_TARGET_DIR", target)
            .env("RUSTFLAGS", "-D warnings")
            .env("ALEF_CALL_LOG", &log),
        &root.join("e2e/rust/tests/contract_test.rs"),
    );
    // The C stand-in writes in text mode, so Windows ends each line with `\r\n`. ~keep
    let logged = std::fs::read_to_string(log).expect("call log");
    assert_eq!(logged.replace("\r\n", "\n"), expected_log);
}

const C_HEADER: &str = r#"#ifndef SAMPLE_H
#define SAMPLE_H
#include <stdint.h>
typedef uint64_t SampleHandle;
typedef struct { int unused; } SampleContext;
typedef struct {
    int32_t (*visit_link)(const SampleContext*, void*, const char*, const char*, const char*, char**, size_t*);
} SampleVisitorCallbacks;
SampleHandle sample_visitor_create(const SampleVisitorCallbacks* callbacks);
void sample_visitor_free(SampleHandle visitor);
SampleHandle sample_conversion_options_from_json(const char* json);
void sample_conversion_options_free(SampleHandle options);
void sample_options_set_visitor(SampleHandle options, SampleHandle visitor);
SampleHandle sample_convert(const char* html, SampleHandle options);
char* sample_conversion_result_to_json(SampleHandle result);
void sample_conversion_result_free(SampleHandle result);
SampleHandle sample_crawl_config_from_json(const char* json);
void sample_crawl_config_free(SampleHandle config);
SampleHandle sample_create_engine(SampleHandle config);
void sample_crawl_engine_handle_free(SampleHandle engine);
SampleHandle sample_scrape(SampleHandle engine, const char* url);
void sample_scrape_result_free(SampleHandle result);
SampleHandle sample_extraction_config_from_json(const char* json);
void sample_extraction_config_free(SampleHandle config);
int32_t sample_register_backend(const char* name);
int32_t sample_unregister_backend(const char* name);
char* sample_extract(const char* path, const char* config);
SampleHandle sample_extract_handle(const char* path, SampleHandle config);
void sample_extraction_result_free(SampleHandle result);
void sample_free_string(char* value);
int32_t sample_last_error_code(void);
const char* sample_last_error_context(void);
#endif
"#;

/// Aborts at exit when a string, result or config is still allocated, or freed twice.
const C_STUB: &str = r#"#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "sample.h"

static int registered;
static int live;
static int results[64];
static char formats[64][32];
static uint64_t configs;

static void check_released(void) {
    if (live != 0) {
        fprintf(stderr, "%d allocations leaked\n", live);
        abort();
    }
}

static void track(void) {
    static int hooked;
    if (!hooked) atexit(check_released);
    hooked = 1;
}

static void record(const char* verb, const char* first, const char* second) {
    FILE* file = fopen(getenv("ALEF_CALL_LOG"), "a");
    fprintf(file, second ? "%s %s %s\n" : "%s %s\n", verb, first, second);
    fclose(file);
}

SampleHandle sample_extraction_config_from_json(const char* json) {
    track();
    configs++;
    live++;
    strcpy(formats[configs], strstr(json, "markdown") ? "markdown" : "plain");
    return configs;
}

void sample_extraction_config_free(SampleHandle config) { assert(config != 0); live--; }

int32_t sample_register_backend(const char* name) { registered = 1; record("register", name, NULL); return 0; }

int32_t sample_unregister_backend(const char* name) { registered = 0; record("unregister", name, NULL); return 0; }

static const char* text(const char* path) {
    return registered || strcmp(path, "a.txt") == 0 ? "stub text" : "plain text";
}

char* sample_extract(const char* path, const char* config) {
    record("extract", path, strstr(config, "markdown") ? "markdown" : "plain");
    track();
    live++;
    return strdup(text(path));
}

SampleHandle sample_extract_handle(const char* path, SampleHandle config) {
    static int next;
    record("extract", path, formats[config]);
    results[++next] = 1;
    live++;
    return (SampleHandle)next;
}

void sample_extraction_result_free(SampleHandle result) {
    assert(results[result] == 1);
    results[result] = 0;
    live--;
}

void sample_free_string(char* value) { free(value); live--; }

static SampleHandle allocate(void) {
    track();
    live++;
    return 1;
}

SampleHandle sample_visitor_create(const SampleVisitorCallbacks* callbacks) {
    assert(callbacks->visit_link != NULL);
    return allocate();
}
void sample_visitor_free(SampleHandle visitor) { live--; (void)visitor; }
SampleHandle sample_conversion_options_from_json(const char* json) { (void)json; return allocate(); }
void sample_conversion_options_free(SampleHandle options) { live--; (void)options; }
void sample_options_set_visitor(SampleHandle options, SampleHandle visitor) { assert(options && visitor); }
SampleHandle sample_convert(const char* html, SampleHandle options) {
    assert(options != 0);
    record("convert", html, NULL);
    return allocate();
}
char* sample_conversion_result_to_json(SampleHandle result) {
    (void)result;
    live++;
    return strdup("{\"content\":\"page\"}");
}
void sample_conversion_result_free(SampleHandle result) { live--; (void)result; }

SampleHandle sample_crawl_config_from_json(const char* json) { (void)json; return allocate(); }
void sample_crawl_config_free(SampleHandle config) { live--; (void)config; }
SampleHandle sample_create_engine(SampleHandle config) { (void)config; return allocate(); }
void sample_crawl_engine_handle_free(SampleHandle engine) { live--; (void)engine; }
SampleHandle sample_scrape(SampleHandle engine, const char* url) {
    assert(engine != 0);
    record("scrape", url, NULL);
    return allocate();
}
void sample_scrape_result_free(SampleHandle result) { live--; (void)result; }

int32_t sample_last_error_code(void) { return 0; }

const char* sample_last_error_context(void) { return ""; }
"#;

const C_RAW: &str = "function = \"sample_extract\"\nraw_c_result_type = \"char*\"\n\
                     options_type = \"ExtractionConfig\"";
const C_HANDLE: &str = "function = \"sample_extract_handle\"\nresult_type = \"ExtractionResult\"\n\
                        options_type = \"ExtractionConfig\"";

fn run_c(fixture: &str, extract: &str, expected_log: &str, test_file: &str) {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    generate(root, "c", fixture, extract, "raw_c_result_type = \"int32_t\"");
    if !available("cc", "--version", "ALEF_REQUIRE_C") {
        return;
    }
    write(root, "stub/sample.h", C_HEADER);
    write(root, "stub/sample.c", C_STUB);
    let suite = root.join("e2e/c");
    run(
        Command::new("cc")
            .args([
                "-std=c11",
                "-D_POSIX_C_SOURCE=200809L",
                "-Wall",
                "-Werror",
                "-Wno-unused-variable",
            ])
            .args(["-Wno-unused-function", "-I", "../../stub", "-I", "."])
            .args(["main.c", test_file, "../../stub/sample.c", "-o", "run_tests"])
            .current_dir(&suite),
        &suite.join(test_file),
    );
    let log = root.join("calls.log");
    run(
        Command::new(suite.join("run_tests")).env("ALEF_CALL_LOG", &log),
        &suite.join(test_file),
    );
    // The C stand-in writes in text mode, so Windows ends each line with `\r\n`. ~keep
    let logged = std::fs::read_to_string(log).expect("call log");
    assert_eq!(logged.replace("\r\n", "\n"), expected_log);
}

const ZIG_STUB: &str = r#"const std = @import("std");

extern "c" fn fopen(path: [*:0]const u8, mode: [*:0]const u8) ?*anyopaque;
extern "c" fn fputs(text: [*:0]const u8, file: *anyopaque) c_int;
extern "c" fn fclose(file: *anyopaque) c_int;

var registered = false;

fn record(comptime format: []const u8, values: anytype) void {
    var buffer: [256]u8 = undefined;
    const line = std.fmt.bufPrintSentinel(&buffer, format ++ "\n", values, 0) catch unreachable;
    const file = fopen(std.c.getenv("ALEF_CALL_LOG").?, "a").?;
    _ = fputs(line.ptr, file);
    _ = fclose(file);
}

pub fn register_backend(name: []const u8) error{OutOfMemory}!void {
    registered = true;
    record("register {s}", .{name});
}

pub fn unregister_backend(name: []const u8) error{OutOfMemory}!void {
    registered = false;
    record("unregister {s}", .{name});
}

pub fn extract(path: []const u8, config: []const u8) error{OutOfMemory}![]u8 {
    const format = if (std.mem.indexOf(u8, config, "markdown") != null) "markdown" else "plain";
    record("extract {s} {s}", .{ path, format });
    const known = registered or std.mem.eql(u8, path, "a.txt");
    return std.heap.c_allocator.dupe(u8, if (known) "stub text" else "plain text");
}

pub const Document = struct {
    pub fn free(_: *Document) void {
        record("free", .{});
    }
};

pub fn open(path: []const u8, _: []const u8) error{OutOfMemory}!Document {
    record("open {s}", .{path});
    return .{};
}

/// The C symbols a visitor test drives directly.
pub const c = struct {
    pub const SampleContext = extern struct { unused: c_int };
    pub const SampleVisitorCallbacks = extern struct { visit_link: ?*const anyopaque };

    pub fn sample_visitor_create(_: *const SampleVisitorCallbacks) u64 {
        return 1;
    }
    pub fn sample_visitor_free(_: u64) void {}
    pub fn sample_conversion_options_from_json(_: [*:0]const u8) u64 {
        return 2;
    }
    pub fn sample_conversion_options_free(_: u64) void {}
    pub fn sample_options_set_visitor(_: u64, _: u64) void {}
    pub fn sample_convert(html: [*:0]const u8, _: u64) u64 {
        record("convert {s}", .{std.mem.span(html)});
        return 3;
    }
    pub fn sample_conversion_result_to_json(_: u64) [*:0]const u8 {
        return "{\"content\":\"page\"}";
    }
    pub fn sample_conversion_result_free(_: u64) void {
        record("free", .{});
    }
    pub fn sample_free_string(_: [*:0]const u8) void {}
};
"#;

fn run_zig(fixture: &str, extract: &str, expected_log: &str) {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    generate(root, "zig", fixture, extract, "");
    if !available("zig", "version", "ALEF_REQUIRE_ZIG") {
        return;
    }
    write(root, "stub/sample.zig", ZIG_STUB);
    let suite = root.join("e2e/zig");
    let log = root.join("calls.log");
    run(
        Command::new("zig")
            .args(["test", "-lc", "--dep", "sample", "-Mroot=src/contract_test.zig"])
            .arg("-Msample=../../stub/sample.zig")
            .current_dir(&suite)
            .env("ALEF_CALL_LOG", &log),
        &suite.join("src/contract_test.zig"),
    );
    // The C stand-in writes in text mode, so Windows ends each line with `\r\n`. ~keep
    let logged = std::fs::read_to_string(log).expect("call log");
    assert_eq!(logged.replace("\r\n", "\n"), expected_log);
}

#[test]
fn rust_repeats_the_call_with_the_same_arguments() {
    run_rust(REPEAT, REPEAT_LOG);
}

#[test]
fn rust_runs_the_follow_up_calls_in_order() {
    run_rust(FOLLOW_UP, FOLLOW_UP_LOG);
}

#[test]
fn c_repeats_a_string_call_and_releases_every_result() {
    run_c(REPEAT, C_RAW, REPEAT_LOG, "test_contract.c");
}

#[test]
fn c_repeats_a_handle_call_and_releases_every_result() {
    let fixture = REPEAT.replace(
        r#"{"type":"equals","field":"result","value":"stub text"}"#,
        r#"{"type":"not_error"}"#,
    );
    run_c(&fixture, C_HANDLE, REPEAT_LOG, "test_contract.c");
}

#[test]
fn c_runs_the_follow_up_calls_in_order() {
    run_c(FOLLOW_UP, C_RAW, FOLLOW_UP_LOG, "test_contract.c");
}

#[test]
fn c_repeats_and_follows_up_a_visitor_call() {
    let visitor = "function = \"sample_convert\"\noptions_type = \"ConversionOptions\"\n\
                   result_type = \"ConversionResult\"";
    run_c(
        VISITOR,
        visitor,
        "convert page\nconvert page\nregister after\n",
        "test_visitor.c",
    );
}

#[test]
fn c_repeats_an_engine_factory_call() {
    let engine = "function = \"scrape\"\nc_engine_factory = \"CrawlConfig\"\nresult_type = \"ScrapeResult\"";
    run_c(
        ENGINE,
        engine,
        "scrape page.html\nscrape page.html\n",
        "test_contract.c",
    );
}

#[test]
fn zig_repeats_the_call_with_the_same_arguments() {
    run_zig(REPEAT, "", REPEAT_LOG);
}

#[test]
fn zig_runs_the_follow_up_calls_in_order() {
    run_zig(FOLLOW_UP, "", FOLLOW_UP_LOG);
}

#[test]
fn zig_releases_the_handle_each_repeated_call_returns() {
    let fixture = REPEAT.replace(
        r#"{"type":"equals","field":"result","value":"stub text"}"#,
        r#"{"type":"not_error"}"#,
    );
    // The last call's handle is discarded unasserted, so only the two earlier ones are freed.
    let expected = "open a.txt\nfree\nopen a.txt\nfree\nopen a.txt\n";
    run_zig(&fixture, "function = \"open\"", expected);
}

#[test]
fn zig_repeats_and_follows_up_a_visitor_call() {
    let visitor = "function = \"sample_convert\"\noptions_type = \"ConversionOptions\"\n\
                   result_type = \"ConversionResult\"";
    let expected = "convert page\nfree\nconvert page\nregister after\nfree\n";
    run_zig(VISITOR, visitor, expected);
}
