//! Drives the generated standalone `mock-server` binary.

mod support;

use std::io::BufRead;
use std::process::{Command, Stdio};

#[tokio::test]
async fn standalone_binary_serves_tls() {
    let certificate = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("mock-server.pem");
    let _ = std::fs::remove_file(&certificate);
    let mut child = Command::new(env!("CARGO_BIN_EXE_mock-server"))
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures"))
        .env("ALEF_MOCK_TLS_CERT_OUT", &certificate)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn mock-server");
    let stdout = std::io::BufReader::new(child.stdout.take().expect("stdout"));
    let servers = stdout
        .lines()
        .map(|line| line.expect("read stdout"))
        .find_map(|line| line.strip_prefix("MOCK_SERVERS=").map(str::to_owned))
        .expect("MOCK_SERVERS line");
    let servers: serde_json::Value = serde_json::from_str(&servers).expect("MOCK_SERVERS JSON");
    let base_url = servers["tls_redirect"].as_str().expect("dedicated fixture listener");

    support::assert_tls_redirect(base_url, || {
        std::fs::read_to_string(&certificate).expect("exported certificate")
    })
    .await;

    drop(child.stdin.take());
    assert!(child.wait().expect("mock-server exits").success());
}
