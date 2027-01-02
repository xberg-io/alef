//! Header expectations run against a real server: the `<<absent>>`, `<<present>>` and `<<uuid>>` tokens, and the
//! headers Go's client moves out of `resp.Header`.

use std::path::PathBuf;

use crate::core::config::ResolvedCrateConfig;
use crate::e2e::codegen::go::go_batch::{GoBatchCase, GoBatchLayout, GoCaseOutcome, run_go_batch};
use crate::e2e::codegen::go::{GoTestFileContext, render_test_file};
use crate::e2e::config::E2eConfig;
use crate::e2e::fixture::Fixture;

const CHUNKED: &str = "_, _ = w.Write([]byte(\"a\"))\nw.(http.Flusher).Flush()";
const TRAILER: &str =
    "w.Header().Set(\"Trailer\", \"X-Checksum\")\n_, _ = w.Write([]byte(\"a\"))\nw.Header().Set(\"X-Checksum\", \"1\")";
const GZIP: &str = "w.Header().Set(\"Content-Encoding\", \"gzip\")\nz := gzip.NewWriter(w)\n_, _ = z.Write([]byte(\"a\"))\n_ = z.Close()";
const TOKEN: &str = "w.Header().Set(\"x-token\", \"true\")";
const NOTHING: &str = "";
/// An unchunked response, for which Go leaves the `Trailer` header where it is.
const UNCHUNKED_TRAILER: &str = "conn, buf, _ := w.(http.Hijacker).Hijack()\n_, _ = buf.WriteString(\"HTTP/1.1 200 OK\\r\\nTrailer: X-Checksum\\r\\nContent-Length: 1\\r\\nConnection: close\\r\\n\\r\\na\")\n_ = buf.Flush()\n_ = conn.Close()";

/// A case name, the header, its expectation, the Go handler body and the diagnostic a violation prints.
type Case = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Option<&'static str>,
);

const CASES: [Case; 18] = [
    ("absent_ok", "x-token", "<<absent>>", NOTHING, None),
    ("absent_sent", "x-token", "<<absent>>", TOKEN, Some("want none")),
    ("present_ok", "x-token", "<<present>>", TOKEN, None),
    (
        "present_missing",
        "x-token",
        "<<present>>",
        NOTHING,
        Some("want a value"),
    ),
    (
        "uuid_ok",
        "x-token",
        "<<uuid>>",
        "w.Header().Set(\"x-token\", \"123e4567-e89b-12d3-a456-426614174000\")",
        None,
    ),
    ("uuid_wrong", "x-token", "<<uuid>>", TOKEN, Some("want a UUID")),
    (
        "chunked_absent",
        "transfer-encoding",
        "<<absent>>",
        CHUNKED,
        Some("want none"),
    ),
    ("chunked_present", "Transfer-Encoding", "<<present>>", CHUNKED, None),
    ("chunked_exact", "transfer-encoding", "chunked", CHUNKED, None),
    (
        "unchunked_present",
        "transfer-encoding",
        "<<present>>",
        NOTHING,
        Some("want a value"),
    ),
    ("trailer_absent", "trailer", "<<absent>>", TRAILER, Some("want none")),
    ("trailer_present", "trailer", "<<present>>", TRAILER, None),
    ("trailer_exact", "trailer", "x-checksum", TRAILER, None),
    ("unchunked_trailer", "trailer", "x-checksum", UNCHUNKED_TRAILER, None),
    (
        "trailer_missing",
        "trailer",
        "<<present>>",
        CHUNKED,
        Some("want a value"),
    ),
    ("gzip_absent", "content-encoding", "<<absent>>", GZIP, Some("want none")),
    ("gzip_present", "content-encoding", "<<present>>", GZIP, None),
    (
        "identity_present",
        "content-encoding",
        "<<present>>",
        NOTHING,
        Some("want a value"),
    ),
];

fn render_header_fixture(header: &str, expected: &str) -> String {
    let fixture: Fixture = serde_json::from_value(serde_json::json!({
        "id": "header_token",
        "category": "headers",
        "description": "header token",
        "http": {
            "handler": {"route": "/", "method": "GET"},
            "request": {"method": "GET", "path": "/"},
            "expected_response": {"status_code": 200, "headers": {header: expected}}
        }
    }))
    .expect("HTTP fixture");
    render_test_file(
        "headers",
        &[&fixture],
        GoTestFileContext {
            go_module_path: "github.com/example/sample",
            import_alias: "pkg",
            e2e_config: &E2eConfig::default(),
            adapters: &[],
            data_enum_names: &std::collections::HashSet::new(),
            config: &ResolvedCrateConfig::default(),
            type_defs: &[],
            enums: &[],
            errors: &[],
            functions: &[],
            crate_facts: None,
        },
    )
}

fn server_source(handler: &str) -> String {
    let gzip = if handler.contains("gzip.") {
        "\t\"compress/gzip\"\n"
    } else {
        ""
    };
    format!(
        "package e2e_test\n\nimport (\n{gzip}\t\"net/http\"\n\t\"net/http/httptest\"\n\t\"os\"\n)\n\n\
         func init() {{\n\tserver := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {{\n\
         {handler}\n\t}}))\n\t_ = os.Setenv(\"SUT_URL\", server.URL)\n}}\n"
    )
}

#[test]
fn header_tokens_are_asserted_by_the_generated_go_test() {
    let cases: Vec<GoBatchCase> = CASES
        .iter()
        .map(|(name, header, expected, handler, _)| GoBatchCase {
            name: (*name).to_owned(),
            files: vec![
                ("headers_test.go".to_owned(), render_header_fixture(header, expected)),
                ("server_test.go".to_owned(), server_source(handler)),
            ],
        })
        .collect();
    let layout = GoBatchLayout {
        root_files: vec![(
            PathBuf::from("go.mod"),
            "module example.com/headers\n\ngo 1.26\n".to_owned(),
        )],
        module_dir: PathBuf::new(),
        module_path: "example.com/headers".to_owned(),
        extra_args: Vec::new(),
    };
    let Some(report) = run_go_batch(&layout, &cases) else {
        return;
    };

    let inventory: Vec<String> = cases.iter().map(|case| case.name.clone()).collect();
    report.assert_inventory(&inventory);
    for (name, _, _, _, diagnostic) in CASES {
        match diagnostic {
            None => report.assert_outcome(name, GoCaseOutcome::Passed),
            Some(diagnostic) => {
                report.assert_outcome(name, GoCaseOutcome::Failed);
                report.assert_output_contains(name, diagnostic);
            }
        }
    }
    assert_eq!(report.total_test_cases(), CASES.len());
}
