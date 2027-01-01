use super::*;

fn extracted_error() -> ErrorDef {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("lib.rs");
    std::fs::write(
        &path,
        r#"
        #[derive(thiserror::Error, Debug)]
        pub enum SampleError {
            #[error("unit")]
            Unit,
            #[error("limited")]
            Limited { limit: u32 },
            #[error("flagged")]
            Flagged { is_transient: bool },
        }
        impl SampleError {
            pub fn status_code(&self) -> u16 { 503 }
            pub fn is_transient(&self) -> bool { true }
            pub fn error_type(&self) -> &'static str { "busy" }
            pub fn retry_after(&self) -> Option<std::time::Duration> { None }
        }
        "#,
    )
    .unwrap();
    let api = crate::extract::extractor::extract(&[path.as_path()], "sample_core", "0.0.0", None).unwrap();
    let error = api.errors.into_iter().next().unwrap();
    assert_eq!(error.methods.len(), 4);
    error
}

#[test]
fn bridge_payload_carries_the_introspection_method_values() {
    let api = crate::core::ir::ApiSurface {
        errors: vec![extracted_error()],
        ..Default::default()
    };
    let producer = crate::backends::swift::gen_rust_crate::bridge_error::definition(&api, "sample_core");
    for expected in [
        r#"serde_json::to_string(&e.is_transient())"#,
        r#"payload.insert("@is_transient".to_string(), value)"#,
        r#"serde_json::to_string(&e.error_type())"#,
        r#"payload.insert("@error_type".to_string(), value)"#,
    ] {
        assert!(producer.contains(expected), "{expected} missing from {producer}");
    }
}

#[test]
fn generated_error_properties_return_the_bridged_values_in_swift() {
    let directory = tempfile::tempdir().unwrap();
    let Ok(swiftc) = which::which_in("swiftc", std::env::var_os("PATH"), directory.path()) else {
        assert!(std::env::var_os("ALEF_REQUIRE_SWIFT").is_none(), "swiftc required");
        return;
    };
    let mut declaration = String::new();
    emit_errors(&[extracted_error()], "SampleCore", &mut declaration, &SwiftMapper);
    let source = crate::backends::swift::template_env::render(
        "error_methods_probe.swift.jinja",
        crate::alef_context! { declaration => declaration },
    );
    let path = directory.path().join("main.swift");
    let binary = directory.path().join("probe");
    std::fs::write(&path, source).unwrap();
    let compilation = std::process::Command::new(swiftc)
        .current_dir(directory.path())
        .arg("-warnings-as-errors")
        .arg(&path)
        .arg("-o")
        .arg(&binary)
        .output()
        .unwrap();
    assert!(
        compilation.status.success(),
        "{}",
        String::from_utf8_lossy(&compilation.stderr)
    );
    let run = std::process::Command::new(binary)
        .current_dir(directory.path())
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
}

#[test]
fn a_second_duration_method_keeps_every_variant_in_the_bridge_conversion() {
    // The extractor keeps only `retry_after`; a second delay method reaches the backend only through a
    // hand-built IR, and has no bridge accessor. ~keep
    let mut error = extracted_error();
    for (name, return_type) in [
        ("cooldown", TypeRef::Optional(Box::new(TypeRef::Duration))),
        ("window", TypeRef::Duration),
    ] {
        error.methods.push(MethodDef {
            name: name.to_string(),
            return_type,
            ..error.methods[0].clone()
        });
    }
    let api = crate::core::ir::ApiSurface {
        errors: vec![error.clone()],
        ..Default::default()
    };
    let producer = crate::backends::swift::gen_rust_crate::bridge_error::definition(&api, "sample_core");
    assert!(
        !producer.contains("@cooldown") && !producer.contains("@window"),
        "{producer}"
    );

    let mut declaration = String::new();
    emit_errors(&[error], "SampleCore", &mut declaration, &SwiftMapper);
    for case in ["self = .unit(", "self = .limited(", "self = .flagged("] {
        assert!(declaration.contains(case), "{case} missing from {declaration}");
    }
}
