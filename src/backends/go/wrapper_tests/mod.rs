//! Go tests for the generated binding's own wrappers (`[crates.go] wrapper_tests`).
//!
//! The registries the tests walk are read from the emitted Go rather than derived from the IR a
//! second time, so a test can only name a type, constant or callback the binding really declares.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::PathBuf;

use crate::codegen::naming::{go_type_name, pascal_to_snake};
use crate::core::backend::GeneratedFile;
use crate::core::ir::ApiSurface;

mod scan;
#[cfg(test)]
mod tests;

const SUPPORT: &str = include_str!("support.go.template");
const CODEC_TEST: &str = include_str!("codec_test.go.template");
const FFI_TEST: &str = include_str!("ffi_test.go.template");
const BRIDGE_TEST: &str = include_str!("bridge_test.go.template");
const BUILD_TAG: &str = "//go:build alef_wrapper_tests\n\n";

/// What the generator needs besides the emitted Go.
pub(super) struct Inputs<'a> {
    /// The surface the binding was emitted from.
    pub api: &'a ApiSurface,
    /// Every function the FFI crate defines.
    pub exports: &'a BTreeSet<String>,
    pub package: &'a str,
    pub ffi_prefix: &'a str,
    pub ffi_header: &'a str,
    pub output_dir: &'a str,
    pub skips: &'a BTreeMap<String, String>,
}

/// The test files for the Go sources in `files`.
pub(super) fn generate(inputs: &Inputs<'_>, files: &[GeneratedFile]) -> anyhow::Result<Vec<GeneratedFile>> {
    let source = |name: &str| {
        files
            .iter()
            .find(|file| file.path.file_name().is_some_and(|f| f == name))
            .map_or("", |file| file.content.as_str())
    };
    let binding = scan::Binding::read(source("binding.go"));
    let bridges = scan::bridges(source("trait_bridges.go"), source("binding.go"))?;
    check_skips(inputs.skips, &binding, &bridges)?;

    let mut not_covered = binding.not_covered();
    if !source("visitor.go").is_empty() {
        not_covered.insert(
            "visitor.go".into(),
            "options-field visitor callbacks are not generated".into(),
        );
    }
    let tagged = tagged_structs(inputs.api, &binding);
    for name in &tagged {
        not_covered.insert(name.clone(), "no valid sample for a struct-encoded data enum".into());
    }
    let probes = probes(inputs, &binding, &tagged, &mut not_covered);

    let mut out = vec![
        ("alef_wrapper_support_test.go", SUPPORT.to_string()),
        ("alef_wrapper_codec_test.go", CODEC_TEST.to_string()),
        (
            "alef_wrapper_registry_test.go",
            registry(&binding, &tagged, &probes, inputs.skips, &not_covered),
        ),
    ];
    if !probes.is_empty() {
        out.push(("alef_wrapper_probe.go", probe_file(inputs, &probes)));
        out.push(("alef_wrapper_ffi_test.go", FFI_TEST.to_string()));
    }
    if !bridges.is_empty() {
        out.push(("alef_wrapper_bridge_test.go", BRIDGE_TEST.to_string()));
        out.push(("alef_wrapper_stubs_test.go", stubs(&bridges)));
    }

    Ok(out
        .into_iter()
        .map(|(name, body)| {
            let body = body.strip_prefix(BUILD_TAG).unwrap_or(&body);
            let body = body.replacen("package alefpkg\n", "", 1);
            let content = format!("{BUILD_TAG}package {}\n{body}", inputs.package);
            GeneratedFile {
                path: PathBuf::from(format!("{}{name}", inputs.output_dir)),
                content: super::gen_bindings::format_go_code(&content),
                generated_header: true,
            }
        })
        .collect())
}

/// A skip that names nothing is a typo or a leftover, and would otherwise be silently inert.
fn check_skips(
    skips: &BTreeMap<String, String>,
    binding: &scan::Binding,
    bridges: &[scan::Bridge],
) -> anyhow::Result<()> {
    for key in skips.keys() {
        let known = match key.split_once('.') {
            Some((owner, field)) => binding.fields.get(owner).is_some_and(|fields| fields.contains(field)),
            None => binding.declared.contains(key) || bridges.iter().any(|bridge| &bridge.name == key),
        };
        anyhow::ensure!(
            known,
            "[crates.go.wrapper_test_skips] names `{key}`, which the Go binding does not declare"
        );
    }
    Ok(())
}

fn tagged_structs(api: &ApiSurface, binding: &scan::Binding) -> BTreeSet<String> {
    api.enums
        .iter()
        .map(|e| go_type_name(&e.name))
        .filter(|name| binding.structs.contains(name))
        .collect()
}

struct Probe {
    go_name: String,
    stem: String,
}

/// The types that can cross into Rust and back through the C ABI.
fn probes(
    inputs: &Inputs<'_>,
    binding: &scan::Binding,
    tagged: &BTreeSet<String>,
    not_covered: &mut BTreeMap<String, String>,
) -> Vec<Probe> {
    let names = inputs
        .api
        .types
        .iter()
        .map(|t| &t.name)
        .chain(inputs.api.enums.iter().map(|e| &e.name));
    let prefix = inputs.ffi_prefix;
    let mut probes = BTreeMap::new();
    for name in names {
        let go_name = go_type_name(name);
        let is_value = binding.structs.contains(&go_name)
            || binding.enums.contains_key(&go_name)
            || binding.sealed.contains_key(&go_name);
        if !is_value || tagged.contains(&go_name) {
            continue;
        }
        let stem = pascal_to_snake(name);
        let has = |suffix: &str| inputs.exports.contains(&format!("{prefix}_{stem}_{suffix}"));
        if has("from_json") && has("to_json") && has("free") {
            probes.insert(go_name.clone(), Probe { go_name, stem });
        } else {
            not_covered.insert(
                format!("{go_name} (native round trip)"),
                "the C ABI has no from_json, to_json and free for it".into(),
            );
        }
    }
    probes.into_values().collect()
}

fn type_of(name: &str) -> String {
    format!("reflect.TypeFor[{name}]()")
}

fn registry(
    binding: &scan::Binding,
    tagged: &BTreeSet<String>,
    probes: &[Probe],
    skips: &BTreeMap<String, String>,
    not_covered: &BTreeMap<String, String>,
) -> String {
    let mut out = String::from("\nimport \"reflect\"\n\nvar alefStructs = []reflect.Type{\n");
    for name in binding.structs.iter().filter(|name| !tagged.contains(*name)) {
        let _ = writeln!(out, "\t{},", type_of(name));
    }
    out.push_str("}\n\nvar alefTaggedStructs = map[reflect.Type]bool{\n");
    for name in tagged {
        let _ = writeln!(out, "\t{}: true,", type_of(name));
    }
    out.push_str("}\n\nvar alefVariants = map[reflect.Type][]any{\n");
    for (name, variants) in &binding.sealed {
        let _ = writeln!(out, "\t{}: {{{}}},", type_of(name), variants.join(", "));
    }
    out.push_str("}\n\nvar alefDecoders = map[reflect.Type]func([]byte) (any, error){\n");
    for name in &binding.decoders {
        let _ = writeln!(
            out,
            "\t{}: func(data []byte) (any, error) {{ return Unmarshal{name}(data) }},",
            type_of(name)
        );
    }
    out.push_str("}\n\nvar alefEnumValues = map[reflect.Type][]any{\n");
    for (name, constants) in &binding.enums {
        let _ = writeln!(out, "\t{}: {{{}}},", type_of(name), constants.join(", "));
    }
    out.push_str("}\n\nvar alefHandles = []reflect.Type{\n");
    for name in &binding.handles {
        let _ = writeln!(out, "\t{},", type_of(name));
    }
    out.push_str("}\n\nvar alefConstructors = map[string]any{\n");
    for name in &binding.constructors {
        let _ = writeln!(out, "\t\"{name}\": {name},");
    }
    for (variable, entries) in [("alefSkips", skips), ("alefNotCovered", not_covered)] {
        let _ = writeln!(out, "}}\n\nvar {variable} = map[string]string{{");
        for (key, reason) in entries {
            // A JSON string literal is a valid Go string literal.
            let quote = |text: &str| serde_json::Value::from(text).to_string();
            let _ = writeln!(out, "\t{}: {},", quote(key), quote(reason));
        }
    }
    out.push_str("}\n\nvar alefProbes = []struct {\n\twireType reflect.Type\n\tkind     int\n}{\n");
    for (kind, probe) in probes.iter().enumerate() {
        let _ = writeln!(out, "\t{{{}, {kind}}},", type_of(&probe.go_name));
    }
    out.push_str("}\n");
    out
}

/// The cgo half of the native round trip. `_test.go` files may not import "C", so it is a package
/// file kept out of consumer builds by the build tag, with the dispatch written in C so that it
/// adds no per-type Go statements to the coverage it measures.
fn probe_file(inputs: &Inputs<'_>, probes: &[Probe]) -> String {
    let prefix = inputs.ffi_prefix;
    let mut out = format!(
        "\n/*\n#include \"{}\"\n#include <stdlib.h>\n\nstatic char *alef_native_round_trip(int kind, const char *input) {{\n\tswitch (kind) {{\n",
        inputs.ffi_header
    );
    for (kind, Probe { stem, .. }) in probes.iter().enumerate() {
        let _ = write!(
            out,
            "\tcase {kind}: {{\n\t\t__typeof__({prefix}_{stem}_from_json(input)) handle = {prefix}_{stem}_from_json(input);\n\t\t\
             if (!handle) return NULL;\n\t\tchar *output = {prefix}_{stem}_to_json(handle);\n\t\t\
             {prefix}_{stem}_free(handle);\n\t\treturn output;\n\t}}\n"
        );
    }
    let _ = write!(
        out,
        r#"	}}
	return NULL;
}}
*/
import "C"

import (
	"errors"
	"runtime"
	"unsafe"
)

// errAlefSilent marks a failed call that left no error behind.
var errAlefSilent = errors.New("the native round trip failed without reporting an error")

func alefNativeRoundTrip(kind int, input string) (string, error) {{
	runtime.LockOSThread()
	defer runtime.UnlockOSThread()
	cInput := C.CString(input)
	defer C.free(unsafe.Pointer(cInput))
	output := C.alef_native_round_trip(C.int(kind), cInput)
	if output == nil {{
		if err := lastError(); err != nil {{
			return "", err
		}}
		return "", errAlefSilent
	}}
	defer C.{prefix}_free_string(output)
	return C.GoString(output), nil
}}
"#
    );
    out
}

fn stubs(bridges: &[scan::Bridge]) -> String {
    let mut out = String::new();
    for bridge in bridges {
        let name = &bridge.name;
        let _ = write!(out, "\ntype alefStub{name} struct{{ *alefStub }}\n");
        for method in &bridge.methods {
            out.push_str(&method.stub(name));
        }
    }
    out.push_str("\nvar alefBridges = []alefBridge{\n");
    for bridge in bridges {
        let name = &bridge.name;
        let _ = write!(
            out,
            "\t{{\n\t\tname: \"{name}\",\n\t\tstub: func() (any, *alefStub) {{\n\t\t\t\
             stub := &alefStub{{name: \"alef-stub-{name}\"}}\n\t\t\treturn &alefStub{name}{{stub}}, stub\n\t\t}},\n"
        );
        let wrap = if bridge.wrapped {
            format!("New{name}Bridge(v.({name}))")
        } else {
            "v".to_string()
        };
        let _ = writeln!(out, "\t\twrap: func(v any) any {{ return {wrap} }},");
        out.push_str("\t\texports: map[string]any{\n");
        for method in &bridge.exports {
            let _ = writeln!(out, "\t\t\t\"{method}\": go{name}{method},");
        }
        out.push_str("\t\t},\n");
        if bridge.free_string {
            let _ = writeln!(out, "\t\tfreeString: go{name}FreeString,");
        }
        let _ = writeln!(
            out,
            "\t\tregister:   func(v any) error {{ return Register{name}(v.({name})) }},"
        );
        let _ = writeln!(out, "\t\tunregister: Unregister{name},");
        if bridge.clear {
            let _ = writeln!(out, "\t\tclear: Clear{name}s,");
        }
        if bridge.list {
            let _ = writeln!(out, "\t\tlist: List{name}s,");
        }
        out.push_str("\t},\n");
    }
    out.push_str("}\n");
    out
}
