//! The Elixir, R, Dart, Rust, Zig and C halves of the authored stub return contract (#1403). Each
//! generated suite runs against a stand-in for the binding that calls the registered backend, and
//! against one that never does; both runs must unregister the backend. A missing toolchain skips a
//! run unless `ALEF_REQUIRE_<TOOL>` is set.

mod authored_stub_support;

use std::path::Path;
use std::process::Output;

#[cfg(unix)]
use authored_stub_support::generate_files;
use authored_stub_support::{RECEIPT, available, generate, generate_for, receipt_methods, run, write};

const RECEIPT_TEXT: &str = "receipt from the stub";

/// A follow-up call registers a second backend of the same trait, and the extraction reads it.
const TWO_BACKENDS: &str = r#"{"id":"invokes_backend","description":"the second backend is called",
  "call":"register_backend",
  "input":{"backend":{"name":"test-backend","supports_language":true,"process_image":{"content":"first"}}},
  "follow_up":[
    {"call":"register_backend","input":{"backend":{"name":"second-backend","supports_language":true,
      "process_image":{"content":"receipt from the stub"}}}},
    {"call":"extract","input":{"path":"page.png"},
     "assertions":[{"type":"equals","value":"receipt from the stub"}]}]}"#;

/// The run passes against a binding that calls the backend, fails against one that never does,
/// and unregisters the backend either way.
fn assert_receipt_and_teardown(tool: &str, source: &str, outcome: impl Fn(&Path, bool) -> Output) {
    for calls_backend in [true, false] {
        let directory = tempfile::tempdir().expect("tempdir");
        let output = outcome(directory.path(), calls_backend);
        let report = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.status.success(), calls_backend, "{tool}\n{report}\n{source}");
        assert!(
            report.contains("unregistered test-backend"),
            "{tool}\n{report}\n{source}"
        );
        if !calls_backend {
            assert!(report.contains(RECEIPT_TEXT), "{tool}\n{report}\n{source}");
        }
    }
}

#[test]
fn elixir_stub_returns_the_authored_receipt() {
    assert_elixir_receipt(RECEIPT);
}

#[test]
fn elixir_steps_that_register_get_stubs_of_their_own() {
    assert_elixir_receipt(TWO_BACKENDS);
}

fn assert_elixir_receipt(fixture: &str) {
    let source = generate_for("elixir", "contract_test.exs", fixture, receipt_methods(), &[]);
    if !available("elixir", &["--version"]) {
        return;
    }
    assert_receipt_and_teardown("elixir", &source, |root, calls_backend| {
        let body = if calls_backend {
            "    send(:persistent_term.get(:backend), {:trait_call, :process_image, %{\"image\" => \"\"}, self()})\n\
             receive do\n      {:reply, json} -> JSON.decode!(json)[\"content\"]\n    after\n      5000 -> \"no reply\"\n\
             end\n"
        } else {
            "    \"plain text\"\n"
        };
        write(
            root,
            "sample.exs",
            &format!(
                "defmodule Jason do\n  def encode!(value), do: JSON.encode!(value)\nend\n\
                 defmodule Sample.Native do\n  def complete_trait_call(caller, json), do: send(caller, {{:reply, json}})\nend\n\
                 defmodule Sample do\n  def register_backend(pid, _name, _methods), do: :persistent_term.put(:backend, pid)\n\
                 def unregister_backend(name), do: IO.puts(\"unregistered #{{name}}\")\n\
                 def extract(_path) do\n{body}  end\nend\n"
            ),
        );
        write(root, "contract_test.exs", &source);
        // `elixir.bat` on Windows rejects quoted arguments, so the runner is a file. ~keep
        write(
            root,
            "runner.exs",
            "ExUnit.start(autorun: false)\nCode.require_file(\"contract_test.exs\")\n\
             if ExUnit.run().failures > 0, do: System.halt(1)\n",
        );
        run(root, "elixir", &["-r", "sample.exs", "runner.exs"])
    });
}

#[test]
fn r_stub_returns_the_authored_receipt() {
    let source = generate("r", "test_contract.R");
    if !available("rscript", &["--version"]) {
        return;
    }
    assert_receipt_and_teardown("rscript", &source, |root, calls_backend| {
        // The stand-in reads the one field it needs, so the run needs no R packages. ~keep
        let body = if calls_backend {
            "sub('.*\"content\":\"([^\"]*)\".*', '\\\\1', registry$backend$process_image(raw()))"
        } else {
            "'plain text'"
        };
        // `test_that` runs its code as a function body, so `on.exit` inside it behaves as under
        // testthat. ~keep
        let harness = format!(
            "registry <- new.env()\nfailed <- FALSE\n\
             register_backend <- function(backend) registry$backend <- backend\n\
             unregister_backend <- function(name) cat('unregistered', name, '\\n')\n\
             extract <- function(path) {body}\n\
             expect_equal <- function(actual, expected) if (!identical(actual, expected)) \
             stop('expected ', expected, ', got ', actual)\n\
             test_that <- function(description, code) {{\n  run <- function() NULL\n  body(run) <- substitute(code)\n\
             environment(run) <- new.env(parent = globalenv())\n\
             tryCatch(run(), error = function(e) {{ failed <<- TRUE; message(conditionMessage(e)) }})\n}}\n\
             source('test_contract.R')\nquit(status = if (failed) 1 else 0)\n"
        );
        write(root, "harness.R", &harness);
        write(root, "test_contract.R", &source);
        run(root, "Rscript", &["harness.R"])
    });
}

const DART_TEST_PACKAGE: &str = r#"import 'dart:async';
import 'dart:io';

final _setUps = <Future<void> Function()>[];
final _tearDowns = <FutureOr<void> Function()>[];

void setUpAll(Future<void> Function() body) => _setUps.add(body);
void tearDownAll(Future<void> Function() body) {}
void addTearDown(FutureOr<void> Function() body) => _tearDowns.add(body);

Future<void> test(String description, Future<void> Function() body) async {
  try {
    for (final setUp in _setUps) {
      await setUp();
    }
    await body();
  } catch (error) {
    print(error);
    exitCode = 1;
  } finally {
    for (final tearDown in _tearDowns.reversed) {
      await tearDown();
    }
  }
}

Object equals(Object expected) => expected;

void expect(Object? actual, Object expected) {
  if (actual != expected) throw StateError('expected $expected, got $actual');
}
"#;

#[test]
fn dart_stub_returns_the_authored_receipt() {
    let source = generate("dart", "contract_test.dart");
    if !available("dart", &["--version"]) {
        return;
    }
    assert_receipt_and_teardown("dart", &source, |root, calls_backend| {
        let body = if calls_backend {
            "(await _backend!.processImage(Uint8List(0))).content"
        } else {
            "'plain text'"
        };
        let sample = format!(
            r#"import 'dart:convert';
import 'dart:typed_data';

class RustLib {{
  static Future<void> init() async {{}}
  static void dispose() {{}}
}}

class Document {{
  Document(this.content);
  final String content;
}}

Future<Document> createDocumentFromJson({{required String json}}) async =>
    Document(jsonDecode(json)['content'] as String);

abstract class Backend {{
  Future<bool> supportsLanguage(String language);
  Future<Document> processImage(Uint8List image);
}}

class BackendDartImpl {{
  BackendDartImpl(this.processImage);
  final Future<Document> Function(Uint8List) processImage;
}}

Future<BackendDartImpl> createBackendDartImpl({{
  required String pluginName,
  required String pluginVersion,
  required Future<bool> Function(String) supportsLanguage,
  required Future<Document> Function(Uint8List) processImage,
}}) async => BackendDartImpl(processImage);

BackendDartImpl? _backend;

class SampleBridge {{
  static Future<void> registerBackend(BackendDartImpl backend) async => _backend = backend;
  static void unregisterBackend(String name) => print('unregistered $name');
  static Future<String> extract(String path) async => {body};
}}
"#
        );
        write(root, "test/lib/test.dart", DART_TEST_PACKAGE);
        write(root, "sample/lib/sample.dart", &sample);
        write(
            root,
            ".dart_tool/package_config.json",
            r#"{"configVersion":2,"packages":[
  {"name":"test","rootUri":"../test","packageUri":"lib/","languageVersion":"3.0"},
  {"name":"sample","rootUri":"../sample","packageUri":"lib/","languageVersion":"3.0"}
]}"#,
        );
        write(root, "contract_test.dart", &source);
        run(
            root,
            "dart",
            &["--packages=.dart_tool/package_config.json", "contract_test.dart"],
        )
    });
}

#[test]
fn rust_stub_returns_the_authored_receipt() {
    let source = generate("rust", "contract_test.rs");
    if !available("cargo", &["--version"]) {
        return;
    }
    let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join("authored-rust-stub");
    assert_receipt_and_teardown("cargo", &source, |root, calls_backend| {
        let body = if calls_backend {
            "REGISTRY.lock().unwrap()[0].process_image(Vec::new()).content"
        } else {
            "\"plain text\".to_string()"
        };
        write(
            root,
            "Cargo.toml",
            "[package]\nname = \"sample\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\
             [dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\n\
             [dev-dependencies]\nserde_json = \"1\"\n[workspace]\n",
        );
        write(
            root,
            "src/lib.rs",
            &format!(
                r#"use std::sync::{{Arc, Mutex}};

#[derive(serde::Deserialize, Default)]
#[serde(default)]
pub struct Document {{
    pub content: String,
}}

pub trait Plugin: Send + Sync {{
    fn name(&self) -> &str;
}}

pub trait Backend: Plugin {{
    fn supports_language(&self, _language: String) -> bool {{
        false
    }}
    fn process_image(&self, image: Vec<u8>) -> Document;
}}

static REGISTRY: Mutex<Vec<Arc<dyn Backend>>> = Mutex::new(Vec::new());

pub fn register_backend(backend: Arc<dyn Backend>) -> Result<(), String> {{
    REGISTRY.lock().unwrap().push(backend);
    Ok(())
}}

pub fn extract(_path: &str) -> String {{
    {body}
}}

pub mod plugins {{
    pub fn unregister_backend(name: &str) -> Result<(), String> {{
        println!("unregistered {{name}}");
        Ok(())
    }}
}}
"#
            ),
        );
        write(root, "tests/contract_test.rs", &source);
        let target = target.join(calls_backend.to_string());
        let target = target.to_str().expect("utf-8 target directory");
        run(
            root,
            "cargo",
            &["test", "--offline", "--target-dir", target, "--", "--nocapture"],
        )
    });
}

#[test]
fn zig_stub_returns_the_authored_receipt() {
    let source = generate("zig", "contract_test.zig");
    if !available("zig", &["version"]) {
        return;
    }
    assert_receipt_and_teardown("zig", &source, |root, calls_backend| {
        let body = if calls_backend {
            "const json = std.mem.span(process.?(context));\n    \
             const start = std.mem.indexOf(u8, json, \":\\\"\").? + 2;\n    \
             return json[start .. std.mem.indexOfPos(u8, json, start, \"\\\"\").?];"
        } else {
            "return \"plain text\";"
        };
        write(
            root,
            "sample.zig",
            &format!(
                r#"const std = @import("std");

pub const VTable = struct {{ process_image: *const fn (*anyopaque) [*c]const u8 }};
var process: ?*const fn (*anyopaque) [*c]const u8 = null;
var context: *anyopaque = undefined;

pub fn make_backend_vtable(comptime T: type, instance: *T) VTable {{
    _ = instance;
    const Thunk = struct {{
        fn process_image(data: *anyopaque) [*c]const u8 {{
            return T.process_image(@ptrCast(@alignCast(data)), "");
        }}
    }};
    return .{{ .process_image = Thunk.process_image }};
}}

pub fn register_backend(name: [*c]const u8, vtable: VTable, data: *anyopaque, out_error: ?*?[*c]u8) i32 {{
    _ = name;
    _ = out_error;
    process = vtable.process_image;
    context = data;
    return 0;
}}

pub fn _free_string(ptr: [*c]u8) void {{
    _ = ptr;
}}

pub fn unregister_backend(name: [*c]const u8) error{{Declined}}!void {{
    std.debug.print("unregistered {{s}}\n", .{{std.mem.span(name)}});
}}

pub fn extract(path: []const u8) error{{Declined}}![]const u8 {{
    _ = path;
    {body}
}}
"#
            ),
        );
        write(root, "contract_test.zig", &source);
        run(
            root,
            "zig",
            &[
                "test",
                "--dep",
                "sample",
                "-Mroot=contract_test.zig",
                "-Msample=sample.zig",
            ],
        )
    });
}

#[cfg(unix)]
const C_HEADER: &str = r#"#include <stddef.h>
#include <stdint.h>

typedef struct SampleBackendVTable {
    size_t struct_size;
    int32_t (*name_fn)(const void *, char **, char **);
    int32_t (*version_fn)(const void *, char **, char **);
    int32_t (*initialize_fn)(const void *, char **);
    int32_t (*shutdown_fn)(const void *, char **);
    int32_t (*supports_language)(const void *, const char *);
    int32_t (*process_image)(const void *, const uint8_t *, size_t, char **, char **);
    void (*free_string)(char *);
} SampleBackendVTable;

int32_t sample_register_backend(const char *name, const SampleBackendVTable *vtable, const void *user_data,
                                char **out_error);
int32_t sample_unregister_backend(const char *name, char **out_error);
char *sample_extract(const char *path);
void sample_free_string(char *value);
"#;

#[test]
#[cfg(unix)]
fn c_stub_returns_the_authored_receipt() {
    assert_c_receipt(RECEIPT);
}

#[test]
#[cfg(unix)]
fn c_steps_that_register_get_stubs_of_their_own() {
    assert_c_receipt(TWO_BACKENDS);
}

#[cfg(unix)]
fn assert_c_receipt(fixture: &str) {
    let files = generate_files("c", fixture, receipt_methods(), &[]);
    let source = files
        .iter()
        .find(|(path, _)| path.ends_with("test_contract.c"))
        .expect("C test file")
        .1
        .clone();
    if !available("cc", &["--version"]) {
        return;
    }
    assert_receipt_and_teardown("cc", &source, |root, calls_backend| {
        // The stand-in returns the JSON text of the stub's document, which the suite compares
        // with the receipt, so the calling variant unwraps its one field. ~keep
        let body = if calls_backend {
            "    char *json = NULL;\n    char *error = NULL;\n    \
             registered->process_image(NULL, NULL, 0, &json, &error);\n    \
             char *start = strstr(json, \":\\\"\") + 2;\n    *strchr(start, '\"') = '\\0';\n    \
             char *content = strdup(start);\n    registered->free_string(json);\n    return content;\n"
        } else {
            "    return strdup(\"plain text\");\n"
        };
        for (path, content) in &files {
            if let Some(name) = path.file_name().and_then(|name| name.to_str())
                && matches!(name, "test_contract.c" | "test_runner.h" | "main.c")
            {
                write(root, name, content);
            }
        }
        write(root, "sample.h", C_HEADER);
        write(
            root,
            "sample.c",
            &format!(
                "#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n#include \"sample.h\"\n\
                 static const SampleBackendVTable *registered;\n\
                 int32_t sample_register_backend(const char *name, const SampleBackendVTable *vtable, \
                 const void *user_data, char **out_error) {{\n    (void)name;\n    (void)user_data;\n    \
                 (void)out_error;\n    registered = vtable;\n    return 0;\n}}\n\
                 int32_t sample_unregister_backend(const char *name, char **out_error) {{\n    (void)out_error;\n    \
                 fprintf(stderr, \"unregistered %s\\n\", name);\n    return 0;\n}}\n\
                 char *sample_extract(const char *path) {{\n    (void)path;\n{body}}}\n\
                 void sample_free_string(char *value) {{\n    free(value);\n}}\n"
            ),
        );
        let compiled = run(
            root,
            "cc",
            &[
                "-std=c11",
                "-D_DEFAULT_SOURCE",
                "-Werror=incompatible-pointer-types",
                "-o",
                "suite",
                "main.c",
                "test_contract.c",
                "sample.c",
            ],
        );
        assert!(
            compiled.status.success(),
            "{}\n{source}",
            String::from_utf8_lossy(&compiled.stderr)
        );
        std::process::Command::new(root.join("suite"))
            .current_dir(root)
            .output()
            .expect("run the C suite")
    });
}
