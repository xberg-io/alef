//! Runs generated HTTP tests against a canned response, so a header assertion is judged by whether the client's
//! own test passes or fails, not by the text that was emitted.

use std::io::{Read, Write};

use crate::e2e::fixture::Fixture;

/// `gzip("a")`.
const GZIP_BODY: [u8; 21] = [
    0x1f, 0x8b, 0x08, 0, 0, 0, 0, 0, 0, 0x13, 0x4b, 0x04, 0, 0x43, 0xbe, 0xb7, 0xe8, 0x01, 0, 0, 0,
];

type Headers = &'static [(&'static str, &'static str)];

/// A case name, the response headers, the expected header and value, and whether the test passes.
pub(crate) type Case = (&'static str, Headers, &'static str, &'static str, bool);

const TOKEN: Headers = &[("X-Token", "abc")];
const GZIP: Headers = &[("Content-Encoding", "gzip")];

pub(crate) const CASES: [Case; 7] = [
    ("absent_ok", &[], "x-token", "<<absent>>", true),
    ("absent_sent", TOKEN, "x-token", "<<absent>>", false),
    ("present_ok", TOKEN, "X-Token", "<<present>>", true),
    ("present_missing", &[], "x-token", "<<present>>", false),
    ("exact_ok", TOKEN, "x-token", "abc", true),
    ("encoding_absent_ok", &[], "content-encoding", "<<absent>>", true),
    ("encoding_absent_sent", GZIP, "content-encoding", "<<absent>>", false),
];

pub(crate) fn fixture(id: &str, header: &str, expected: &str) -> Fixture {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "category": "headers",
        "description": "header probe",
        "http": {
            "handler": {"route": "/", "method": "GET"},
            "request": {"method": "GET", "path": "/"},
            "expected_response": {"status_code": 200, "headers": {header: expected}}
        }
    }))
    .expect("HTTP fixture")
}

/// Answer every request with `headers`, and a gzip body when they declare one. Returns the base URL.
pub(crate) fn serve(headers: Headers) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind probe server");
    let url = format!("http://{}", listener.local_addr().expect("probe address"));
    let body: &[u8] = if headers.iter().any(|(name, _)| *name == "Content-Encoding") {
        &GZIP_BODY
    } else {
        b"a"
    };
    let mut response = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (name, value) in headers {
        response.push_str(&format!("{name}: {value}\r\n"));
    }
    response.push_str("\r\n");
    let response = [response.as_bytes(), body].concat();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut request = Vec::new();
            let mut chunk = [0_u8; 1024];
            while !request.windows(4).any(|end| end == b"\r\n\r\n") {
                match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(read) => request.extend_from_slice(&chunk[..read]),
                }
            }
            let _ = stream.write_all(&response);
        }
    });
    url
}

/// Run every case through `run`, which returns whether the generated test passed and its output.
pub(crate) fn assert_cases(mut run: impl FnMut(usize, &Case, &str) -> (bool, String)) {
    let wrong: Vec<String> = CASES
        .iter()
        .enumerate()
        .filter_map(|(index, case)| {
            let (passed, output) = run(index, case, &serve(case.1));
            (passed != case.4).then(|| format!("{}: passed={passed}\n{output}", case.0))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Whether the command succeeded, with what it printed.
pub(crate) fn outcome(command: &mut std::process::Command) -> (bool, String) {
    let output = command.output().expect("run the generated test");
    let printed = [output.stdout, output.stderr].concat();
    (output.status.success(), String::from_utf8_lossy(&printed).into_owned())
}
