//! GH#1327: a documentation call that omits a parameter the C ABI takes by handle must build
//! the type's default, because the bridge rejects handle `0` unless the parameter is `Option`.

use super::*;
use crate::core::ir::{FunctionDef, MethodDef, ParamDef, TypeDef, TypeRef};

const HEADER: &str = concat!(
    "#include <stdint.h>\n",
    "typedef uint64_t SampleHandle;\n",
    "SampleHandle sample_extract_options_default(void);\n",
    "void sample_extract_options_free(SampleHandle options);\n",
    "SampleHandle sample_extract(const char *text, SampleHandle options);\n",
    "void sample_extract_result_free(SampleHandle result);\n",
);

fn options_type() -> TypeDef {
    TypeDef {
        name: "ExtractOptions".into(),
        has_default: true,
        methods: vec![MethodDef {
            name: "default".into(),
            is_static: true,
            return_type: TypeRef::Named("ExtractOptions".into()),
            ..MethodDef::default()
        }],
        ..TypeDef::default()
    }
}

fn snippet(options_is_optional: bool) -> String {
    let fixture = Fixture {
        id: "extract_text".into(),
        description: "Extract text".into(),
        input: serde_json::json!({"text": "hello"}),
        ..Fixture::default()
    };
    let arg = |name: &str, arg_type: &str, optional: bool| crate::e2e::config::ArgMapping {
        name: name.into(),
        field: format!("input.{name}"),
        arg_type: arg_type.into(),
        optional,
        owned: true,
        element_type: None,
        go_type: None,
        vec_inner_is_ref: false,
        trait_name: None,
    };
    let mut e2e = E2eConfig::default();
    e2e.call.function = "extract".into();
    e2e.call.args = vec![arg("text", "string", false), arg("options", "json_object", true)];
    e2e.call.overrides.insert(
        "c".into(),
        crate::core::config::e2e::CallOverride {
            header: Some("sample_ffi.h".into()),
            ..Default::default()
        },
    );
    let options_ty = TypeRef::Named("ExtractOptions".into());
    let functions = [FunctionDef {
        name: "extract".into(),
        params: vec![
            ParamDef {
                name: "text".into(),
                ty: TypeRef::String,
                ..ParamDef::default()
            },
            ParamDef {
                name: "options".into(),
                ty: options_ty,
                optional: options_is_optional,
                ..ParamDef::default()
            },
        ],
        return_type: TypeRef::Named("ExtractResult".into()),
        error_type: Some("SampleError".into()),
        ..FunctionDef::default()
    }];
    let config = ResolvedCrateConfig {
        name: "sample".into(),
        ..ResolvedCrateConfig::default()
    };
    render_c_snippet(&fixture, &e2e, &config, &[options_type()], &[], &functions).expect("snippet renders")
}

#[test]
fn an_omitted_required_handle_is_built_from_the_type_default_and_released() {
    let rendered = snippet(false);
    assert!(
        rendered.contains("SampleHandle options_handle = sample_extract_options_default();"),
        "{rendered}"
    );
    assert!(
        rendered.contains("sample_extract(\"hello\", options_handle)"),
        "{rendered}"
    );
    assert!(
        rendered.contains("sample_extract_options_free(options_handle);"),
        "{rendered}"
    );
    assert!(
        rendered.contains("if (result == 0) { return EXIT_FAILURE; }"),
        "{rendered}"
    );
    super::snippet_regressions::compile_snippet(&rendered, "sample_ffi.h", HEADER);
}

#[test]
fn an_omitted_optional_handle_stays_the_none_sentinel() {
    let rendered = snippet(true);
    assert!(rendered.contains("sample_extract(\"hello\", 0)"), "{rendered}");
    assert!(!rendered.contains("_default()"), "{rendered}");
    super::snippet_regressions::compile_snippet(&rendered, "sample_ffi.h", HEADER);
}

/// Run the snippet against a bridge that, like the generated one, rejects handle `0`.
#[test]
fn the_snippet_succeeds_only_when_the_extraction_does() {
    let Some(compiler) = ["cc", "clang", "gcc"]
        .into_iter()
        .find(|candidate| which::which(candidate).is_ok())
    else {
        return;
    };
    let directory = tempfile::tempdir().expect("temporary C snippet directory");
    std::fs::write(directory.path().join("sample_ffi.h"), HEADER).expect("write header");
    std::fs::write(directory.path().join("snippet.c"), snippet(false)).expect("write snippet");
    for (default_handle, succeeds) in [("7", true), ("0", false)] {
        let bridge = format!(
            "#include \"sample_ffi.h\"\n\
             SampleHandle sample_extract_options_default(void) {{ return {default_handle}; }}\n\
             void sample_extract_options_free(SampleHandle options) {{ (void)options; }}\n\
             SampleHandle sample_extract(const char *text, SampleHandle options) {{ (void)text; return options; }}\n\
             void sample_extract_result_free(SampleHandle result) {{ (void)result; }}\n"
        );
        std::fs::write(directory.path().join("bridge.c"), bridge).expect("write bridge");
        let binary = directory.path().join(format!("snippet_{default_handle}"));
        let built = std::process::Command::new(compiler)
            .current_dir(directory.path())
            .args(["-std=c11", "snippet.c", "bridge.c", "-I.", "-o"])
            .arg(&binary)
            .status()
            .expect("run C compiler");
        assert!(built.success(), "snippet links against the bridge");
        let run = std::process::Command::new(&binary).status().expect("run snippet");
        assert_eq!(run.success(), succeeds, "default handle {default_handle}");
    }
}
