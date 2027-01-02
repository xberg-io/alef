//! Zig tests for the generated binding's own types and handles (`[crates.zig] wrapper_tests`).
//!
//! The wrappers take and return JSON text, so what can drift is the declared types against the
//! native layer's JSON, and the handle structs. Which of them the tests name is read from the
//! emitted Zig.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::sync::LazyLock;

use regex::Regex;

use crate::codegen::serde_enum_repr::{SerdeEnumRepr, serde_enum_repr};
use crate::codegen::wrapper_samples::{Sample, Samples, samples};
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{ApiSurface, TypeRef};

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
    let unreadable = unreadable_types(api, module);
    cases.retain(|case| {
        let reason = if unreadable.contains(case.type_name.as_str()) {
            Some("std.json cannot read serde's representation of an enum in it")
        } else if !["struct", "enum", "union(enum)"]
            .iter()
            .any(|kind| module.contains(&format!("pub const {} = {kind} {{", case.type_name)))
        {
            Some("Zig declares no type of this name")
        } else {
            None
        };
        if let Some(reason) = reason {
            not_covered.insert(case.type_name.clone(), reason.into());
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

/// Types that hold, at any depth, an enum `std.json` cannot read: it reads a `union(enum)` only
/// as `{"variant": payload}`.
fn unreadable_types<'a>(api: &'a ApiSurface, module: &str) -> BTreeSet<&'a str> {
    let mut unreadable: BTreeSet<&str> = api
        .enums
        .iter()
        .filter(|en| {
            let data = en.variants.iter().any(|v| !v.fields.is_empty());
            let native =
                serde_enum_repr(en) == SerdeEnumRepr::External && en.variants.iter().all(|v| !v.fields.is_empty());
            data && !native && !declares_parser(module, &en.name)
        })
        .map(|en| en.name.as_str())
        .collect();
    loop {
        let more: Vec<&str> = api
            .types
            .iter()
            .map(|t| (t.name.as_str(), t.fields.iter().map(|f| &f.ty).collect::<Vec<_>>()))
            .chain(api.enums.iter().map(|e| {
                let fields = e.variants.iter().flat_map(|v| &v.fields);
                (e.name.as_str(), fields.map(|f| &f.ty).collect())
            }))
            .filter(|(name, fields)| !unreadable.contains(name) && fields.iter().any(|ty| names(ty, &unreadable)))
            .map(|(name, _)| name)
            .collect();
        if more.is_empty() {
            return unreadable;
        }
        unreadable.extend(more);
    }
}

fn names(ty: &TypeRef, set: &BTreeSet<&str>) -> bool {
    match ty {
        TypeRef::Named(name) => set.contains(name.as_str()),
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => names(inner, set),
        TypeRef::Map(key, value) => names(key, set) || names(value, set),
        _ => false,
    }
}

fn declares_parser(module: &str, name: &str) -> bool {
    module
        .split_once(&format!("pub const {name} = union(enum) {{"))
        .and_then(|(_, rest)| rest.split_once("\n};"))
        .is_some_and(|(body, _)| body.contains("pub fn jsonParse("))
}

fn literal(text: &str) -> String {
    // A JSON string is a valid Zig string literal: neither side of a sample has control characters.
    serde_json::Value::from(text).to_string()
}
