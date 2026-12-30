//! Every C snippet checks what it allocates, once, and releases it on each early return.

use super::*;
use crate::core::ir::{FunctionDef, MethodDef, ParamDef, TypeDef, TypeRef};

fn arg(name: &str, arg_type: &str, optional: bool) -> crate::e2e::config::ArgMapping {
    crate::e2e::config::ArgMapping {
        name: name.into(),
        field: format!("input.{name}"),
        arg_type: arg_type.into(),
        optional,
        owned: true,
        element_type: None,
        go_type: None,
        vec_inner_is_ref: false,
        trait_name: None,
    }
}

fn snippet(
    function: &str,
    args: Vec<crate::e2e::config::ArgMapping>,
    overrides: crate::core::config::e2e::CallOverride,
    input: serde_json::Value,
    type_defs: &[TypeDef],
    functions: &[FunctionDef],
) -> String {
    let fixture = Fixture {
        id: "sample".into(),
        description: "Sample".into(),
        input,
        preserve_input_urls: true,
        ..Fixture::default()
    };
    snippet_of(fixture, function, args, overrides, type_defs, functions)
}

fn snippet_of(
    fixture: Fixture,
    function: &str,
    args: Vec<crate::e2e::config::ArgMapping>,
    overrides: crate::core::config::e2e::CallOverride,
    type_defs: &[TypeDef],
    functions: &[FunctionDef],
) -> String {
    let mut e2e = E2eConfig::default();
    e2e.call.function = function.into();
    e2e.call.args = args;
    e2e.call.overrides.insert(
        "c".into(),
        crate::core::config::e2e::CallOverride {
            header: Some("sample_ffi.h".into()),
            ..overrides
        },
    );
    let config = ResolvedCrateConfig {
        name: "sample".into(),
        ..ResolvedCrateConfig::default()
    };
    render_c_snippet(&fixture, &e2e, &config, type_defs, &[], functions).expect("snippet renders")
}

fn main_body(rendered: &str) -> &str {
    let start = rendered.find("int main(void) {\n").expect("main") + "int main(void) {\n".len();
    &rendered[start..]
}

#[test]
fn an_engine_factory_snippet_checks_the_config_the_engine_and_the_result() {
    let rendered = snippet(
        "scrape",
        Vec::new(),
        crate::core::config::e2e::CallOverride {
            c_engine_factory: Some("CrawlConfig".into()),
            result_type: Some("CrawlResult".into()),
            prefix: Some("sample".into()),
            ..Default::default()
        },
        serde_json::json!({"url": "https://example.com"}),
        &[],
        &[],
    );
    assert_eq!(
        main_body(&rendered),
        concat!(
            "    SampleHandle config_handle = sample_crawl_config_from_json(\"{}\");\n",
            "    if (config_handle == 0) {\n",
            "        return EXIT_FAILURE;\n",
            "    }\n",
            "    SampleHandle engine = sample_create_engine(config_handle);\n",
            "    if (engine == 0) {\n",
            "        sample_crawl_config_free(config_handle);\n",
            "        return EXIT_FAILURE;\n",
            "    }\n",
            "    sample_crawl_config_free(config_handle);\n",
            "    char url[2048];\n",
            "    snprintf(url, sizeof(url), \"%s\", \"https://example.com\");\n",
            "    SampleHandle result = sample_scrape(engine, url);\n",
            "    if (result == 0) {\n",
            "        sample_crawl_engine_handle_free(engine);\n",
            "        return EXIT_FAILURE;\n",
            "    }\n",
            "    sample_crawl_result_free(result);\n",
            "    sample_crawl_engine_handle_free(engine);\n",
            "    return EXIT_SUCCESS;\n",
            "}\n",
        )
    );
}

#[test]
fn a_scalar_result_is_checked_and_the_file_buffer_released() {
    let rendered = snippet(
        "count",
        vec![arg("data", "bytes", false)],
        crate::core::config::e2e::CallOverride {
            raw_c_result_type: Some("uintptr_t".into()),
            ..Default::default()
        },
        serde_json::json!({"data": "sample.bin"}),
        &[],
        &[FunctionDef {
            name: "count".into(),
            params: vec![ParamDef {
                name: "data".into(),
                ty: TypeRef::Bytes,
                ..ParamDef::default()
            }],
            return_type: TypeRef::Primitive(crate::core::ir::PrimitiveType::Usize),
            error_type: Some("SampleError".into()),
            ..FunctionDef::default()
        }],
    );
    assert_eq!(
        main_body(&rendered),
        concat!(
            "    FILE *data_file = fopen(\"sample.bin\", \"rb\");\n",
            "    if (data_file == NULL) return EXIT_FAILURE;\n",
            "    fseek(data_file, 0, SEEK_END);\n",
            "    long data_size = ftell(data_file);\n",
            "    if (data_size < 0) { fclose(data_file); return EXIT_FAILURE; }\n",
            "    rewind(data_file);\n",
            "    uint8_t *data_buf = malloc(data_size > 0 ? (size_t)data_size : 1);\n",
            "    if (data_buf == NULL) { fclose(data_file); return EXIT_FAILURE; }\n",
            "    if (fread(data_buf, 1, (size_t)data_size, data_file) != (size_t)data_size) { free(data_buf); fclose(data_file); return EXIT_FAILURE; }\n",
            "    fclose(data_file);\n",
            "    uintptr_t result = sample_count(data_buf, (uintptr_t)data_size);\n",
            "    if (sample_last_error_code() != 0) { free(data_buf); return EXIT_FAILURE; }\n",
            "    free(data_buf);\n",
            "    (void)result;\n",
            "    return EXIT_SUCCESS;\n",
            "}\n",
        )
    );
}

#[test]
fn two_omitted_parameters_of_one_type_get_their_own_handles() {
    let options = TypeRef::Named("Options".into());
    let type_defs = [
        TypeDef {
            name: "Client".into(),
            is_opaque: true,
            methods: vec![MethodDef {
                name: "compare".into(),
                params: ["left", "right"]
                    .map(|name| ParamDef {
                        name: name.into(),
                        ty: options.clone(),
                        ..ParamDef::default()
                    })
                    .to_vec(),
                return_type: TypeRef::Named("Comparison".into()),
                ..MethodDef::default()
            }],
            ..TypeDef::default()
        },
        TypeDef {
            name: "Options".into(),
            methods: vec![MethodDef {
                name: "default".into(),
                is_static: true,
                return_type: options.clone(),
                ..MethodDef::default()
            }],
            ..TypeDef::default()
        },
    ];
    let rendered = snippet(
        "compare",
        vec![arg("left", "json_object", true), arg("right", "json_object", true)],
        crate::core::config::e2e::CallOverride {
            client_factory: Some("create_client".into()),
            ..Default::default()
        },
        serde_json::json!({}),
        &type_defs,
        &[],
    );
    assert_eq!(
        main_body(&rendered),
        concat!(
            "    const char* api_key = getenv(\"API_KEY\");\n",
            "    SampleHandle options_handle = sample_options_default();\n",
            "    if (options_handle == 0) {\n",
            "        return EXIT_FAILURE;\n",
            "    }\n",
            "    SampleHandle right_handle = sample_options_default();\n",
            "    if (right_handle == 0) {\n",
            "        sample_options_free(options_handle);\n",
            "        return EXIT_FAILURE;\n",
            "    }\n",
            "    SampleHandle client = sample_create_client(api_key, NULL, (uint64_t)-1, (uint32_t)-1, NULL);\n",
            "    if (client == 0) {\n",
            "        sample_options_free(right_handle);\n",
            "        sample_options_free(options_handle);\n",
            "        return EXIT_FAILURE;\n",
            "    }\n",
            "    SampleHandle result = sample_default_client_compare(client, options_handle, right_handle);\n",
            "    if (result == 0) {\n",
            "        sample_default_client_free(client);\n",
            "        sample_options_free(right_handle);\n",
            "        sample_options_free(options_handle);\n",
            "        return EXIT_FAILURE;\n",
            "    }\n",
            "    sample_comparison_free(result);\n",
            "    sample_options_free(options_handle);\n",
            "    sample_options_free(right_handle);\n",
            "    sample_default_client_free(client);\n",
            "    return EXIT_SUCCESS;\n",
            "}\n",
        )
    );
}

/// A published failure example must not report success when the call it documents succeeds.
#[test]
fn an_engine_factory_failure_snippet_checks_the_result() {
    let fixture = Fixture {
        id: "sample".into(),
        description: "Sample".into(),
        input: serde_json::json!({"url": "https://example.com"}),
        preserve_input_urls: true,
        assertions: vec![crate::e2e::fixture::Assertion {
            assertion_type: "error".into(),
            ..Default::default()
        }],
        ..Fixture::default()
    };
    let rendered = snippet_of(
        fixture,
        "scrape",
        Vec::new(),
        crate::core::config::e2e::CallOverride {
            c_engine_factory: Some("CrawlConfig".into()),
            result_type: Some("CrawlResult".into()),
            prefix: Some("sample".into()),
            ..Default::default()
        },
        &[],
        &[],
    );
    assert!(
        rendered.contains(concat!(
            "    SampleHandle result = sample_scrape(engine, url);\n",
            "    if (result != 0) {\n",
            "        if (result != 0) sample_crawl_result_free(result);\n",
            "        sample_crawl_engine_handle_free(engine);\n",
            "        return EXIT_FAILURE;\n",
            "    }\n",
            "    sample_crawl_engine_handle_free(engine);\n",
            "    return EXIT_SUCCESS;\n",
        )),
        "{rendered}"
    );
}

#[test]
fn a_handle_name_is_never_declared_twice() {
    let mut taken: Vec<(String, String)> = Vec::new();
    for arg in ["options", "options", "options", "options_2"] {
        let name = test_function::unused_handle_name(&taken, "options", arg);
        taken.push((arg.to_string(), name));
    }
    let names: Vec<&str> = taken.iter().map(|(_, name)| name.as_str()).collect();
    assert_eq!(
        names,
        [
            "options_handle",
            "options_2_handle",
            "options_3_handle",
            "options_2_2_handle"
        ]
    );
}

/// GH#1349: every JSON literal of an e2e test is written with the mock server at run time.
#[test]
fn engine_actions_and_byte_requests_substitute_mock_urls() {
    let fixture = Fixture {
        id: "sample".into(),
        input: serde_json::json!({"actions": [{"goto": "$mock_url/a"}], "request": {"url": "$mock_url/b"}}),
        ..Fixture::default()
    };
    let resolver = FieldResolver::new(
        &Default::default(),
        &Default::default(),
        &Default::default(),
        &Default::default(),
        &Default::default(),
    );
    let sources = FieldConfigSources {
        result_fields: EffectiveConfigSource::Global,
        fields: EffectiveConfigSource::Global,
    };
    let mut engine = String::new();
    render_engine_factory_test_function(
        &mut engine,
        &fixture,
        "sample",
        "interact",
        "result",
        &resolver,
        &Default::default(),
        &Default::default(),
        "InteractResult",
        "CrawlConfig",
        false,
        false,
        false,
        None,
        &[],
        &sources,
    )
    .expect("renders");
    let mut bytes = String::new();
    call_patterns::render_bytes_test_function(
        &mut bytes,
        &fixture,
        "sample",
        "speech",
        "result",
        &[arg("request", "json_object", false)],
        "SpeechRequest",
        "SpeechResponse",
        "create_client",
        "Client",
        false,
        false,
        &[],
        false,
    );
    assert!(
        engine.contains("const char* actions_json = actions_mock_json;"),
        "{engine}"
    );
    assert!(
        bytes.contains("sample_speech_request_from_json(speech_request_handle_mock_json);"),
        "{bytes}"
    );
    for out in [engine, bytes] {
        assert!(!out.contains("\"$mock_url") && !out.contains("$mock_url/"), "{out}");
    }
}
