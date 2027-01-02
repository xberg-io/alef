//! A Swift caller catches the typed error of the Rust crate, not a bare `RustString`.
//!
//! The error carries the kind, the HTTP status and the retry delay of the Rust error. The Rust
//! bridge crate builds one `AlefBridgeError` for every failed call, and the Swift facade converts
//! it once, in `alefBridgedCall` / `alefBridgedCallAsync`, before it reaches the caller.

use alef::backends::swift::SwiftBackend;
use alef::core::backend::Backend;
use alef::core::config::{ResolvedCrateConfig, new_config::NewAlefConfig};
use alef::core::ir::{
    ApiSurface, CoreWrapper, ErrorDef, ErrorVariant, FieldDef, FunctionDef, MethodDef, ParamDef, PrimitiveType, TypeRef,
};

fn config() -> ResolvedCrateConfig {
    let toml = r#"
[workspace]
languages = ["swift"]

[[crates]]
name = "demo-crate"
sources = ["src/lib.rs"]
"#;
    let cfg: NewAlefConfig = toml::from_str(toml).expect("test config must parse");
    cfg.resolve().expect("test config must resolve").remove(0)
}

fn field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        ..FieldDef::default()
    }
}

fn variant(name: &str, fields: Vec<FieldDef>) -> ErrorVariant {
    ErrorVariant {
        name: name.to_string(),
        message_template: Some(name.to_string()),
        is_unit: fields.is_empty(),
        fields,
        ..ErrorVariant::default()
    }
}

fn method(name: &str, return_type: TypeRef) -> MethodDef {
    MethodDef {
        name: name.to_string(),
        return_type,
        receiver: Some(alef::core::ir::ReceiverKind::Ref),
        ..MethodDef::default()
    }
}

/// An error shaped like a client library error: one variant carries a status, one a retry delay,
/// one carries neither, and the type reports `status_code` and `retry_after`.
fn api() -> ApiSurface {
    let error = ErrorDef {
        name: "ServiceError".to_string(),
        rust_path: "demo::ServiceError".to_string(),
        variants: vec![
            variant(
                "Authentication",
                vec![
                    field("message", TypeRef::String),
                    field("status", TypeRef::Primitive(PrimitiveType::U16)),
                ],
            ),
            variant(
                "RateLimited",
                vec![
                    field("message", TypeRef::String),
                    field("retry_after", TypeRef::Optional(Box::new(TypeRef::Duration))),
                ],
            ),
            variant("CapacityExceeded", vec![field("message", TypeRef::String)]),
            variant("Timeout", vec![]),
        ],
        methods: vec![
            method("status_code", TypeRef::Primitive(PrimitiveType::U16)),
            method("retry_after", TypeRef::Optional(Box::new(TypeRef::Duration))),
        ],
        exception_base: None,
        original_rust_path: String::new(),
        doc: String::new(),
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    };
    let function = |name: &str, is_async: bool| FunctionDef {
        name: name.to_string(),
        rust_path: format!("demo::{name}"),
        params: vec![ParamDef {
            name: "input".to_string(),
            ty: TypeRef::String,
            optional: false,
            default: None,
            sanitized: false,
            typed_default: None,
            is_ref: false,
            is_mut: false,
            newtype_wrapper: None,
            original_type: None,
            map_is_ahash: false,
            map_key_is_cow: false,
            vec_inner_is_ref: false,
            map_is_btree: false,
            core_wrapper: CoreWrapper::None,
        }],
        return_type: TypeRef::String,
        is_async,
        error_type: Some("ServiceError".to_string()),
        ..FunctionDef::default()
    };
    ApiSurface {
        crate_name: "demo".to_string(),
        version: "0.1.0".to_string(),
        functions: vec![function("send", false), function("send_later", true)],
        errors: vec![error],
        ..ApiSurface::default()
    }
}

fn generated() -> Vec<alef::core::backend::GeneratedFile> {
    SwiftBackend.generate_bindings(&api(), &config()).unwrap()
}

fn file<'a>(files: &'a [alef::core::backend::GeneratedFile], name: &str) -> &'a str {
    &files
        .iter()
        .find(|f| f.path.file_name().and_then(|n| n.to_str()) == Some(name))
        .unwrap_or_else(|| panic!("{name} must be generated"))
        .content
}

#[test]
fn the_bridge_crate_reads_kind_status_and_retry_delay_from_the_rust_error() {
    let files = generated();
    let lib = file(&files, "lib.rs");

    assert!(lib.contains("type AlefBridgeError;"), "{lib}");
    assert!(
        lib.contains("fn send(input: String) -> Result<String, AlefBridgeError>;"),
        "a fallible bridge function must return the bridge error, not a String: {lib}"
    );
    assert!(
        lib.contains("demo::ServiceError::RateLimited {"),
        "the kind is the variant name of the Rust error: {lib}"
    );
    assert!(
        lib.contains("status: i32::from(e.status_code())"),
        "the status comes from the Rust error: {lib}"
    );
    assert!(
        lib.contains("retry_after_ms: e.retry_after().map_or(-1, |d| i64::try_from(d.as_millis())"),
        "the retry delay comes from the Rust error in milliseconds: {lib}"
    );
    assert!(
        lib.contains("demo::send(input).map_err(alef_bridge_error)"),
        "the shim must convert the core error with the central function: {lib}"
    );
}

#[test]
fn the_swift_error_is_built_from_the_bridge_error_with_status_and_retry_delay() {
    let files = generated();
    let swift = &files[0].content;

    assert!(
        swift.contains("init?(bridgeError error: RustBridge.AlefBridgeError)"),
        "{swift}"
    );
    assert!(
        swift.contains("self = .authentication(message: try alefBridgeErrorField(error, \"message\", as: (String).self), status: UInt16(clamping: status), retryAfter: retryAfterMs < 0 ? nil : Duration.milliseconds(retryAfterMs))"),
        "a variant with a status field gets the status of the bridge error: {swift}"
    );
    assert!(
        swift.contains(
            "self = .rateLimited(message: try alefBridgeErrorField(error, \"message\", as: (String).self), retryAfter: retryAfterMs < 0 ? nil : Duration.milliseconds(retryAfterMs), status: UInt16(clamping: status))"
        ),
        "a variant with a retry delay gets it, and a variant without a status field gets one: {swift}"
    );
    assert!(
        swift.contains("self = .timeout(message: message, status: UInt16(clamping: status), retryAfter: retryAfterMs < 0 ? nil : Duration.milliseconds(retryAfterMs))"),
        "a unit variant keeps its case and gains the message and status: {swift}"
    );
    assert!(
        swift.contains("public var kind: String"),
        "the caller reads the kind of the error: {swift}"
    );
    assert!(
        swift.contains("case .rateLimited: return \"RateLimited\""),
        "the kind is the variant name of the Rust error: {swift}"
    );
}

#[test]
fn every_bridge_call_goes_through_the_conversion_helpers() {
    let files = generated();
    let swift = &files[0].content;

    assert!(
        swift.contains("func alefBridgedCall<T>(_ body: () throws -> T) throws -> T"),
        "{swift}"
    );
    assert!(
        swift.contains("func alefBridgedCallAsync<T>(_ body: () async throws -> T) async throws -> T"),
        "{swift}"
    );
    assert!(
        swift.contains("try alefBridgedCall { try RustBridge.send(_rb_input) }"),
        "a synchronous forwarder must convert the thrown bridge error: {swift}"
    );
    assert!(
        swift.contains("try await alefBridgedCallAsync { try await RustBridge.sendLater(_rb_input) }"),
        "an asynchronous forwarder must convert the thrown bridge error: {swift}"
    );
    assert!(
        swift.matches("RustBridge.send(").count() == 1 && swift.matches("RustBridge.sendLater(").count() == 1,
        "no fallible call may reach the caller without the conversion: {swift}"
    );
}

#[test]
fn the_bridge_error_is_a_swift_error() {
    let files = generated();
    let conformance = file(&files, "ZSwiftBridgeError.swift");

    assert!(
        conformance.contains("extension AlefBridgeError: Swift.Error, @unchecked Sendable"),
        "{conformance}"
    );
}

#[test]
fn bridge_error_accessors_use_the_swift_names_called_by_the_facade() {
    let files = generated();
    let rust = file(&files, "lib.rs");
    assert!(rust.contains("#[swift_bridge(swift_name = \"errorType\")]\n        fn error_type"));
}

#[test]
fn arbitrary_error_payloads_are_transported_instead_of_fabricated() {
    let mut input = api();
    input.errors[0].variants.push(variant(
        "Rejected",
        vec![
            field("request_id", TypeRef::String),
            field("attempt", TypeRef::Primitive(PrimitiveType::U32)),
            field("recoverable", TypeRef::Primitive(PrimitiveType::Bool)),
            field("detail", TypeRef::Optional(Box::new(TypeRef::String))),
        ],
    ));
    let files = SwiftBackend.generate_bindings(&input, &config()).unwrap();
    let rust = file(&files, "lib.rs");
    let swift = &files[0].content;
    assert!(rust.contains("fn payload(self: &AlefBridgeError) -> String;"), "{rust}");
    assert!(rust.contains("serde_json::to_string(__alef_field_0)"), "{rust}");
    assert!(
        swift.contains("alefBridgeErrorField(error, \"request_id\", as: (String).self)"),
        "{swift}"
    );
    assert!(
        !swift.contains("requestId: \"\", attempt: 0, recoverable: false, detail: nil"),
        "{swift}"
    );
}

#[test]
fn generated_swift_preserves_error_payloads_and_refuses_missing_values() {
    let Ok(swiftc) = which::which("swiftc") else {
        assert!(std::env::var_os("ALEF_REQUIRE_SWIFT").is_none(), "swiftc required");
        return;
    };
    let mut input = api();
    input.errors[0].variants.push(variant(
        "Rejected",
        vec![
            field("request_id", TypeRef::String),
            field("attempt", TypeRef::Primitive(PrimitiveType::U32)),
            field("recoverable", TypeRef::Primitive(PrimitiveType::Bool)),
            field("detail", TypeRef::Optional(Box::new(TypeRef::String))),
        ],
    ));
    let files = SwiftBackend.generate_bindings(&input, &config()).unwrap();
    let swift = &files[0].content;
    let start = swift.find("public enum ServiceError:").expect("typed error enum");
    let end = swift.find("func alefBridgedCall<T>").expect("bridge helper boundary");
    let source = include_str!("swift_error_payload_harness.swift")
        .replace("// GENERATED_ERROR_SURFACE ~keep", &swift[start..end]);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("main.swift");
    let binary = directory.path().join("probe");
    std::fs::write(&path, source).unwrap();
    let output = std::process::Command::new(swiftc)
        .args(["-warnings-as-errors"])
        .arg(&path)
        .arg("-o")
        .arg(&binary)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(std::process::Command::new(binary).status().unwrap().success());
}

const LOCAL_VALIDATION_SOURCE: &str = r#"
    #[derive(Debug, thiserror::Error)]
    pub enum SampleError {
        #[error("{message}")]
        Validation { message: String, #[source] source: Option<Box<dyn std::error::Error + Send + Sync>> },
    }
    impl SampleError {
        pub fn status_code(&self) -> u16 { 422 }
        pub fn is_transient(&self) -> bool { false }
        pub fn error_type(&self) -> &'static str { "validation" }
        pub fn retry_after(&self) -> Option<std::time::Duration> { None }
    }

    #[derive(serde::Serialize, serde::Deserialize, Default)]
    pub enum Provider { #[default] Cpu, Gpu }

    #[derive(serde::Serialize, serde::Deserialize, Default)]
    pub struct Config { pub provider: Provider }

    pub fn provider() -> Provider { Provider::Cpu }
    pub fn load_provider() -> Result<Provider, SampleError> { Ok(Provider::Cpu) }
    pub fn config() -> Config { Config::default() }
"#;

/// #1612: Swift raises `validation` itself for an unknown raw value, with only a message and a
/// source, so the values added for the introspection methods need defaults.
#[test]
fn locally_raised_validation_errors_compile_when_cases_carry_method_values() {
    let Ok(swiftc) = which::which("swiftc") else {
        assert!(std::env::var_os("ALEF_REQUIRE_SWIFT").is_none(), "swiftc required");
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let source_path = directory.path().join("lib.rs");
    std::fs::write(&source_path, LOCAL_VALIDATION_SOURCE).unwrap();
    let extracted = alef::extract::extractor::extract(&[source_path.as_path()], "demo", "0.1.0", None).unwrap();
    let files = SwiftBackend.generate_bindings(&extracted, &config()).unwrap();
    let swift = &files[0].content;

    let start = swift.find("public enum SampleError:").expect("typed error enum");
    let end = swift.find("func alefBridgedCall<T>").expect("bridge helper boundary");
    let constructions: Vec<&str> = swift
        .match_indices("throw SampleError.validation(")
        .map(|(at, _)| {
            let call = &swift[at..];
            &call[..call
                .find("rawValue)")
                .or_else(|| call.find("_rbRawValue)"))
                .expect("source argument")]
        })
        .collect();
    assert!(
        constructions.len() >= 2,
        "a DTO field and a forwarder raise it:\n{swift}"
    );

    let mut harness = include_str!("swift_error_payload_harness.swift")
        .split("// GENERATED_ERROR_SURFACE ~keep")
        .next()
        .unwrap()
        .to_string();
    harness.push_str(&swift[start..end]);
    for (index, call) in constructions.iter().enumerate() {
        let argument = if call.ends_with("_rb") {
            "_rbRawValue"
        } else {
            "rawValue"
        };
        let call = call.trim_end_matches("_rb");
        harness.push_str(&format!(
            "\nfunc raise{index}() throws {{\n    let {argument} = \"x\"\n    {call}{argument})\n}}\n"
        ));
    }
    let path = directory.path().join("main.swift");
    std::fs::write(&path, harness).unwrap();
    let output = std::process::Command::new(swiftc)
        .arg("-typecheck")
        .arg(&path)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}
