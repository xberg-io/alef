//! Runs a generated `dart:ffi` package against a C library taking lists, maps, structs, enums and
//! bytes as the FFI crate takes them, and checks the text the library received.

use std::path::Path;

use crate::core::ir::{ApiSurface, EnumDef, EnumVariant, FieldDef, FunctionDef, PrimitiveType, TypeDef, TypeRef};
use crate::core::template_versions::pub_dev;
use crate::test_support::toolchain;

use super::native_call_tests::{config, function, parameter, run, write_sources};

const C_LIBRARY: &str = r#"
#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int32_t error_code = 0;
static char *stored[64];
static uint32_t live_handles = 0;
static uint64_t next_handle = 0;

void demo_free_string(char *value) { free(value); }
int32_t demo_last_error_code(void) { return error_code; }
const char *demo_last_error_context(void) { return error_code ? "rejected" : NULL; }

uint64_t demo_settings_from_json(const char *json) {
    error_code = 0;
    if (strstr(json, "\"name\":\"bad\"")) { error_code = 3; return 0; }
    stored[++next_handle] = strdup(json);
    live_handles++;
    return next_handle;
}
void demo_settings_free(uint64_t handle) {
    free(stored[handle]);
    stored[handle] = NULL;
    live_handles--;
}
uint32_t demo_live(void) { return live_handles; }

char *demo_describe(const char *names, const char *ids, const char *counts, uint64_t settings, uint64_t extra,
                    int32_t mode, int32_t fallback, const uint8_t *data, uintptr_t data_len,
                    const uint8_t *more, uintptr_t more_len, const char *ratios) {
    error_code = 0;
    char *out = malloc(4096);
    int used = snprintf(out, 4096, "%s\n%s\n%s\n%s\n%s\n%d %d\n", names, ids ? ids : "-", counts, stored[settings],
                        extra ? stored[extra] : "-", mode, fallback);
    for (uintptr_t i = 0; i < data_len; i++) used += snprintf(out + used, 4096 - used, "%d,", data[i]);
    snprintf(out + used, 4096 - used, " %s %" PRIuPTR " %s", more ? "set" : "null", more_len, ratios);
    return out;
}
char *demo_reject(const char *names) { error_code = 2; return NULL; }
void demo_notify(const char *names) { error_code = strcmp(names, "[]") ? 0 : 4; }
"#;

const PROGRAM: &str = r#"
import 'dart:typed_data';

import 'package:demo/demo.dart';

void failed(void Function() call) {
  try {
    call();
    print('accepted');
  } on StateError catch (error) {
    print(error.message);
  }
}

void main() {
  final settings = Settings(
    name: 'a "quoted" \$name',
    maxSize: BigInt.parse('18446744073709551615'),
    wait: const Duration(milliseconds: 1500),
    mode: Mode.slow,
    child: const Child(displayName: 'kid'),
    weights: {7: 0.5},
    note: null,
  );
  print(describe(['a', 'b'], [BigInt.one, BigInt.two], {'x': -1}, settings, null, Mode.slow, null,
      Uint8List.fromList([1, 2, 255]), null, [1.5]));
  print(describe([], null, {}, settings.copyWith(child: null, note: 'n'), settings, Mode.fast, Mode.slow,
      Uint8List(0), Uint8List(0), []));
  failed(() => reject(['a']));
  failed(() => notify([]));
  notify(['a']);
  failed(() => describe([], null, {}, settings, settings.copyWith(name: 'bad'), Mode.fast, null, Uint8List(0),
      null, []));
  print(live());
}
"#;

const FIRST_SETTINGS: &str = concat!(
    r#"{"name":"a \"quoted\" $name","max_size":18446744073709551615,"wait":{"secs":1,"nanos":500000000},"#,
    r#""mode":"slow-mode","child":{"displayName":"kid"},"weights":{"7":0.5},"note":null}"#
);

fn expected() -> String {
    let second = FIRST_SETTINGS
        .replace(r#"{"displayName":"kid"}"#, "null")
        .replace(r#""note":null"#, r#""note":"n""#);
    format!(
        "[\"a\",\"b\"]\n[1,2]\n{{\"x\":-1}}\n{FIRST_SETTINGS}\n-\n1 -1\n1,2,255, null 0 [1.5]\n\
         []\n-\n{{}}\n{second}\n{FIRST_SETTINGS}\n0 1\n set 0 []\n\
         rejected\nrejected\nrejected\n0\n"
    )
}

pub(super) fn field(name: &str, ty: TypeRef, optional: bool) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        optional,
        ..FieldDef::default()
    }
}

pub(super) fn structure(name: &str, rename_all: Option<&str>, fields: Vec<FieldDef>) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("demo::{name}"),
        fields,
        has_serde: true,
        serde_rename_all: rename_all.map(str::to_string),
        ..TypeDef::default()
    }
}

fn api() -> ApiSurface {
    let named = |name: &str| TypeRef::Named(name.to_string());
    let list = |ty| TypeRef::Vec(Box::new(ty));
    let map = |key, value| TypeRef::Map(Box::new(key), Box::new(value));
    let primitive = TypeRef::Primitive;
    let variant = |name: &str, rename: Option<&str>| EnumVariant {
        name: name.to_string(),
        serde_rename: rename.map(str::to_string),
        ..EnumVariant::default()
    };
    let required = |name, ty| parameter(name, ty, false);
    let optional = |name, ty| parameter(name, ty, true);
    let names = || required("names", list(TypeRef::String));
    ApiSurface {
        crate_name: "demo".to_string(),
        types: vec![
            structure(
                "Settings",
                None,
                vec![
                    field("name", TypeRef::String, false),
                    field("max_size", primitive(PrimitiveType::U64), false),
                    field("wait", TypeRef::Duration, false),
                    field("mode", named("Mode"), false),
                    field("child", named("Child"), true),
                    field(
                        "weights",
                        map(primitive(PrimitiveType::U32), primitive(PrimitiveType::F64)),
                        false,
                    ),
                    field("note", TypeRef::String, true),
                ],
            ),
            structure(
                "Child",
                Some("camelCase"),
                vec![field("display_name", TypeRef::String, false)],
            ),
        ],
        enums: vec![EnumDef {
            name: "Mode".to_string(),
            rust_path: "demo::Mode".to_string(),
            variants: vec![variant("Fast", None), variant("Slow", Some("slow-mode"))],
            has_serde: true,
            serde_rename_all: Some("lowercase".to_string()),
            ..EnumDef::default()
        }],
        functions: vec![
            function(
                "describe",
                vec![
                    names(),
                    optional("ids", list(primitive(PrimitiveType::U64))),
                    required("counts", map(TypeRef::String, primitive(PrimitiveType::I64))),
                    required("settings", named("Settings")),
                    optional("extra", named("Settings")),
                    required("mode", named("Mode")),
                    optional("fallback", named("Mode")),
                    required("data", TypeRef::Bytes),
                    optional("more", TypeRef::Bytes),
                    required("ratios", list(primitive(PrimitiveType::F64))),
                ],
                TypeRef::String,
            ),
            function("reject", vec![names()], TypeRef::String),
            FunctionDef {
                error_type: Some("DemoError".to_string()),
                ..function("notify", vec![names()], TypeRef::Unit)
            },
            function("live", Vec::new(), primitive(PrimitiveType::U32)),
        ],
        ..ApiSurface::default()
    }
}

/// Build the package of `api` against `c_library` and return what `program` prints, or `None`
/// where there is no Dart.
pub(super) fn build_and_run(api: &ApiSurface, c_library: &str, program: &str) -> Option<String> {
    if cfg!(windows) {
        return None;
    }
    let dart = toolchain::DART.open()?;
    let config = config();
    let files = super::emit(api, &config).expect("emit dart:ffi");
    let package = tempfile::tempdir().expect("temp dir");
    let root = package.path();
    write_sources(root, &files);
    std::fs::write(
        root.join("pubspec.yaml"),
        format!(
            "name: demo\nenvironment:\n  sdk: '>=3.13.0 <4.0.0'\ndependencies:\n  ffi: {}\n  \
             freezed_annotation: {}\n  json_annotation: {}\ndev_dependencies:\n  build_runner: {}\n  \
             freezed: {}\n  json_serializable: {}\n",
            pub_dev::FFI_PACKAGE,
            pub_dev::FREEZED_ANNOTATION,
            pub_dev::JSON_ANNOTATION,
            pub_dev::BUILD_RUNNER,
            pub_dev::FREEZED,
            pub_dev::JSON_SERIALIZABLE,
        ),
    )
    .expect("write pubspec");
    std::fs::write(root.join("main.dart"), program).expect("write program");
    std::fs::write(root.join("demo.c"), c_library).expect("write C library");
    let library = format!(
        "{}{}{}",
        std::env::consts::DLL_PREFIX,
        config.ffi_lib_name(),
        std::env::consts::DLL_SUFFIX
    );
    run(root, Path::new("cc"), &["-shared", "-fPIC", "-o", &library, "demo.c"]);
    run(root, &dart, &["pub", "get"]);
    run(root, &dart, &["run", "build_runner", "build"]);

    run(root, &dart, &["analyze", "--fatal-warnings", "lib", "main.dart"]);
    Some(run(root, &dart, &["run", "main.dart"]))
}

#[test]
#[ignore = "runs build_runner, which needs the freezed and json_serializable packages"]
fn should_pass_containers_structs_enums_and_bytes_as_the_ffi_crate_reads_them() {
    let Some(output) = build_and_run(&api(), C_LIBRARY, PROGRAM) else {
        return;
    };
    assert_eq!(output, expected());
}

#[test]
fn should_refuse_a_parameter_it_cannot_marshal() {
    let mut api = api();
    api.enums[0].variants[1].fields = vec![field("speed", TypeRef::Primitive(PrimitiveType::U32), false)];

    let error = super::emit(&api, &config()).expect_err("a data enum inside a struct cannot cross");

    let message = error.to_string();
    assert!(
        message.contains("parameter `settings` of function `describe`"),
        "{message}"
    );
    assert!(message.contains("enum `Mode` carries data"), "{message}");
}

/// An allocation before the `try` leaks when a later argument fails to encode.
#[test]
fn should_allocate_every_argument_buffer_inside_the_try() {
    let content = super::emit(&api(), &config()).expect("emit dart:ffi")[0]
        .content
        .clone();

    for wrapper in ["describe", "reject", "notify"] {
        let start = content.find(&format!(" {wrapper}(")).expect("wrapper is emitted");
        let body = &content[start..start + content[start..].find("\n}\n").expect("wrapper ends")];
        let before = &body[..body.find("try {").expect("a try")];
        assert!(!before.contains("toNativeUtf8") && !before.contains("calloc"), "{body}");
    }
}
