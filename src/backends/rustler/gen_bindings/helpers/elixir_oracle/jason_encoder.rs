use ahash::AHashSet;
use std::collections::HashMap;

use super::super::conversions::gen_elixir_struct_module;
use crate::core::ir::{DefaultValue, FieldDef, PrimitiveType, TypeDef, TypeRef};

fn marker_struct() -> TypeDef {
    let mut timeout_secs = FieldDef {
        name: "timeout_secs".to_string(),
        ty: TypeRef::Optional(Box::new(TypeRef::Primitive(PrimitiveType::U64))),
        optional: true,
        ..Default::default()
    };
    timeout_secs.typed_default = Some(DefaultValue::FunctionCall(
        "my_lib::Config::default_timeout".to_string(),
    ));
    let maybe_name = FieldDef {
        name: "maybe_name".to_string(),
        ty: TypeRef::Optional(Box::new(TypeRef::String)),
        optional: true,
        ..Default::default()
    };
    let mut required_count = FieldDef {
        name: "required_count".to_string(),
        ty: TypeRef::Primitive(PrimitiveType::U64),
        ..Default::default()
    };
    required_count.typed_default = Some(DefaultValue::IntLiteral(7));
    TypeDef {
        name: "Config".to_string(),
        rust_path: "my_lib::Config".to_string(),
        original_rust_path: "my_lib::Config".to_string(),
        has_default: true,
        has_serde: true,
        fields: vec![timeout_secs, maybe_name, required_count],
        ..Default::default()
    }
}

#[test]
#[ignore = "evaluates generated Elixir through the real `elixir` toolchain; \
            run with `cargo test --lib elixir_oracle -- --ignored`"]
fn generated_struct_jason_encoder_preserves_explicit_nil_and_drops_only_markers() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("config.ex");
    std::fs::write(
        &source,
        gen_elixir_struct_module(
            &marker_struct(),
            super::APP_MODULE,
            &HashMap::new(),
            &AHashSet::new(),
            &AHashSet::new(),
            &AHashSet::new(),
        ),
    )
    .unwrap();
    let script = directory.path().join("check.exs");
    std::fs::write(&script, include_str!("jason_encoder.exs")).unwrap();
    let result = crate::core::tool_command("elixir")
        .arg(&script)
        .arg(&source)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "generated struct Jason encoder oracle failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(String::from_utf8(result.stdout).unwrap().trim(), "JASON_ENCODER_OK");
}
