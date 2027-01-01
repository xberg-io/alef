use crate::e2e::codegen::{MOCK_URL_PLACEHOLDER, mock_url_env_key, value_contains_mock_url_placeholder};
use crate::e2e::escape::escape_c;

pub(super) fn render_c_docs_json(
    variable: &str,
    value: &serde_json::Value,
    files: &[crate::e2e::fixture::FixtureDocsFileInput],
    documentation_snippet: bool,
    fixture_id: &str,
) -> (String, String, String) {
    if files.is_empty() {
        if !documentation_snippet && value_contains_mock_url_placeholder(value) {
            return mock_server_json(variable, value, fixture_id);
        }
        let json = serde_json::to_string(value).unwrap_or_default();
        return (String::new(), format!("\"{}\"", escape_c(&json)), String::new());
    }
    let mut value = value.clone();
    let mut reads = Vec::new();
    for (index, file) in files.iter().enumerate() {
        let marker = format!("__ALEF_DOC_FILE_{index}__");
        let target = if file.field.is_empty() {
            Some(&mut value)
        } else {
            value.pointer_mut(&file.field)
        };
        let Some(target) = target else { continue };
        *target = serde_json::Value::String(marker.clone());
        reads.push((index, marker, file.path.clone()));
    }
    let base = serde_json::to_string(&value).unwrap_or_default();
    let mut setup = crate::e2e::template_env::render(
        "c/docs_json_base.jinja",
        crate::alef_context! { variable => variable, json => escape_c(&base) },
    );
    let mut source = format!("{variable}_json_base");
    for (index, marker, path) in reads {
        let output = format!("{variable}_json_{index}");
        setup.push_str(&crate::e2e::template_env::render(
            "c/docs_file_replace.jinja",
            crate::alef_context! {
                variable => variable,
                index => index,
                path => escape_c(&path),
                marker => escape_c(&format!("\"{marker}\"")),
                source => source,
                source_owned => index > 0,
                output => output,
                documentation_snippet => documentation_snippet,
            },
        ));
        source = output;
    }
    let cleanup =
        crate::e2e::template_env::render("c/docs_json_cleanup.jinja", crate::alef_context! { variable => source });
    (setup, source, cleanup)
}

/// JSON holding mock URL placeholders, written at run time with this fixture's mock server: its
/// own listener when the runner exports one, else its route on the shared server.
fn mock_server_json(variable: &str, value: &serde_json::Value, fixture_id: &str) -> (String, String, String) {
    /// Room for one substituted URL.
    const URL_CAPACITY: usize = 1024;
    let json = serde_json::to_string(value).unwrap_or_default();
    let count = json.matches(MOCK_URL_PLACEHOLDER).count();
    let format = escape_c(&json).replace('%', "%%").replace(MOCK_URL_PLACEHOLDER, "%s");
    let arguments = format!(", {variable}_mock_url").repeat(count);
    let size = json.len() + count * URL_CAPACITY + 1;
    let env_key = mock_url_env_key(fixture_id);
    let setup = format!(
        "    char {variable}_mock_url[{URL_CAPACITY}];\n    \
         const char* {variable}_mock_server = getenv(\"{env_key}\");\n    \
         if ({variable}_mock_server != NULL && {variable}_mock_server[0] != '\\0') {{\n        \
         snprintf({variable}_mock_url, sizeof({variable}_mock_url), \"%s\", {variable}_mock_server);\n    \
         }} else {{\n        \
         const char* {variable}_mock_base = getenv(\"MOCK_SERVER_URL\");\n        \
         assert({variable}_mock_base != NULL && \"MOCK_SERVER_URL is not set: start the mock server or export its address\");\n        \
         snprintf({variable}_mock_url, sizeof({variable}_mock_url), \"%s/fixtures/{fixture_id}\", \
         {variable}_mock_base);\n    \
         }}\n    \
         char {variable}_mock_json[{size}];\n    \
         snprintf({variable}_mock_json, sizeof({variable}_mock_json), \"{format}\"{arguments});\n"
    );
    (setup, format!("{variable}_mock_json"), String::new())
}

#[cfg(test)]
mod tests {
    use super::render_c_docs_json;
    use crate::e2e::fixture::FixtureDocsFileInput;

    #[test]
    fn nested_typed_dto_files_become_runtime_json_byte_arrays() {
        let (setup, expression, cleanup) = render_c_docs_json(
            "request",
            &serde_json::json!({"content": "ignored"}),
            &[FixtureDocsFileInput {
                field: "/content".into(),
                path: "document.pdf".into(),
            }],
            true,
            "document",
        );
        assert!(setup.contains("fopen(\"document.pdf\", \"rb\")"), "{setup}");
        assert!(setup.contains("snprintf"), "{setup}");
        assert_eq!(expression, "request_json_0");
        assert!(cleanup.contains("free(request_json_0)"));
    }

    /// GH#1349: the written JSON names the mock server, from either environment variable.
    #[test]
    fn mock_url_placeholders_are_substituted_when_the_program_runs() {
        let value = serde_json::json!({"a": "$mock_url/v1", "b": "100% $mock_url"});
        let (setup, expression, _) = render_c_docs_json("config", &value, &[], false, "classify");
        let Some(compiler) = ["cc", "clang", "gcc"]
            .into_iter()
            .find(|candidate| which::which(candidate).is_ok())
        else {
            return;
        };
        let directory = tempfile::tempdir().expect("temporary directory");
        let source = format!(
            "#include <assert.h>\n#include <stdio.h>\n#include <stdlib.h>\nint main(void) {{\n{setup}    fputs({expression}, stdout);\n    return 0;\n}}\n"
        );
        std::fs::write(directory.path().join("main.c"), source).expect("write source");
        let binary = directory.path().join("main");
        let built = std::process::Command::new(compiler)
            .args(["-std=c11", "-Wall", "-Werror", "main.c", "-o"])
            .arg(&binary)
            .current_dir(directory.path())
            .status()
            .expect("run compiler");
        assert!(built.success());
        for (variable, url, expected) in [
            ("MOCK_SERVER_CLASSIFY", "http://own", "http://own"),
            ("MOCK_SERVER_URL", "http://shared", "http://shared/fixtures/classify"),
        ] {
            let output = std::process::Command::new(&binary)
                .env_clear()
                .env(variable, url)
                .output()
                .expect("run program");
            assert_eq!(
                String::from_utf8_lossy(&output.stdout),
                format!("{{\"a\":\"{expected}/v1\",\"b\":\"100% {expected}\"}}")
            );
        }
        let output = std::process::Command::new(&binary)
            .env_clear()
            .output()
            .expect("run program");
        assert!(
            !output.status.success(),
            "the program must fail without a server address"
        );
        assert!(String::from_utf8_lossy(&output.stderr).contains("MOCK_SERVER_URL is not set"));
    }
}
