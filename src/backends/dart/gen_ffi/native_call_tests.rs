//! Runs a generated function-only `dart:ffi` package, without `build_runner`, against a C library
//! exporting the signatures the FFI crate exports for the same functions.

use std::path::Path;

use crate::core::config::{NewAlefConfig, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, FunctionDef, ParamDef, PrimitiveType, TypeRef};
use crate::test_support::toolchain;

const C_LIBRARY: &str = r#"
#include <inttypes.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

void demo_free_string(char *value) { free(value); }
int32_t demo_last_error_code(void) { return 0; }
const char *demo_last_error_context(void) { return NULL; }

int32_t demo_negate(int32_t flag) { return !flag; }
uint64_t demo_echo_wide(uint64_t value) { return value; }
uint64_t demo_pause(uint64_t millis) { return millis; }
char *demo_initial(const char *letter) { return strdup(letter); }

char *demo_describe(int32_t flag, int32_t maybe_flag, uint32_t small, int8_t tiny, uint64_t wide,
                    uintptr_t size, int64_t big, double ratio, uint64_t wait, const char *letter,
                    const char *note) {
    char number[32] = "nan";
    // Any NaN means absent; glibc prints its sign bit, which the FFI crate's `is_nan` ignores. ~keep
    if (!isnan(ratio)) snprintf(number, sizeof number, "%.1f", ratio);
    char *out = malloc(512);
    snprintf(out, 512,
             "%d %d %" PRIu32 " %d %" PRIu64 " %" PRIuPTR " %" PRId64 " %s %" PRIu64 " %s %s",
             flag, maybe_flag, small, tiny, wide, size, big, number, wait,
             letter ? letter : "-", note ? note : "-");
    return out;
}
"#;

const PROGRAM: &str = r#"
import 'package:demo/demo.dart';

void refused(void Function() call) {
  try {
    call();
    print('accepted');
  } on RangeError {
    print('refused');
  }
}

void main() {
  print(describe(true, false, 7, -3, BigInt.parse('18446744073709551614'), BigInt.from(9), -5, 1.5,
      const Duration(seconds: 2), 'x', 'hi'));
  print(describe(false, null, null, null, null, null, null, null, null, null, null));
  print(negate(false));
  print(echoWide((BigInt.one << 64) - BigInt.one));
  print(pause(const Duration(milliseconds: 40)).inMilliseconds);
  print(initial('z'));
  refused(() => describe(true, null, -1, null, null, null, null, null, null, null, null));
  refused(() => describe(true, null, 4294967295, null, null, null, null, null, null, null, null));
  refused(() => describe(true, null, null, 128, null, null, null, null, null, null, null));
  refused(() => describe(true, null, null, null, -BigInt.one, null, null, null, null, null, null));
  refused(() => describe(true, null, null, null, null, -BigInt.one, null, null, null, null, null));
  refused(() => pause(const Duration(milliseconds: -1)));
}
"#;

const EXPECTED: &str = "1 0 7 -3 18446744073709551614 9 -5 1.5 2000 x hi
0 -1 4294967295 127 18446744073709551615 18446744073709551615 9223372036854775807 nan \
18446744073709551615 - -
true
18446744073709551615
40
z
refused
refused
refused
refused
refused
refused
";

pub(super) fn parameter(name: &str, ty: TypeRef, optional: bool) -> ParamDef {
    ParamDef {
        name: name.to_string(),
        ty,
        optional,
        ..ParamDef::default()
    }
}

pub(super) fn function(name: &str, params: Vec<ParamDef>, return_type: TypeRef) -> FunctionDef {
    FunctionDef {
        name: name.to_string(),
        rust_path: format!("demo::{name}"),
        params,
        return_type,
        ..FunctionDef::default()
    }
}

fn api() -> ApiSurface {
    let primitive = TypeRef::Primitive;
    let optional = |name, ty| parameter(name, ty, true);
    let required = |name, ty| parameter(name, ty, false);
    ApiSurface {
        crate_name: "demo".to_string(),
        functions: vec![
            function(
                "describe",
                vec![
                    required("flag", primitive(PrimitiveType::Bool)),
                    optional("maybe_flag", primitive(PrimitiveType::Bool)),
                    optional("small", primitive(PrimitiveType::U32)),
                    optional("tiny", primitive(PrimitiveType::I8)),
                    optional("wide", primitive(PrimitiveType::U64)),
                    optional("size", primitive(PrimitiveType::Usize)),
                    optional("big", primitive(PrimitiveType::I64)),
                    optional("ratio", primitive(PrimitiveType::F64)),
                    optional("wait", TypeRef::Duration),
                    optional("letter", TypeRef::Char),
                    optional("note", TypeRef::String),
                ],
                TypeRef::String,
            ),
            function(
                "negate",
                vec![required("flag", primitive(PrimitiveType::Bool))],
                primitive(PrimitiveType::Bool),
            ),
            function(
                "echo_wide",
                vec![required("value", primitive(PrimitiveType::U64))],
                primitive(PrimitiveType::U64),
            ),
            function("pause", vec![required("wait", TypeRef::Duration)], TypeRef::Duration),
            FunctionDef {
                error_type: Some("DemoError".to_string()),
                ..function("initial", vec![required("letter", TypeRef::Char)], TypeRef::Char)
            },
        ],
        ..ApiSurface::default()
    }
}

pub(super) fn config() -> ResolvedCrateConfig {
    let parsed: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"dart\"]\n[[crates]]\nname = \"demo\"\n\
         sources = [\"src/lib.rs\"]\n[crates.dart]\nstyle = \"ffi\"\n",
    )
    .expect("parse Dart configuration");
    parsed.resolve().expect("resolve Dart configuration").remove(0)
}

pub(super) fn run(directory: &Path, program: &Path, args: &[&str]) -> String {
    let output = std::process::Command::new(program)
        .args(args)
        .current_dir(directory)
        .env("DEMO_LIB_DIR", directory)
        .output()
        .expect("run the command");
    assert!(
        output.status.success(),
        "{} {args:?}\n{}\n{}",
        program.display(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("utf-8 output")
}

/// Lay the generated files out as a package: the wrapper in `lib/`, the rest in `lib/src/`.
pub(super) fn write_sources(root: &Path, files: &[crate::core::backend::GeneratedFile]) {
    let library_directory = root.join("lib/src");
    std::fs::create_dir_all(&library_directory).expect("create lib/src");
    for file in files {
        let name = file.path.file_name().expect("file name");
        let source = file
            .content
            .replace("export 'demo_ffi.dart';", "export 'src/demo_ffi.dart';");
        let is_wrapper = source.contains("export 'src/demo_ffi.dart';");
        let directory = if is_wrapper {
            root.join("lib")
        } else {
            library_directory.clone()
        };
        std::fs::write(directory.join(name), source).expect("write generated Dart");
    }
}

#[test]
fn should_marshal_scalar_arguments_as_the_ffi_crate_reads_them() {
    if cfg!(windows) {
        return;
    }
    let Some(dart) = toolchain::DART.open() else { return };
    let config = config();
    let files = super::emit(&api(), &config).expect("emit dart:ffi");
    let package = tempfile::tempdir().expect("temp dir");
    let root = package.path();
    write_sources(root, &files);
    std::fs::write(
        root.join("pubspec.yaml"),
        "name: demo\nenvironment:\n  sdk: '>=3.5.0 <4.0.0'\ndependencies:\n  ffi: any\n",
    )
    .expect("write pubspec");
    std::fs::write(root.join("main.dart"), PROGRAM).expect("write program");
    std::fs::write(root.join("demo.c"), C_LIBRARY).expect("write C library");
    let library = format!(
        "{}{}{}",
        std::env::consts::DLL_PREFIX,
        config.ffi_lib_name(),
        std::env::consts::DLL_SUFFIX
    );
    run(root, Path::new("cc"), &["-shared", "-fPIC", "-o", &library, "demo.c"]);
    run(root, &dart, &["pub", "get"]);

    run(root, &dart, &["analyze", "--fatal-warnings", "lib", "main.dart"]);
    assert_eq!(run(root, &dart, &["run", "main.dart"]), EXPECTED);
}
