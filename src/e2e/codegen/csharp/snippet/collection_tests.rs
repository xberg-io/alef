//! Collection arguments and DTO fields in documentation snippets must use the binding's C#
//! element types, and import them without relying on implicit usings (alef#1394).

use super::*;
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{FieldDef, FunctionDef, ParamDef, PrimitiveType, TypeDef, TypeRef};
use crate::e2e::config::{ArgMapping, CallConfig, E2eConfig};
use crate::e2e::fixture::Fixture;

fn vec_of(inner: TypeRef) -> TypeRef {
    TypeRef::Vec(Box::new(inner))
}

fn dto(name: &str, fields: Vec<(&str, TypeRef)>) -> TypeDef {
    TypeDef {
        name: name.into(),
        fields: fields
            .into_iter()
            .map(|(name, ty)| FieldDef {
                name: name.into(),
                ty,
                ..FieldDef::default()
            })
            .collect(),
        ..TypeDef::default()
    }
}

fn type_defs() -> Vec<TypeDef> {
    let u32_type = TypeRef::Primitive(PrimitiveType::U32);
    vec![
        dto(
            "Vectors",
            vec![
                ("data", vec_of(TypeRef::Primitive(PrimitiveType::F32))),
                ("pages", TypeRef::Optional(Box::new(vec_of(u32_type.clone())))),
                ("weights", TypeRef::Map(Box::new(TypeRef::String), Box::new(u32_type))),
            ],
        ),
        dto("Table", vec![("cells", vec_of(vec_of(TypeRef::String)))]),
    ]
}

fn snippet(value: serde_json::Value, element_type: Option<&str>, functions: &[FunctionDef]) -> String {
    let fixture = Fixture {
        id: "collections".into(),
        description: "Collections".into(),
        input: serde_json::json!({ "value": value }),
        ..Fixture::default()
    };
    let call = CallConfig {
        function: "process".into(),
        result_var: "result".into(),
        args: vec![ArgMapping {
            name: "value".into(),
            field: "input.value".into(),
            arg_type: "json_object".into(),
            optional: false,
            owned: false,
            element_type: element_type.map(str::to_string),
            go_type: None,
            vec_inner_is_ref: false,
            trait_name: None,
        }],
        ..CallConfig::default()
    };
    render_snippet_body_with_ir(
        &fixture,
        &E2eConfig {
            call,
            ..E2eConfig::default()
        },
        &ResolvedCrateConfig {
            name: "sample_core".into(),
            ..ResolvedCrateConfig::default()
        },
        &type_defs(),
        &[],
        functions,
    )
    .expect("snippet renders")
}

fn page_list_function() -> Vec<FunctionDef> {
    vec![FunctionDef {
        name: "process".into(),
        params: vec![ParamDef {
            name: "value".into(),
            ty: vec_of(TypeRef::Primitive(PrimitiveType::U32)),
            ..ParamDef::default()
        }],
        ..FunctionDef::default()
    }]
}

/// `(rendered snippet, C# parameter type it is passed to, expected expression)`.
fn cases() -> Vec<(String, &'static str, &'static str)> {
    let functions = page_list_function();
    vec![
        (
            snippet(serde_json::json!([]), Some("u32"), &[]),
            "List<uint>",
            "Process(new List<uint>() {  })",
        ),
        (
            snippet(serde_json::json!([1, 2]), Some("u32"), &[]),
            "List<uint>",
            "Process(new List<uint>() { 1, 2 })",
        ),
        (
            snippet(serde_json::json!([]), None, &functions),
            "List<uint>",
            "Process(new List<uint>() {  })",
        ),
        (
            snippet(serde_json::json!({ "data": [1.0, 0.5] }), Some("Vectors"), &[]),
            "Vectors",
            "Data = new List<float>() { (float)1.0d, (float)0.5d }",
        ),
        (
            snippet(serde_json::json!({ "data": [], "pages": [] }), Some("Vectors"), &[]),
            "Vectors",
            "Data = new List<float>() {  }, Pages = new List<uint>() {  }",
        ),
        (
            snippet(serde_json::json!({ "pages": [3] }), Some("Vectors"), &[]),
            "Vectors",
            "Pages = new List<uint>() { 3 }",
        ),
        (
            snippet(serde_json::json!({ "weights": { "a": 1 } }), Some("Vectors"), &[]),
            "Vectors",
            "Weights = new Dictionary<string, uint>() { [\"a\"] = 1 }",
        ),
        (
            snippet(
                serde_json::json!({ "cells": [["Item", "Qty"], []] }),
                Some("Table"),
                &[],
            ),
            "Table",
            "Cells = new List<List<string>>() { new List<string>() { \"Item\", \"Qty\" }, new List<string>() {  } }",
        ),
    ]
}

#[test]
fn collections_use_binding_element_types_and_import_them() {
    for (body, _, expected) in cases() {
        assert!(body.contains(expected), "expected `{expected}` in:\n{body}");
        assert!(body.contains("using System.Collections.Generic;"), "{body}");
    }
}

/// The generated documentation compiles against the binding's shapes with implicit usings off.
#[test]
fn collection_snippets_compile_with_implicit_usings_disabled() {
    let dotnet = crate::core::tool_command("dotnet").arg("--version").output();
    if !dotnet.is_ok_and(|output| output.status.success()) {
        assert!(
            std::env::var_os("ALEF_REQUIRE_DOTNET").is_none(),
            "ALEF_REQUIRE_DOTNET is set but dotnet is unavailable"
        );
        return;
    }
    let directory = tempfile::tempdir().expect("temp dir");
    let root = directory.path();
    std::fs::write(
        root.join("Snippet.csproj"),
        "<Project Sdk=\"Microsoft.NET.Sdk\"><PropertyGroup><OutputType>Exe</OutputType>\
         <TargetFramework>net10.0</TargetFramework><Nullable>enable</Nullable>\
         <ImplicitUsings>disable</ImplicitUsings></PropertyGroup></Project>\n",
    )
    .expect("write project");

    for (body, parameter, _) in cases() {
        let binding = format!(
            "using System.Collections.Generic;\n\
             namespace SampleCore;\n\
             public sealed class Vectors\n{{\n\
             public List<float> Data {{ get; set; }} = new();\n\
             public List<uint>? Pages {{ get; set; }}\n\
             public Dictionary<string, uint> Weights {{ get; set; }} = new();\n}}\n\
             public sealed class Table\n{{\n\
             public List<List<string>> Cells {{ get; set; }} = new();\n}}\n\
             public static class SampleCoreConverter\n{{\n\
             public static string Process({parameter} value) => \"\";\n}}\n"
        );
        std::fs::write(root.join("Binding.cs"), binding).expect("write binding");
        std::fs::write(root.join("Program.cs"), &body).expect("write snippet");
        let output = crate::core::tool_command("dotnet")
            .args(["build", "--nologo", "-v", "quiet"])
            .current_dir(root)
            .output()
            .expect("run dotnet build");
        assert!(
            output.status.success(),
            "snippet does not compile:\n{body}\n{}",
            String::from_utf8_lossy(&output.stdout)
        );
    }
}
