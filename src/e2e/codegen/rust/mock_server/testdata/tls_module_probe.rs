// Appended to the generated `mock_server.rs`, so it can read the certificate the module keeps
// private.

mod support;

fn probe_route(path: &'static str, status: u16, body: &str, headers: &[(&str, &str)]) -> MockRoute {
    MockRoute {
        path,
        method: "GET",
        status,
        body: body.to_string(),
        is_streaming: false,
        stream_chunks: Vec::new(),
        headers: headers
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect(),
        delay_ms: None,
        stream_chunk_delay_ms: None,
    }
}

#[tokio::test]
async fn in_process_server_serves_tls() {
    let server = MockServer::start(vec![
        probe_route("/", 302, "", &[("location", "{{mock_tls_origin}}/secure")]),
        probe_route("/secure", 200, "over tls", &[]),
    ])
    .await;

    support::assert_tls_redirect(&server.url, || tls_identity().certificate_pem.clone()).await;
}
