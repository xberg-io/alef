//! Cross-backend guard: no generated decode of JSON or host values into a type that holds a secret
//! may hand the parser's message on, because that message quotes the refused value.

use crate::backends::csharp::CsharpBackend;
use crate::backends::dart::DartBackend;
use crate::backends::extendr::ExtendrBackend;
use crate::backends::ffi::FfiBackend;
use crate::backends::java::JavaBackend;
use crate::backends::jni::JniBackend;
use crate::backends::magnus::MagnusBackend;
use crate::backends::napi::NapiBackend;
use crate::backends::php::PhpBackend;
use crate::backends::pyo3::Pyo3Backend;
use crate::backends::rustler::RustlerBackend;
use crate::backends::swift::SwiftBackend;
use crate::backends::wasm::WasmBackend;
use crate::core::backend::{Backend, GeneratedFile};
use crate::core::config::{NewAlefConfig, ResolvedCrateConfig};
use crate::core::ir::{
    ApiSurface, EntrypointDef, EntrypointKind, EnumDef, EnumVariant, FieldDef, FunctionDef, HandlerContractDef,
    MethodDef, ParamDef, RegistrationDef, ServiceDef, TypeDef, TypeRef,
};

const SECRET_TYPES: [&str; 4] = ["BrowserConfig", "CrawlConfig", "AuthConfig", "LoginConfig"];
/// Field initialisers whose decode target is inferred, so the statement never names its type.
const SECRET_FIELDS: [&str; 2] = [" auth: ", " browser: "];
const REDACTED: &str = "details omitted";

fn field(name: &str, ty: TypeRef, sensitive: bool) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        sensitive,
        ..Default::default()
    }
}

fn struct_def(name: &str, field: FieldDef) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("test_lib::{name}"),
        fields: vec![field],
        has_default: true,
        has_serde: true,
        is_clone: true,
        ..Default::default()
    }
}

fn param(name: &str, ty: TypeRef) -> ParamDef {
    ParamDef {
        name: name.to_string(),
        ty,
        ..Default::default()
    }
}

fn function(name: &str, params: Vec<ParamDef>) -> FunctionDef {
    FunctionDef {
        name: name.to_string(),
        rust_path: format!("test_lib::{name}"),
        params,
        return_type: TypeRef::String,
        error_type: Some("Error".to_string()),
        ..Default::default()
    }
}

fn api() -> ApiSurface {
    let named = |name: &str| TypeRef::Named(name.to_string());
    ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![
            struct_def(
                "BrowserConfig",
                field("endpoint_headers", TypeRef::Vec(Box::new(TypeRef::String)), true),
            ),
            struct_def(
                "CrawlConfig",
                field("browser", TypeRef::Optional(Box::new(named("BrowserConfig"))), false),
            ),
            struct_def("LoginConfig", field("auth", named("AuthConfig"), false)),
            struct_def("PlainConfig", field("name", TypeRef::String, false)),
            TypeDef {
                name: "Crawler".to_string(),
                rust_path: "test_lib::Crawler".to_string(),
                is_trait: true,
                is_opaque: true,
                methods: [
                    ("configure", named("CrawlConfig")),
                    (
                        "profiles",
                        TypeRef::Map(Box::new(TypeRef::String), Box::new(named("CrawlConfig"))),
                    ),
                ]
                .into_iter()
                .map(|(name, return_type)| MethodDef {
                    name: name.to_string(),
                    params: vec![param("seed", named("PlainConfig"))],
                    return_type,
                    error_type: Some("Error".to_string()),
                    ..Default::default()
                })
                .collect(),
                ..Default::default()
            },
        ],
        functions: vec![
            function("crawl", vec![param("config", named("CrawlConfig"))]),
            function(
                "crawl_all",
                vec![param("configs", TypeRef::Vec(Box::new(named("CrawlConfig"))))],
            ),
            function("login", vec![param("config", named("LoginConfig"))]),
            function("plain", vec![param("config", named("PlainConfig"))]),
            FunctionDef {
                sanitized: true,
                ..function(
                    "connect",
                    vec![ParamDef {
                        sanitized: true,
                        original_type: Some("Vec<(BrowserConfig, String)>".to_string()),
                        ..param("pairs", TypeRef::Vec(Box::new(TypeRef::String)))
                    }],
                )
            },
        ],
        enums: vec![EnumDef {
            name: "AuthConfig".to_string(),
            rust_path: "test_lib::AuthConfig".to_string(),
            variants: [
                ("Bearer", field("token", TypeRef::String, true)),
                ("Delegated", field("browser", named("BrowserConfig"), false)),
            ]
            .into_iter()
            .map(|(name, payload)| EnumVariant {
                name: name.to_string(),
                fields: vec![payload],
                ..Default::default()
            })
            .collect(),
            serde_tag: Some("type".to_string()),
            has_serde: true,
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn config(language: &str) -> ResolvedCrateConfig {
    let languages = match language {
        "jni" => "\"jni\", \"kotlin_android\"".to_string(),
        _ => format!("\"{language}\""),
    };
    let toml = format!(
        "[workspace]\nlanguages = [{languages}]\n[[crates]]\nname = \"test-lib\"\n\
         sources = [\"src/lib.rs\"]\n[[crates.trait_bridges]]\ntrait_name = \"Crawler\"\n\
         register_fn = \"register_crawler\"\nregistry_getter = \"test_lib::registry\"\n"
    );
    // PHP refuses a callback bridge, so its surface is configured without one. ~keep
    let toml = match language {
        "php" => toml
            .split("[[crates.trait_bridges]]")
            .next()
            .unwrap_or_default()
            .to_string(),
        _ => toml,
    };
    // PHP refuses service handlers unless the project accepts them. ~keep
    let toml = match language {
        "php" => format!("{toml}[crates.php]\nallow_service_handler_callbacks = true\n"),
        _ => toml,
    };
    let config: NewAlefConfig = toml::from_str(&toml).expect("valid config");
    config.resolve().expect("config resolves").remove(0)
}

/// The statement that starts at a decode call: up to the `;` that ends it, or to the end of the
/// block around it.
fn statement_at(source: &str) -> &str {
    let mut depth = 0_i32;
    for (index, c) in source.char_indices() {
        match c {
            '(' | '{' | '[' => depth += 1,
            ')' | '}' | ']' => depth -= 1,
            ';' if depth <= 0 => return &source[..index],
            _ => {}
        }
        if depth < -1 {
            return &source[..index];
        }
    }
    source
}

/// Every decode of the generated Rust into a secret-bearing type that reports its failure.
fn reporting_decodes(source: &str) -> Vec<&str> {
    [
        "serde_json::from_str",
        "serde_json::from_value",
        "serde_wasm_bindgen::from_value",
    ]
    .iter()
    .flat_map(|call| source.match_indices(call))
    .filter_map(|(start, _)| {
        let line_start = source[..start].rfind('\n').map_or(0, |newline| newline + 1);
        let statement = statement_at(&source[start..]);
        let declared = &source[line_start..start];
        let names_a_secret = SECRET_TYPES.iter().any(|name| {
            declared.contains(name)
                || SECRET_FIELDS.iter().any(|field| declared.ends_with(field))
                || statement
                    .split(['(', '{'])
                    .next()
                    .is_some_and(|head| head.contains(name))
        });
        let reports = !statement
            .trim_end()
            .trim_end_matches(['}', ' ', '\n'])
            .ends_with(".map_err(|_| error)")
            && ["map_err", "unwrap_or_else", "expect(", ")?", "Err("]
                .iter()
                .any(|report| statement.contains(report));
        (names_a_secret && reports).then_some(statement)
    })
    .collect()
}

/// The generated Rust of `files`, after checking that each file parses.
fn parsed_rust(files: &[GeneratedFile], language: &str) -> String {
    let rust_files = files
        .iter()
        .filter(|file| file.path.extension().is_some_and(|extension| extension == "rs"));
    for file in rust_files.clone() {
        if let Err(error) = syn::parse_file(&file.content) {
            panic!("{language} emits unparsable {}: {error}", file.path.display());
        }
    }
    rust_files
        .map(|file| file.content.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

fn generated_bindings(backend: &dyn Backend, language: &str) -> String {
    let files = backend
        .generate_bindings(&api(), &config(language))
        .unwrap_or_else(|error| panic!("{language} bindings: {error:#}"));
    parsed_rust(&files, language)
}

fn assert_no_leak(rust: &str, language: &str) {
    let leaks: Vec<&str> = reporting_decodes(rust)
        .into_iter()
        .filter(|statement| !statement.contains(REDACTED))
        .collect();
    assert!(
        leaks.is_empty(),
        "{language} quotes the input:\n{}",
        leaks.join("\n---\n")
    );
    assert!(
        rust.contains(REDACTED),
        "{language} generated no redacted decode:\n{rust}"
    );
    assert!(
        !rust.contains("invalid JSON for PlainConfig"),
        "{language} redacts a type without a secret"
    );
}

fn assert_redacts(backend: &dyn Backend, language: &str) {
    assert_no_leak(&generated_bindings(backend, language), language);
}

#[test]
fn csharp_from_json_omits_the_parser_message_for_a_secret_bearing_record() {
    let files = CsharpBackend
        .generate_bindings(&api(), &config("csharp"))
        .expect("C# bindings");
    let source = |name: &str| {
        &files
            .iter()
            .find(|file| file.path.file_name().is_some_and(|file_name| file_name == name))
            .unwrap_or_else(|| panic!("no {name}"))
            .content
    };

    assert!(source("CrawlConfig.cs").contains(REDACTED));
    assert!(!source("CrawlConfig.cs").contains("e.Message"));
    assert!(source("PlainConfig.cs").contains("e.Message"));
}

macro_rules! redaction_tests {
    ($($test:ident: $backend:expr, $language:literal;)*) => {
        $(
            #[test]
            fn $test() {
                assert_redacts(&$backend, $language);
            }
        )*
    };
}

redaction_tests! {
    python_redacts: Pyo3Backend, "python";
    node_redacts: NapiBackend, "node";
    wasm_redacts: WasmBackend, "wasm";
    php_redacts: PhpBackend, "php";
    ruby_redacts: MagnusBackend, "ruby";
    r_redacts: ExtendrBackend, "r";
    elixir_redacts: RustlerBackend, "elixir";
    ffi_redacts: FfiBackend, "ffi";
    dart_redacts: DartBackend, "dart";
    swift_redacts: SwiftBackend, "swift";
    jni_redacts: JniBackend, "jni";
}

fn omitted(name: &str) -> String {
    format!("invalid value for {name} (details omitted: they can quote a secret)")
}

#[test]
fn wasm_redacts_the_inferred_decode_of_a_required_data_enum_field() {
    let rust = generated_bindings(&WasmBackend, "wasm");
    let expected = format!(
        "auth: serde_wasm_bindgen::from_value(val.auth.clone()).map_err(|_| String::from(\"{}\"))\
         .unwrap_or_else(|error| wasm_bindgen::throw_val(wasm_bindgen::JsValue::from_str(&error.to_string())))",
        omitted("AuthConfig")
    );

    assert!(rust.contains(&expected), "{rust}");
}

#[test]
fn r_constructor_redacts_the_inferred_decode_of_a_data_enum_field() {
    let rust = generated_bindings(&ExtendrBackend, "r");
    let expected = format!(
        "let parsed = serde_json::from_value(serde_json::Value::String(v)).map_err(|_| String::from(\"{}\"))\n            \
         .map_err(|e| extendr_api::Error::Other(format!(\"invalid value for `auth`: {{e}}\")))?;",
        omitted("AuthConfig")
    );

    assert!(rust.contains(&expected), "{rust}");
}

#[test]
fn python_factory_redacts_only_a_secret_bearing_dto() {
    let mut api = api();
    api.enums[0].variants.push(EnumVariant {
        name: "Plain".to_string(),
        fields: vec![field("settings", TypeRef::Named("PlainConfig".to_string()), false)],
        ..Default::default()
    });
    let files = Pyo3Backend
        .generate_bindings(&api, &config("python"))
        .expect("Python bindings");
    let rust = parsed_rust(&files, "python");
    let expected = format!(
        "browser: __alef_coerce_dto(py, browser, __ALEF_WIRE_BROWSER_CONFIG)\
         .map_err(|_| pyo3::exceptions::PyValueError::new_err(\"{}\"))?",
        omitted("BrowserConfig")
    );

    assert!(rust.contains(&expected), "{rust}");
    assert!(
        rust.contains("settings: __alef_coerce_dto(py, settings, __ALEF_WIRE_PLAIN_CONFIG)?"),
        "{rust}"
    );
}

fn java_source(api: &ApiSurface, name: &str) -> String {
    JavaBackend
        .generate_bindings(api, &config("java"))
        .expect("Java bindings")
        .into_iter()
        .find(|file| file.path.file_name().is_some_and(|file_name| file_name == name))
        .unwrap_or_else(|| panic!("no {name}"))
        .content
}

#[test]
fn java_json_util_omits_the_parser_message_and_cause_for_secret_bearing_classes() {
    let source = java_source(&api(), "JsonUtil.java");

    assert!(
        source.contains("Set.of(\"AuthConfig\", \"BrowserConfig\", \"CrawlConfig\", \"LoginConfig\")"),
        "{source}"
    );
    let guard = source.find("if (isSecretBearing(targetClass))").expect("guard");
    let omitted_at = source.find(REDACTED).expect("redacted message");
    let quoted_at = source.find("e.getMessage()").expect("plain message");
    assert!(guard < omitted_at && omitted_at < quoted_at, "{source}");
}

/// Compiles the emitted `isSecretBearing` with `javac` and runs it over array classes.
#[test]
fn java_json_util_treats_an_array_of_a_secret_bearing_class_as_secret_bearing() {
    let source = java_source(&api(), "JsonUtil.java");
    let names = source
        .lines()
        .find(|line| line.contains("Set<String> SECRET_BEARING"))
        .expect("secret names");
    let start = source
        .find("    private static boolean isSecretBearing")
        .expect("guard");
    let end = start + source[start..].find("\n    }\n").expect("guard end") + "\n    }\n".len();
    let harness = format!(
        "public final class Probe {{\n{names}\n{}\
         static final class AuthConfig {{ static final class Basic {{}} }}\n\
         static final class PlainConfig {{}}\n\
         public static void main(String[] args) {{\n\
         if (!isSecretBearing(AuthConfig[].class)) throw new AssertionError(\"array\");\n\
         if (!isSecretBearing(AuthConfig[][].class)) throw new AssertionError(\"nested array\");\n\
         if (!isSecretBearing(AuthConfig.Basic[].class)) throw new AssertionError(\"variant array\");\n\
         if (isSecretBearing(PlainConfig[].class)) throw new AssertionError(\"plain array\");\n\
         }}\n}}\n",
        &source[start..end]
    );
    let directory = tempfile::tempdir().expect("probe directory");
    std::fs::write(directory.path().join("Probe.java"), harness).expect("probe source");

    for (program, argument) in [("javac", "Probe.java"), ("java", "Probe")] {
        let output = std::process::Command::new(program)
            .arg(argument)
            .current_dir(directory.path())
            .output()
            .unwrap_or_else(|error| panic!("{program}: {error}"));
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    }
}

#[test]
fn java_json_util_keeps_the_parser_message_without_secrets() {
    let mut api = api();
    api.types.retain(|item| item.name == "PlainConfig");
    api.functions.retain(|item| item.name == "plain");
    api.enums.clear();
    let source = java_source(&api, "JsonUtil.java");

    assert!(source.contains("e.getMessage()"), "{source}");
    assert!(!source.contains(REDACTED), "{source}");
}

#[test]
fn java_untagged_wrapper_omits_the_parser_message_for_a_secret_bearing_enum() {
    let mut api = api();
    api.enums.push(EnumDef {
        name: "Credential".to_string(),
        rust_path: "test_lib::Credential".to_string(),
        variants: vec![EnumVariant {
            name: "Token".to_string(),
            fields: vec![field("_0", TypeRef::String, true)],
            is_tuple: true,
            ..Default::default()
        }],
        serde_untagged: true,
        has_serde: true,
        ..Default::default()
    });
    let source = java_source(&api, "Credential.java");

    assert!(source.contains(REDACTED), "{source}");
    assert!(!source.contains("from JSON: \" + e.getMessage()"), "{source}");
}

/// [`api`] with a service whose callback replies with a secret-bearing DTO.
fn service_api() -> ApiSurface {
    let named = |name: &str| TypeRef::Named(name.to_string());
    let method = |name: &str, params: Vec<ParamDef>| MethodDef {
        name: name.to_string(),
        params,
        return_type: TypeRef::Unit,
        ..Default::default()
    };
    ApiSurface {
        services: vec![ServiceDef {
            name: "App".to_string(),
            rust_path: "test_lib::App".to_string(),
            constructor: method("new", Vec::new()),
            configurators: vec![method("configure", vec![param("config", named("CrawlConfig"))])],
            registrations: vec![RegistrationDef {
                method: "route".to_string(),
                callback_param: "handler".to_string(),
                callback_contract: "Handler".to_string(),
                metadata_params: vec![param("path", TypeRef::String)],
                receiver: None,
                return_type: TypeRef::Unit,
                error_type: None,
                doc: String::new(),
                variants: Vec::new(),
                path_param_constraints: Vec::new(),
                handler_shape: Default::default(),
            }],
            entrypoints: vec![EntrypointDef {
                method: "run".to_string(),
                kind: EntrypointKind::Run,
                is_async: true,
                params: Vec::new(),
                return_type: TypeRef::Unit,
                error_type: Some("Error".to_string()),
                doc: String::new(),
            }],
            doc: String::new(),
            cfg: None,
        }],
        handler_contracts: vec![HandlerContractDef {
            trait_name: "Handler".to_string(),
            rust_path: "test_lib::Handler".to_string(),
            dispatch: method("handle", vec![param("request", named("PlainConfig"))]),
            optional_methods: Vec::new(),
            wire_request_type: Some("PlainConfig".to_string()),
            wire_response_type: Some("CrawlConfig".to_string()),
            dispatch_extra_params: Vec::new(),
            wire_param_name: None,
            dispatch_return_type: None,
            response_adapter: None,
            doc: String::new(),
        }],
        ..api()
    }
}

macro_rules! service_redaction_tests {
    ($($test:ident: $backend:expr, $language:literal;)*) => {
        $(
            #[test]
            fn $test() {
                let files = $backend
                    .generate_service_api(&service_api(), &config($language))
                    .unwrap_or_else(|error| panic!("{} service API: {error:#}", $language));
                assert_no_leak(&parsed_rust(&files, $language), $language);
            }
        )*
    };
}

service_redaction_tests! {
    python_service_redacts: Pyo3Backend, "python";
    node_service_redacts: NapiBackend, "node";
    php_service_redacts: PhpBackend, "php";
    ruby_service_redacts: MagnusBackend, "ruby";
    r_service_redacts: ExtendrBackend, "r";
    elixir_service_redacts: RustlerBackend, "elixir";
    ffi_service_redacts: FfiBackend, "ffi";
    dart_service_redacts: DartBackend, "dart";
    jni_service_redacts: JniBackend, "jni";
}
