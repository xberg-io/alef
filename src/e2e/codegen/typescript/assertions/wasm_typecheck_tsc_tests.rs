//! `tsc` oracle for wasm assertions on values the package declares as a discriminated union or
//! `any`: the emitted lines must type-check under the suite's strict settings.

use super::render_assertion;
use crate::core::ir::{EnumDef, EnumVariant, FieldDef, TypeDef, TypeRef};
use crate::e2e::field_access::FieldResolver;
use crate::e2e::fixture::Assertion;
use std::collections::{HashMap, HashSet};

fn field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        ..FieldDef::default()
    }
}

fn enums() -> Vec<EnumDef> {
    let variant = |name: &str, payload: &str| EnumVariant {
        name: name.to_string(),
        is_tuple: true,
        fields: vec![field("_0", TypeRef::Named(payload.to_string()))],
        ..EnumVariant::default()
    };
    vec![EnumDef {
        name: "FormatMetadata".to_string(),
        serde_tag: Some("format_type".to_string()),
        serde_rename_all: Some("snake_case".to_string()),
        variants: vec![variant("Pdf", "PdfMetadata"), variant("Excel", "ExcelMetadata")],
        ..EnumDef::default()
    }]
}

fn resolver() -> FieldResolver {
    let types = vec![TypeDef {
        name: "Metadata".to_string(),
        fields: vec![field("format", TypeRef::Named("FormatMetadata".to_string()))],
        ..TypeDef::default()
    }];
    let enums = enums();
    let arrays: HashSet<String> = ["cells".to_string(), "format.excel.sheet_names".to_string()].into();
    FieldResolver::new(
        &HashMap::new(),
        &HashSet::new(),
        &HashSet::new(),
        &arrays,
        &HashSet::new(),
    )
    .with_ir_enum_map(
        FieldResolver::ir_enum_fields(&types, &enums),
        Some("Metadata".to_string()),
    )
}

fn render(assertion_type: &str, path: &str, value: &str) -> String {
    let assertion = Assertion {
        assertion_type: assertion_type.to_string(),
        field: Some(path.to_string()),
        value: Some(serde_json::Value::String(value.to_string())),
        ..Assertion::default()
    };
    let mut out = String::new();
    render_assertion(
        &mut out,
        &assertion,
        "result",
        &resolver(),
        false,
        &HashMap::new(),
        "wasm",
        false,
        false,
        false,
    );
    out
}

#[test]
fn should_type_check_fields_read_from_a_union_and_from_any() {
    let generated = [
        render("equals", "format.pdf.title", "Report"),
        render("contains", "format.excel.sheet_names", "Totals"),
        render("contains", "cells", "Laptop"),
        render("contains", "cells[].text", "Laptop"),
    ]
    .concat();
    let source = format!(
        "type Format = ({{ formatType: \"pdf\" }} & {{ title?: string }}) | ({{ formatType: \"excel\" }} & \
         {{ sheetNames?: string[] }});\n\
         declare const result: {{ format: Format; cells: any }};\n\
         declare function expect(actual: unknown): {{ toBe(expected: unknown): void }};\n\
         declare function _alefE2eItemTexts(item: unknown): string[];\n{generated}"
    );
    let directory = tempfile::tempdir().expect("temporary TypeScript project");
    let path = directory.path().join("assertions.ts");
    std::fs::write(&path, &source).expect("write generated TypeScript");

    let checked = crate::core::tool_command("tsc")
        .args([
            "--strict",
            "--strictNullChecks",
            "false",
            "--noEmit",
            "--target",
            "ES2022",
        ])
        .arg(&path)
        .output()
        .unwrap_or_else(|error| panic!("tsc is required for this generated-code regression: {error}"));

    assert!(
        checked.status.success(),
        "tsc rejected the emitted assertions:\n{}\n{source}",
        String::from_utf8_lossy(&checked.stdout)
    );
}
