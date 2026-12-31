//! Runs a generated `dart:ffi` package against a C library returning lists, maps, structs, enums
//! and bytes the way the FFI crate returns them, and checks the values Dart reads.

use crate::core::ir::{ApiSurface, EnumDef, EnumVariant, FunctionDef, PrimitiveType, TypeDef, TypeRef};

use super::native_call_tests::{config, function, parameter};
use super::native_marshal_tests::{build_and_run, field, structure};

const C_LIBRARY: &str = r#"
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

static int32_t error_code = 0;
static uint32_t live = 0;

static char *text(const char *value) { live++; return strdup(value); }
void demo_free_string(char *value) { if (value) { live--; free(value); } }
void demo_free_bytes(uint8_t *ptr, uintptr_t len, uintptr_t cap) { if (ptr) { live--; free(ptr); } }
int32_t demo_last_error_code(void) { return error_code; }
const char *demo_last_error_context(void) { return error_code ? "rejected" : NULL; }

#define SETTINGS "{\"name\":\"a \\\"q\\\" 18446744073709551615\",\"max_size\":18446744073709551615," \
    "\"wait\":{\"secs\":1,\"nanos\":500000000},\"mode\":\"slow-mode\",\"child\":{\"displayName\":\"kid\"}," \
    "\"weights\":{\"7\":0.5},\"note\":null,\"data\":[1,255],\"meta\":{\"wide\":18446744073709551615}}"

char *demo_names(void) { error_code = 0; return text("[\"a\",\"b\"]"); }
char *demo_counts(void) { error_code = 0; return text("{\"x\":18446744073709551615,\"y\":0}"); }
char *demo_maybe_ids(int32_t some) { error_code = 0; return some ? text("[1,2]") : NULL; }
char *demo_children(void) { error_code = 0; return text("[{\"displayName\":\"a\"},{\"displayName\":\"b\"}]"); }
char *demo_broken(void) { error_code = 2; return NULL; }

uint64_t demo_settings(void) { error_code = 0; live++; return 1; }
uint64_t demo_find(int32_t some) { error_code = 0; if (!some) return 0; live++; return 1; }
char *demo_settings_to_json(uint64_t handle) { error_code = 0; return text(SETTINGS); }
void demo_settings_free(uint64_t handle) { live--; }

uint64_t demo_mode(void) { error_code = 0; live++; return 2; }
uint64_t demo_maybe_mode(int32_t some) { error_code = 0; if (!some) return 0; live++; return 2; }
char *demo_mode_to_json(uint64_t handle) { error_code = 0; return text("\"slow-mode\""); }
void demo_mode_free(uint64_t handle) { live--; }

static int32_t bytes(uint8_t **out_ptr, uintptr_t *out_len, uintptr_t *out_cap) {
    error_code = 0;
    live++;
    *out_ptr = malloc(3);
    memcpy(*out_ptr, "\x01\x02\xff", 3);
    *out_len = 3;
    *out_cap = 3;
    return 0;
}
int32_t demo_blob(uint8_t **out_ptr, uintptr_t *out_len, uintptr_t *out_cap) {
    return bytes(out_ptr, out_len, out_cap);
}
int32_t demo_maybe_blob(int32_t some, uint8_t **out_ptr, uintptr_t *out_len, uintptr_t *out_cap) {
    if (some) return bytes(out_ptr, out_len, out_cap);
    error_code = 0;
    *out_ptr = NULL;
    *out_len = 0;
    *out_cap = 0;
    return 0;
}
int32_t demo_broken_blob(uint8_t **out_ptr, uintptr_t *out_len, uintptr_t *out_cap) {
    error_code = 2;
    *out_ptr = NULL;
    return -1;
}
uint32_t demo_live(void) { return live; }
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
  final List<String> list = names();
  print(list);
  final Map<String, BigInt> map = counts();
  print(map);
  print(maybeIds(true));
  print(maybeIds(false));
  print(children().map((child) => child.displayName).toList());
  final Settings value = settings();
  print(value ==
      Settings(
        name: 'a "q" 18446744073709551615',
        maxSize: BigInt.parse('18446744073709551615'),
        wait: const Duration(milliseconds: 1500),
        mode: Mode.slow,
        child: const Child(displayName: 'kid'),
        weights: {7: 0.5},
        note: null,
        data: Uint8List.fromList([1, 255]),
        meta: '{"wide":18446744073709551615}',
      ));
  print(find(false));
  print(find(true)?.child?.displayName);
  final Mode picked = mode();
  print(picked);
  print(maybeMode(false));
  print(maybeMode(true));
  print(blob());
  print(maybeBlob(true));
  print(maybeBlob(false));
  failed(() => broken());
  failed(() => brokenBlob());
  print(live());
}
"#;

const EXPECTED: &str = "[a, b]
{x: 18446744073709551615, y: 0}
[1, 2]
null
[a, b]
true
null
kid
Mode.slow
null
Mode.slow
[1, 2, 255]
[1, 2, 255]
null
rejected
rejected
0
";

fn api() -> ApiSurface {
    let named = |name: &str| TypeRef::Named(name.to_string());
    let list = |ty| TypeRef::Vec(Box::new(ty));
    let map = |key, value| TypeRef::Map(Box::new(key), Box::new(value));
    let some_of = |ty| TypeRef::Optional(Box::new(ty));
    let primitive = TypeRef::Primitive;
    let variant = |name: &str, rename: Option<&str>| EnumVariant {
        name: name.to_string(),
        serde_rename: rename.map(str::to_string),
        ..EnumVariant::default()
    };
    let flag = || vec![parameter("some", primitive(PrimitiveType::Bool), false)];
    let failing = |name, return_type| FunctionDef {
        error_type: Some("DemoError".to_string()),
        ..function(name, Vec::new(), return_type)
    };
    let get = |name, return_type| function(name, Vec::new(), return_type);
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
                    field("data", TypeRef::Bytes, false),
                    field("meta", TypeRef::Json, false),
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
            get("names", list(TypeRef::String)),
            get("counts", map(TypeRef::String, primitive(PrimitiveType::U64))),
            function("maybe_ids", flag(), some_of(list(primitive(PrimitiveType::U32)))),
            get("children", list(named("Child"))),
            get("settings", named("Settings")),
            function("find", flag(), some_of(named("Settings"))),
            get("mode", named("Mode")),
            function("maybe_mode", flag(), some_of(named("Mode"))),
            get("blob", TypeRef::Bytes),
            function("maybe_blob", flag(), some_of(TypeRef::Bytes)),
            failing("broken", list(TypeRef::String)),
            failing("broken_blob", TypeRef::Bytes),
            get("live", primitive(PrimitiveType::U32)),
        ],
        ..ApiSurface::default()
    }
}

#[test]
#[ignore = "runs build_runner, which needs the freezed and json_serializable packages"]
fn should_read_containers_structs_enums_and_bytes_as_the_ffi_crate_returns_them() {
    let Some(output) = build_and_run(&api(), C_LIBRARY, PROGRAM) else {
        return;
    };
    assert_eq!(output, EXPECTED);
}

#[test]
fn should_refuse_a_return_value_it_cannot_read() {
    let mut data_enum = api();
    data_enum.enums[0].variants[1].fields = vec![field("speed", TypeRef::Primitive(PrimitiveType::U32), false)];
    let message = super::emit(&data_enum, &config())
        .expect_err("a data enum cannot be read")
        .to_string();
    assert!(message.contains("return value of function `settings`"), "{message}");
    assert!(message.contains("enum `Mode` carries data"), "{message}");

    let mut opaque = api();
    opaque.types.push(TypeDef {
        name: "Engine".to_string(),
        is_opaque: true,
        ..TypeDef::default()
    });
    opaque.functions = vec![function("start", Vec::new(), TypeRef::Named("Engine".to_string()))];
    let message = super::emit(&opaque, &config())
        .expect_err("an opaque handle cannot be read")
        .to_string();
    assert!(message.contains("return value of function `start`"), "{message}");
    assert!(message.contains("`Engine` is not a plain serde struct"), "{message}");
}
