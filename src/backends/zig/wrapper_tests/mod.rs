//! Zig tests for the generated binding's own types and handles (`[crates.zig] wrapper_tests`).
//!
//! The wrappers take and return JSON text, so what can drift is the declared types against the
//! native layer's JSON, and the handle structs. Which of them the tests name is read from the
//! emitted Zig.

use std::fmt::Write as _;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use crate::backends::zig::gen_bindings::zig_field_identifier;
use crate::codegen::naming::{PublicIdentifierKind, public_host_identifier, serde_wire_name, wire_variant_value};
use crate::codegen::serde_enum_repr::{SerdeEnumRepr, serde_enum_repr};
use crate::codegen::shared::binding_fields;
use crate::codegen::wrapper_samples::{Sample, Samples, samples};
use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, EnumDef, TypeRef};

const HELPERS: &str = include_str!("helpers.zig.template");

static FACTORY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^pub fn (\w+)\(\) [^\n{]*(?:\{[^}]*\})?!(\w+) \{").expect("valid pattern"));

/// The test file for the emitted `module` source.
pub(super) fn generate(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    module_name: &str,
    module: &str,
) -> anyhow::Result<String> {
    let empty = Default::default();
    let skips = config.zig.as_ref().map_or(&empty, |zig| &zig.wrapper_test_skips);
    let Samples {
        mut cases,
        mut not_covered,
    } = samples(api, skips, "crates.zig.wrapper_test_skips")?;
    cases.retain(|case| {
        let declared = ["struct", "enum", "union(enum)"]
            .iter()
            .any(|kind| module.contains(&format!("pub const {} = {kind} {{", case.type_name)));
        let reason = if !declared {
            Some("Zig declares no type of this name")
        } else if !serde_json::from_str(&case.json)
            .is_ok_and(|value| readable(api, config, &TypeRef::Named(case.type_name.clone()), &value))
        {
            Some("std.json cannot read serde's form of it into the declared type")
        } else {
            None
        };
        if let Some(reason) = reason {
            not_covered.insert(case.label.clone(), reason.into());
        }
        reason.is_none()
    });

    let prefix = config.ffi_prefix();
    let mut out = HELPERS.replace("@MODULE@", module_name);
    for Sample { type_name, label, json } in &cases {
        let json = literal(json);
        let _ = write!(
            out,
            "\ntest \"codec {label}\" {{\n    const json = {json};\n    \
             try expectRoundTrip(binding.{type_name}, json, json);\n}}\n"
        );
        let stem = crate::codegen::naming::pascal_to_snake(type_name);
        let symbol = |suffix: &str| format!("{prefix}_{stem}_{suffix}");
        if ["from_json", "to_json", "free"]
            .iter()
            .all(|suffix| module.contains(&format!("c.{}(", symbol(suffix))))
        {
            let (from, to, free) = (symbol("from_json"), symbol("to_json"), symbol("free"));
            let _ = write!(
                out,
                "\ntest \"native {label}\" {{\n    const json = {json};\n    \
                 const handle = c.{from}(json);\n    \
                 try std.testing.expect(handle != 0);\n    defer c.{free}(handle);\n    \
                 const output = c.{to}(handle);\n    \
                 try std.testing.expect(output != null);\n    defer c.{prefix}_free_string(output);\n    \
                 try expectRoundTrip(binding.{type_name}, json, std.mem.sliceTo(output, 0));\n}}\n"
            );
        } else {
            not_covered.insert(
                format!("{type_name} (native round trip)"),
                "the Zig module calls no from_json, to_json and free for it".into(),
            );
        }
    }
    for factory in FACTORY.captures_iter(module) {
        let (function, handle) = (&factory[1], &factory[2]);
        if !module.contains(&format!("pub fn free(self: *{handle}) void")) {
            continue;
        }
        let method = Regex::new(&format!(r"pub fn (\w+)\(self: \*{handle}\) error\{{[^}}]*HandleClosed"))?;
        let _ = write!(
            out,
            "\ntest \"handle {function}\" {{\n    var handle = try binding.{function}();\n    \
             handle.free();\n    handle.free();\n"
        );
        for method in method.captures_iter(module) {
            let _ = writeln!(
                out,
                "    try std.testing.expectError(error.HandleClosed, handle.{}());",
                &method[1]
            );
        }
        out.push_str("}\n");
    }
    if !config.trait_bridges.is_empty() {
        not_covered.insert("trait bridges".into(), "no Zig stubs are generated for them".into());
    }
    if !api.errors.is_empty() {
        not_covered.insert("error mapping".into(), "native failures are not provoked".into());
    }
    for (name, reason) in &not_covered {
        let _ = write!(
            out,
            "\ntest {} {{\n    return error.SkipZigTest;\n}}\n",
            literal(&format!("not covered: {name}: {reason}"))
        );
    }
    Ok(out)
}

/// Whether `std.json` reads `value`, serde's form of a `ty`, into the Zig declaration of `ty` and
/// writes it back unchanged. It matches members by their Zig names and reads a `union(enum)` only
/// as `{"member": payload}`.
fn readable(api: &ApiSurface, config: &ResolvedCrateConfig, ty: &TypeRef, value: &Value) -> bool {
    let read = |ty: &TypeRef, value: &Value| readable(api, config, ty, value);
    match ty {
        // Both are `[]const u8`: bytes are written back as a string, and other JSON is not read.
        TypeRef::Bytes => false,
        TypeRef::Json => value.is_string(),
        TypeRef::Optional(inner) => value.is_null() || read(inner, value),
        TypeRef::Vec(inner) => value
            .as_array()
            .is_some_and(|items| items.iter().all(|item| read(inner, item))),
        TypeRef::Map(_, element) => value
            .as_object()
            .is_some_and(|entries| entries.values().all(|entry| read(element, entry))),
        TypeRef::Named(name) => {
            if let Some(typ) = api.types.iter().find(|typ| &typ.name == name) {
                return value.as_object().is_some_and(|object| {
                    object.iter().all(|(key, value)| {
                        binding_fields(&typ.fields).any(|field| {
                            let rename_all = typ.serde_rename_all.as_deref();
                            serde_wire_name(&field.name, field.serde_rename.as_deref(), rename_all) == *key
                                && bare(&zig_field_identifier(typ, field, config)) == key
                                && read(&field.ty, value)
                        })
                    })
                });
            }
            api.enums
                .iter()
                .find(|en| &en.name == name)
                .is_some_and(|en| readable_enum(api, config, en, value))
        }
        _ => true,
    }
}

fn readable_enum(api: &ApiSurface, config: &ResolvedCrateConfig, en: &EnumDef, value: &Value) -> bool {
    if serde_enum_repr(en) != SerdeEnumRepr::External {
        return false;
    }
    let member = |wire: &str| {
        en.variants.iter().find(|variant| {
            let rename_all = en.serde_rename_all.as_deref();
            wire_variant_value(&variant.name, variant.serde_rename.as_deref(), rename_all) == wire
                && bare(&public_host_identifier(
                    Language::Zig,
                    PublicIdentifierKind::EnumVariant,
                    wire,
                )) == wire
        })
    };
    if en.variants.iter().all(|variant| variant.fields.is_empty()) {
        return value.as_str().is_some_and(|wire| member(wire).is_some());
    }
    let Some((wire, payload)) = value
        .as_object()
        .filter(|object| object.len() == 1)
        .and_then(|object| object.iter().next())
    else {
        return false;
    };
    let read = |ty: &TypeRef, value: &Value| readable(api, config, ty, value);
    match member(wire).map(|variant| (variant.is_tuple, variant.fields.as_slice())) {
        // Zig declares a sole field's type as the payload, which is serde's form of a newtype only.
        Some((tuple, [field])) => tuple && read(&field.ty, payload),
        Some((false, fields @ [_, ..])) => payload.as_object().is_some_and(|object| {
            object.iter().all(|(key, value)| {
                fields.iter().any(|field| {
                    let name = public_host_identifier(Language::Zig, PublicIdentifierKind::Field, &field.name);
                    bare(&name) == key && read(&field.ty, value)
                })
            })
        }),
        _ => false,
    }
}

/// An identifier without Zig's `@"..."` quoting, which is no part of the name.
fn bare(identifier: &str) -> &str {
    identifier
        .strip_prefix("@\"")
        .and_then(|name| name.strip_suffix('"'))
        .unwrap_or(identifier)
}

fn literal(text: &str) -> String {
    // A JSON string is a valid Zig string literal: neither side of a sample has control characters.
    serde_json::Value::from(text).to_string()
}
