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

async fn start_redirect() -> (MockServer, String) {
    let server = MockServer::start(vec![
        probe_route("/", 302, "", &[("location", "{{mock_tls_origin}}/secure")]),
        probe_route("/secure", 200, "over tls", &[]),
    ])
    .await;
    let redirect = support::get(&server.url, "/").await;
    let authority = support::tls_authority(support::location(&redirect)).to_string();
    (server, authority)
}

/// Stopping a server aborts its tasks asynchronously, so the port closes shortly after.
async fn assert_port_closes(authority: &str) {
    for _ in 0..200 {
        if tokio::net::TcpStream::connect(authority).await.is_err() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("TLS port {authority} is still accepting");
}

#[tokio::test]
async fn in_process_server_serves_tls_until_stopped() {
    let (server, authority) = start_redirect().await;
    support::assert_verified_tls(&authority, "/secure", &tls_identity().certificate_pem).await;
    server.shutdown();
    assert_port_closes(&authority).await;

    let (server, authority) = start_redirect().await;
    tokio::net::TcpStream::connect(&authority)
        .await
        .expect("listening before drop");
    drop(server);
    assert_port_closes(&authority).await;
}
