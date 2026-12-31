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
    let mut lines = std::io::BufReader::new(child.stdout.take().expect("stdout"))
        .lines()
        .map(|line| line.expect("read stdout"));
    let mut next = |prefix: &str| {
        lines
            .find_map(|line| line.strip_prefix(prefix).map(str::to_owned))
            .unwrap_or_else(|| panic!("no {prefix} line"))
    };
    let shared = next("MOCK_SERVER_URL=");
    let servers: serde_json::Value = serde_json::from_str(&next("MOCK_SERVERS=")).expect("MOCK_SERVERS JSON");
    let origin = |id: &str| servers[id].as_str().expect("dedicated fixture listener").to_owned();
    let pem = std::fs::read_to_string(&certificate).expect("exported certificate");

    let redirect = support::get(&origin("tls_redirect"), "/").await;
    let dedicated_tls = support::tls_authority(support::location(&redirect));
    support::assert_verified_tls(dedicated_tls, "/secure", &pem).await;

    // The shared listener has its own sibling, serving the namespaced routes.
    let redirect = support::get(&shared, "/fixtures/tls_redirect").await;
    let shared_tls = support::tls_authority(support::location(&redirect));
    assert_ne!(shared_tls, dedicated_tls);
    support::assert_verified_tls(shared_tls, "/fixtures/tls_redirect/secure", &pem).await;

    let page = support::get(&origin("tls_body_file"), "/").await;
    let (_, link) = page.split_once("\r\n\r\n").expect("response body");
    support::assert_verified_tls(support::tls_authority(link), "/secure", &pem).await;

    drop(child.stdin.take());
    assert!(child.wait().expect("mock-server exits").success());
}
