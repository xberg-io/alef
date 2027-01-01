//! Regression tests for recorded constructor signatures meeting the first-class field skip: a
//! recorded signature may still name a field the classifier omits, and that name must be dropped
//! instead of failing generation or emitting a redeclared initializer.
use super::*;
use crate::backends::swift::gen_bindings::SwiftBackend;
use crate::core::backend::Backend;
use crate::core::config::{NewAlefConfig, ResolvedCrateConfig};

fn swift_config() -> ResolvedCrateConfig {
    let toml_src =
        "[workspace]\nlanguages = [\"swift\"]\n[[crates]]\nname = \"test-lib\"\nsources = [\"src/lib.rs\"]\n";
    let cfg: NewAlefConfig = toml::from_str(toml_src).expect("test config must parse");
    cfg.resolve().expect("test config must resolve").remove(0)
}

fn generated_swift_module(api: &ApiSurface, marker: &str) -> String {
    let files = SwiftBackend
        .generate_bindings(api, &swift_config())
        .expect("swift generation must succeed");
    files
        .into_iter()
        .filter(|file| file.path.extension().is_some_and(|extension| extension == "swift"))
        .find(|file| file.content.contains(marker))
        .unwrap_or_else(|| panic!("no emitted Swift file contains {marker:?}"))
        .content
}

fn named_field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        ..Default::default()
    }
}

fn serde_struct(name: &str, fields: Vec<FieldDef>) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("demo::{name}"),
        has_serde: true,
        fields,
        ..Default::default()
    }
}

fn browser_config() -> TypeDef {
    let mut ty = serde_struct(
        "BrowserConfig",
        vec![
            named_field("name", TypeRef::String),
            named_field("timeout", TypeRef::Duration),
            named_field("overall_timeout", TypeRef::Duration),
            FieldDef {
                name: "retries".to_string(),
                ty: TypeRef::Primitive(PrimitiveType::U32),
                typed_default: Some(DefaultValue::IntLiteral(3)),
                ..Default::default()
            },
        ],
    );
    ty.has_default = true;
    ty.version.legacy_constructor_fields = vec!["name".into(), "timeout".into()];
    ty.version.constructor_history = vec![vec!["name".into(), "timeout".into(), "overall_timeout".into()]];
    ty
}

/// #1013: a recorded constructor signature still names a field that the first-class classifier
/// omits (`Duration`). The real `BrowserConfig` carries `#[serde(default)]`, so an absent
/// `timeout` key is legal and the type stays first-class. The struct holds the field untyped, which
/// no recorded signature can name, so the recorded signature must drop it instead of failing. Both
/// the legacy and the history signature reduce to the same visible prefix, so exactly one overload
/// may be emitted — a second identical `init` is a redeclaration in Swift.
#[tracing_test::traced_test]
#[test]
fn a_recorded_field_without_a_typed_form_is_dropped_from_the_recorded_initializers() {
    let mut ty = browser_config();
    ty.serde_container_default = true;
    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![ty],
        ..Default::default()
    };

    let module = generated_swift_module(&api, "public struct BrowserConfig");

    assert!(
        module.contains("public struct BrowserConfig: Codable, Sendable, Hashable"),
        "the containing type must stay first-class:\n{module}"
    );
    assert!(module.contains("public let name: String"), "{module}");
    assert!(
        module.contains("public let timeout: JSONValue?") && module.contains("public let overallTimeout: JSONValue?"),
        "the fields without a typed form must be held untyped:\n{module}"
    );
    assert!(
        module.contains(
            "public init(name: String, timeout: JSONValue? = nil, overallTimeout: JSONValue? = nil, retries: UInt32 = 3)"
        ),
        "the canonical initializer keeps the representable extension field:\n{module}"
    );
    assert_eq!(
        module.matches("    public init(name: String) {").count(),
        1,
        "the legacy and history signatures both reduce to `name` and must emit exactly one overload:\n{module}"
    );
    assert!(
        module.contains("self.init(name: name, timeout: nil, overallTimeout: nil, retries: 3)"),
        "the surviving recorded field must forward to the canonical initializer:\n{module}"
    );

    let mut initializers: Vec<&str> = module
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("public init(") && !line.starts_with("public init(from "))
        .collect();
    let emitted = initializers.len();
    initializers.sort_unstable();
    initializers.dedup();
    assert_eq!(
        initializers.len(),
        emitted,
        "Swift rejects a redeclared initializer:\n{module}"
    );

    logs_assert(|lines: &[&str]| {
        if lines.iter().any(|line| {
            line.contains("BrowserConfig") && line.contains("timeout") && line.contains("recorded initializer")
        }) {
            Ok(())
        } else {
            Err(format!(
                "expected a warning naming the recorded initializer and the dropped field, got: {lines:?}"
            ))
        }
    });
}

/// Without the container-level `#[serde(default)]`, the same required `timeout` field cannot be
/// omitted: the first-class struct would encode without a key the core requires, so `intoRust()`
/// would throw for every value. The type must keep the opaque alias instead.
#[tracing_test::traced_test]
#[test]
fn without_a_container_default_the_required_duration_field_keeps_the_alias() {
    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![browser_config()],
        ..Default::default()
    };

    let known = compute_first_class_dto_names(&api, &HashSet::new());
    assert!(
        !known.contains("BrowserConfig"),
        "a required unrepresentable field must keep the type out of the first-class set: {known:?}"
    );

    let module = generated_swift_module(&api, "public typealias BrowserConfig = RustBridge.BrowserConfig");
    assert!(
        module.contains("public typealias BrowserConfig = RustBridge.BrowserConfig"),
        "the type must stay reachable through the bridge alias:\n{module}"
    );
    assert!(
        !module.contains("public struct BrowserConfig"),
        "the type must not become a struct whose `intoRust()` omits a required key:\n{module}"
    );
    logs_assert(|lines: &[&str]| {
        if lines
            .iter()
            .any(|line| line.contains("BrowserConfig") && line.contains("timeout") && line.contains("required field"))
        {
            Ok(())
        } else {
            Err(format!(
                "expected a warning naming the owner and the required omitted fields, got: {lines:?}"
            ))
        }
    });
}

/// #1566: the recorded signature equals the typed fields, but the canonical initializer also takes
/// the untyped one, so a released function reference needs its own overload.
#[test]
fn a_recorded_signature_without_the_untyped_field_gets_its_own_initializer() {
    let optional = |name: &str, ty: TypeRef| FieldDef {
        optional: true,
        ..named_field(name, ty)
    };
    let mut ty = serde_struct(
        "BatchResult",
        vec![
            named_field("url", TypeRef::String),
            optional("result", TypeRef::Duration),
            optional("error", TypeRef::String),
        ],
    );
    ty.has_default = true;
    ty.serde_container_default = true;
    ty.version.constructor_history = vec![vec!["url".into(), "error".into()]];
    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![ty],
        ..Default::default()
    };

    let module = generated_swift_module(&api, "public struct BatchResult");

    assert!(module.contains("result: JSONValue? = nil"), "{module}");
    assert!(
        module.contains("    public init(url: String, error: String? = nil) {"),
        "{module}"
    );
    assert!(
        module.contains("self.init(url: url, result: nil, error: error)"),
        "{module}"
    );
}
