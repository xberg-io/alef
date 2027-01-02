#[cfg(test)]
mod request_counter_and_origins_probe {
    use super::*;

    // -----------------------------------------------------------------------
    // Deterministic, offline-safe unit tests for the loopback probe and the
    // poison-origin branch it feeds. These use IP literals (never a real DNS
    // lookup: `ToSocketAddrs` parses a literal address directly) so the test
    // does not depend on the sandbox's network access or the platform's
    // `*.localhost` wildcard support -- exactly the thing the real probe exists
    // to detect variance in.
    // -----------------------------------------------------------------------

    #[test]
    fn sub_host_resolves_to_loopback_is_true_for_a_loopback_ip_literal() {
        assert!(sub_host_resolves_to_loopback("127.0.0.1"));
    }

    #[test]
    fn sub_host_resolves_to_loopback_is_false_for_a_non_loopback_ip_literal() {
        // 203.0.113.0/24 is RFC 5737 TEST-NET-3: guaranteed non-loopback and never assigned.
        assert!(!sub_host_resolves_to_loopback("203.0.113.5"));
    }

    #[test]
    fn sub_origin_or_poison_uses_the_real_sub_host_when_it_resolves_to_loopback() {
        assert_eq!(
            sub_origin_or_poison("sub.localhost", 4242, true),
            "http://sub.localhost:4242"
        );
    }

    #[test]
    fn sub_origin_or_poison_uses_a_poison_host_when_it_does_not_resolve_to_loopback() {
        assert_eq!(
            sub_origin_or_poison("sub.localhost", 4242, false),
            "http://alef-unresolvable-alt-host.invalid:4242"
        );
    }

    // -----------------------------------------------------------------------
    // The standalone binary's server: request counter.
    // -----------------------------------------------------------------------

    #[test]
    fn a_single_response_fixture_is_served_at_the_root_of_its_own_listener() {
        let directory = std::env::temp_dir().join(format!("alef-root-route-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("create fixture directory");
        std::fs::write(
            directory.join("redirect.json"),
            r#"{"id": "redirect", "mock_response": {"status": 302, "body": "",
                "headers": {"location": "{{mock_origin}}/"}}}"#,
        )
        .expect("write fixture");
        let loaded = load_routes(&directory);
        std::fs::remove_dir_all(&directory).expect("remove fixture directory");
        let routes = &loaded.per_fixture["redirect"];
        assert!(routes.contains_key("/"), "{:?}", routes.keys().collect::<Vec<_>>());
        assert!(routes.contains_key("/fixtures/redirect"));
    }

    fn binary_route(body: &str) -> MockRoute {
        MockRoute {
            status: 200,
            body: body.as_bytes().to_vec(),
            is_streaming: false,
            stream_chunks: Vec::new(),
            headers: Vec::new(),
            delay_ms: None,
            stream_chunk_delay_ms: None,
        }
    }

    async fn spawn_binary_server(routes: std::collections::HashMap<String, MockRoute>) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind probe");
        let address = listener.local_addr().expect("probe address");
        let state = AppState {
            routes: Arc::new(routes),
            origins: resolve_origins(address.port()),
        };
        let app = Router::new().fallback(handle_request).with_state(state);
        tokio::spawn(async move { axum::serve(listener, app).await.expect("serve probe") });
        address
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_present_content_encoding_is_served_as_gzip() {
        let mut route = binary_route("hello");
        route.headers = vec![("content-encoding".to_string(), "<<present>>".to_string())];
        let routes = std::collections::HashMap::from([("/fixtures/e".to_string(), route)]);
        let address = spawn_binary_server(routes).await;
        let response = reqwest::get(format!("http://{address}/fixtures/e"))
            .await
            .expect("the server answers");
        assert_eq!(response.headers()["content-encoding"], "gzip");
        let bytes = response.bytes().await.expect("body");
        let mut decoded = String::new();
        std::io::Read::read_to_string(&mut flate2::read::GzDecoder::new(&bytes[..]), &mut decoded)
            .expect("a gzip body");
        assert_eq!(decoded, "hello");
    }

    async fn control_total(client: &reqwest::Client, base: &str, prefix: &str) -> String {
        client
            .get(format!("{base}/__alef/requests/total?prefix={prefix}"))
            .send()
            .await
            .expect("total request")
            .text()
            .await
            .expect("total body")
    }

    async fn control_one(client: &reqwest::Client, base: &str, key: &str) -> String {
        client
            .get(format!("{base}/__alef/requests/one?key={key}"))
            .send()
            .await
            .expect("one request")
            .text()
            .await
            .expect("one body")
    }

    /// Keying on the REQUEST path (not a shared registered route path) must keep
    /// `/fixtures/x/a` and `/fixtures/x/b` independent, and control endpoints -- checked
    /// before route lookup -- must never count themselves.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn counter_keys_on_request_path_and_excludes_control_requests() {
        let routes = std::collections::HashMap::from([
            ("/fixtures/x/a".to_string(), binary_route("a")),
            ("/fixtures/x/b".to_string(), binary_route("b")),
        ]);
        let address = spawn_binary_server(routes).await;
        let base = format!("http://{address}");
        let client = reqwest::Client::new();

        let total = control_total(&client, &base, "/fixtures/x").await;
        assert_eq!(total, "0", "a never-hit prefix must count zero");

        for _ in 0..2 {
            client.get(format!("{base}/fixtures/x/a")).send().await.expect("hit a");
        }
        client.get(format!("{base}/fixtures/x/b")).send().await.expect("hit b");

        let one_a = control_one(&client, &base, "GET%20/fixtures/x/a").await;
        assert_eq!(one_a, "2", "got:\n{one_a}");
        let one_b = control_one(&client, &base, "GET%20/fixtures/x/b").await;
        assert_eq!(one_b, "1", "got:\n{one_b}");
        let total_prefix = control_total(&client, &base, "/fixtures/x").await;
        assert_eq!(total_prefix, "3", "got:\n{total_prefix}");

        // Hit the control endpoint several times, then assert its own key never accumulated.
        for _ in 0..5 {
            control_total(&client, &base, "/fixtures/x").await;
        }
        let control_self_count = control_one(&client, &base, "GET%20/__alef/requests/total").await;
        assert_eq!(control_self_count, "0", "control endpoints must never count themselves");

        // Reset a single fixture's prefix and confirm only that prefix cleared.
        let reset_status = client
            .post(format!("{base}/__alef/requests/reset?prefix=/fixtures/x/a"))
            .send()
            .await
            .expect("reset request")
            .status();
        assert_eq!(reset_status.as_u16(), 204);

        let total_after_reset = control_total(&client, &base, "/fixtures/x").await;
        assert_eq!(
            total_after_reset, "1",
            "only /fixtures/x/a's count should have cleared, got:\n{total_after_reset}"
        );
    }

    // -----------------------------------------------------------------------
    // The standalone binary's server: origin substitution reaches both the body
    // and header values.
    // -----------------------------------------------------------------------

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn origin_tokens_are_substituted_in_body_and_headers() {
        let mut route = binary_route("origin={{mock_origin}} alt={{mock_alt_origin}} foreign={{mock_foreign_origin}}");
        route.headers = vec![("location".to_string(), "{{mock_alt_origin}}/next".to_string())];
        let routes = std::collections::HashMap::from([("/fixtures/tokens".to_string(), route)]);
        let address = spawn_binary_server(routes).await;

        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("client");
        let response = client
            .get(format!("http://{address}/fixtures/tokens"))
            .send()
            .await
            .expect("token substitution request");

        let expected_location = format!("http://localhost:{}/next", address.port());
        assert_eq!(
            response
                .headers()
                .get("location")
                .expect("location header present")
                .to_str()
                .expect("ascii header"),
            expected_location,
            "header-value substitution must reach Location, not only the body"
        );

        let body = response.text().await.expect("token substitution body");
        assert_eq!(
            body,
            format!(
                "origin=http://127.0.0.1:{port} alt=http://localhost:{port} foreign=http://127.0.0.2:{port}",
                port = address.port()
            ),
            "got:\n{body}"
        );
    }

    // -----------------------------------------------------------------------
    // #442: a non-default `[crates.e2e] alt_host` (threaded to the server as
    // `ALEF_MOCK_ALT_HOST` by every harness spawn site) must actually change
    // `{{mock_alt_origin}}`/`{{mock_sub_origin}}` substitution, not just validate
    // cleanly and get silently ignored. The outer harness invocation runs this
    // probe binary with `--test-threads=1`, so mutating the process-global env
    // var here is not racy against other tests.
    // -----------------------------------------------------------------------

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_configured_alef_mock_alt_host_reaches_the_substituted_origin() {
        // SAFETY: `--test-threads=1` (see the outer harness invocation) means no other
        // test in this probe binary observes this mutation concurrently.
        unsafe {
            std::env::set_var("ALEF_MOCK_ALT_HOST", "alef-alt-host-probe.example");
        }
        let route = binary_route("alt={{mock_alt_origin}} sub={{mock_sub_origin}}");
        let routes = std::collections::HashMap::from([("/fixtures/alt-host".to_string(), route)]);
        let address = spawn_binary_server(routes).await;
        // SAFETY: see above.
        unsafe {
            std::env::remove_var("ALEF_MOCK_ALT_HOST");
        }

        let client = reqwest::Client::new();
        let response = client
            .get(format!("http://{address}/fixtures/alt-host"))
            .send()
            .await
            .expect("alt-host substitution request");
        let body = response.text().await.expect("alt-host substitution body");
        assert_eq!(
            body,
            format!(
                "alt=http://alef-alt-host-probe.example:{port} sub=http://alef-unresolvable-alt-host.invalid:{port}",
                port = address.port()
            ),
            "a configured ALEF_MOCK_ALT_HOST must reach both mock_alt_origin and \
             mock_sub_origin substitution, got:\n{body}"
        );
    }

    // -----------------------------------------------------------------------
    // The in-process `MockServer` (used by Rust's own e2e tests) exercises the
    // same two mechanisms through its own, independently-written `handle_request`.
    // -----------------------------------------------------------------------

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn per_test_server_counts_by_path_and_substitutes_origin_tokens() {
        let route_a = per_test::MockRoute {
            path: "/fixtures/y/a",
            method: "GET",
            status: 200,
            body: "a".to_string(),
            is_streaming: false,
            stream_chunks: Vec::new(),
            headers: Vec::new(),
            delay_ms: None,
            stream_chunk_delay_ms: None,
        };
        let route_b = per_test::MockRoute {
            path: "/fixtures/y/b",
            method: "GET",
            status: 200,
            body: "{{mock_origin}}/b".to_string(),
            is_streaming: false,
            stream_chunks: Vec::new(),
            headers: Vec::new(),
            delay_ms: None,
            stream_chunk_delay_ms: None,
        };
        let server = per_test::MockServer::start(vec![route_a, route_b]).await;
        let base = server.url.clone();
        let client = reqwest::Client::new();

        client.get(format!("{base}/fixtures/y/a")).send().await.expect("hit a");
        client
            .get(format!("{base}/fixtures/y/a"))
            .send()
            .await
            .expect("hit a again");
        let response_b = client.get(format!("{base}/fixtures/y/b")).send().await.expect("hit b");

        let expected_origin = format!("{base}/b");
        assert_eq!(
            response_b.text().await.expect("body b"),
            expected_origin,
            "in-process server must substitute body tokens too"
        );

        let one_a = control_one(&client, &base, "GET%20/fixtures/y/a").await;
        assert_eq!(one_a, "2", "got:\n{one_a}");
        let one_b = control_one(&client, &base, "GET%20/fixtures/y/b").await;
        assert_eq!(one_b, "1", "got:\n{one_b}");
    }
    // -----------------------------------------------------------------------
    // Request bodies: the body endpoint answers whether the recorded JSON bodies
    // hold a value at a dotted path.
    // -----------------------------------------------------------------------

    async fn control_body(
        client: &reqwest::Client,
        base: &str,
        key: &str,
        field: &str,
        op: &str,
        value: &str,
    ) -> String {
        client
            .get(format!(
                "{base}/__alef/requests/body?key={key}&field={field}&op={op}&value={value}"
            ))
            .send()
            .await
            .expect("body request")
            .text()
            .await
            .expect("body answer")
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn body_endpoint_compares_a_dotted_body_path_for_the_matching_requests() {
        let routes = std::collections::HashMap::from([("/fixtures/b/api/chat".to_string(), binary_route("ok"))]);
        let address = spawn_binary_server(routes).await;
        let base = format!("http://{address}");
        let client = reqwest::Client::new();
        let key = "POST%20%2Ffixtures%2Fb%2Fapi%2Fchat";

        assert_eq!(
            control_body(&client, &base, key, "options.num_ctx", "equals", "8192").await,
            "0",
            "no request recorded yet, so equals must not hold"
        );
        assert_eq!(
            control_body(&client, &base, key, "options.num_ctx", "not_equals", "1").await,
            "0",
            "no request recorded yet, so not_equals must not hold either"
        );

        client
            .post(format!("{base}/fixtures/b/api/chat"))
            .body(r#"{"model":"m","options":{"num_ctx":8192},"messages":[{"role":"user"}]}"#)
            .send()
            .await
            .expect("post chat");

        assert_eq!(
            control_body(&client, &base, key, "options.num_ctx", "equals", "8192").await,
            "1"
        );
        assert_eq!(
            control_body(&client, &base, key, "options.num_ctx", "equals", "8192.0").await,
            "1",
            "8192 and 8192.0 are the same number"
        );
        assert_eq!(
            control_body(&client, &base, key, "options.num_ctx", "equals", "4096").await,
            "0"
        );
        assert_eq!(
            control_body(&client, &base, key, "options.num_ctx", "not_equals", "4096").await,
            "1"
        );
        assert_eq!(
            control_body(&client, &base, key, "options.num_ctx", "not_equals", "8192").await,
            "0"
        );
        assert_eq!(
            control_body(&client, &base, key, "model", "equals", "%22m%22").await,
            "1"
        );
        assert_eq!(
            control_body(&client, &base, key, "messages.0.role", "equals", "%22user%22").await,
            "1"
        );
        assert_eq!(
            control_body(&client, &base, key, "options.missing", "equals", "null").await,
            "0",
            "an absent field does not equal null"
        );
        assert_eq!(
            control_body(&client, &base, key, "options.missing", "not_equals", "1").await,
            "1",
            "an absent field is not equal to a value"
        );
        assert_eq!(
            control_body(
                &client,
                &base,
                "%2Ffixtures%2Fb%2Fapi%2Fchat",
                "options.num_ctx",
                "equals",
                "8192"
            )
            .await,
            "1",
            "a bare path key matches any method"
        );
        assert_eq!(
            control_body(
                &client,
                &base,
                "GET%20%2Ffixtures%2Fb%2Fapi%2Fchat",
                "options.num_ctx",
                "equals",
                "8192"
            )
            .await,
            "0",
            "a different method matches no request"
        );

        client
            .post(format!("{base}/fixtures/b/api/chat"))
            .body(r#"{"options":{"num_ctx":4096}}"#)
            .send()
            .await
            .expect("post chat again");
        assert_eq!(
            control_body(&client, &base, key, "options.num_ctx", "equals", "8192").await,
            "0",
            "equals needs every matching request to hold the value"
        );
        assert_eq!(
            control_body(&client, &base, key, "options.num_ctx", "not_equals", "8192").await,
            "0",
            "not_equals needs none of the matching requests to hold the value"
        );

        client
            .post(format!("{base}/__alef/requests/reset?prefix=%2Ffixtures%2Fb"))
            .send()
            .await
            .expect("reset");
        assert_eq!(
            control_body(&client, &base, key, "options.num_ctx", "not_equals", "1").await,
            "0",
            "reset must drop the recorded bodies"
        );
    }

    /// A body the server could not parse must never satisfy a body assertion: both operators
    /// answer with the reason, never `1`, and never `0` (which `not_equals` read as a pass).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn body_endpoint_fails_both_operators_for_a_body_that_did_not_parse() {
        use std::io::Write;
        let routes = std::collections::HashMap::from([("/fixtures/b/api/chat".to_string(), binary_route("ok"))]);
        let address = spawn_binary_server(routes).await;
        let base = format!("http://{address}");
        let client = reqwest::Client::new();
        let key = "POST%20%2Ffixtures%2Fb%2Fapi%2Fchat";
        let url = format!("{base}/fixtures/b/api/chat");
        let json = r#"{"model":"m"}"#;

        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(json.as_bytes()).unwrap();
        let gzip = encoder.finish().unwrap();
        let big = format!(r#"{{"model":"m","pad":"{}"}}"#, "x".repeat(1024 * 1024 + 10));

        // (name, body, content-encoding, the text the answer must hold; None for the valid control)
        let cases: Vec<(&str, Vec<u8>, Option<&str>, Option<&str>)> = vec![
            ("valid json", json.as_bytes().to_vec(), None, None),
            ("not json", b"hello".to_vec(), None, Some("not valid JSON")),
            ("empty body", Vec::new(), None, Some("not valid JSON")),
            ("gzip body", gzip, Some("gzip"), Some("not valid JSON")),
            (
                "body over 1 MiB",
                big.into_bytes(),
                None,
                Some("larger than 1048576 bytes"),
            ),
        ];
        for (name, body, encoding, reason) in cases {
            client
                .post(format!("{base}/__alef/requests/reset?prefix=%2Ffixtures"))
                .send()
                .await
                .expect("reset");
            let mut request = client.post(&url).body(body);
            if let Some(encoding) = encoding {
                request = request.header("content-encoding", encoding);
            }
            // The server stops reading at the cap, so the send may report a closed connection.
            let _ = request.send().await;
            let equals = control_body(&client, &base, key, "model", "equals", "%22m%22").await;
            let not_equals_other = control_body(&client, &base, key, "model", "not_equals", "%22other%22").await;
            let not_equals_same = control_body(&client, &base, key, "model", "not_equals", "%22m%22").await;
            match reason {
                None => {
                    assert_eq!(equals, "1", "{name}: equals");
                    assert_eq!(not_equals_other, "1", "{name}: not_equals on another value");
                    assert_eq!(not_equals_same, "0", "{name}: not_equals on the same value");
                }
                Some(reason) => {
                    for (label, answer) in [
                        ("equals", &equals),
                        ("not_equals on another value", &not_equals_other),
                        ("not_equals on the same value", &not_equals_same),
                    ] {
                        assert!(
                            answer.contains(reason),
                            "{name}: {label} must say \"{reason}\", got {answer:?}"
                        );
                        assert!(answer != "0" && answer != "1", "{name}: {label} answered {answer:?}");
                    }
                }
            }
        }
    }

    /// One body that did not parse among matching requests fails the assertion, even when the
    /// other requests hold the value.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn body_endpoint_fails_when_any_matching_body_did_not_parse() {
        let routes = std::collections::HashMap::from([("/fixtures/d".to_string(), binary_route("ok"))]);
        let address = spawn_binary_server(routes).await;
        let base = format!("http://{address}");
        let client = reqwest::Client::new();
        let key = "POST%20%2Ffixtures%2Fd";
        for body in [r#"{"model":"m"}"#, "hello"] {
            client
                .post(format!("{base}/fixtures/d"))
                .body(body)
                .send()
                .await
                .expect("post");
        }
        for op in ["equals", "not_equals"] {
            let answer = control_body(&client, &base, key, "model", op, "%22m%22").await;
            assert!(answer.contains("not valid JSON"), "{op}: got {answer:?}");
        }
    }

    // -----------------------------------------------------------------------
    // Paced streams: a stream chunk delay spreads the events over time in both servers.
    // -----------------------------------------------------------------------

    /// Read a paced stream to its end and return the time each body chunk arrived.
    async fn chunk_arrival_times(url: &str) -> (Vec<std::time::Duration>, String) {
        // ~keep Building the client loads the system roots, which alone can exceed the unpaced bound.
        let client = reqwest::Client::new();
        let started = std::time::Instant::now();
        let mut response = client.get(url).send().await.expect("stream request");
        let mut arrivals = Vec::new();
        let mut text = String::new();
        while let Some(chunk) = response.chunk().await.expect("stream chunk") {
            arrivals.push(started.elapsed());
            text.push_str(&String::from_utf8_lossy(&chunk));
        }
        (arrivals, text)
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn binary_server_waits_before_each_stream_chunk() {
        let route = MockRoute {
            status: 200,
            body: Vec::new(),
            is_streaming: true,
            stream_chunks: vec!["one".to_string(), "two".to_string(), "three".to_string()],
            headers: Vec::new(),
            delay_ms: None,
            stream_chunk_delay_ms: Some(200),
        };
        let address = spawn_binary_server(std::collections::HashMap::from([("/fixtures/s".to_string(), route)])).await;
        let (arrivals, text) = chunk_arrival_times(&format!("http://{address}/fixtures/s")).await;
        assert_eq!(text, "data: one\n\ndata: two\n\ndata: three\n\ndata: [DONE]\n\n");
        let first = arrivals.first().expect("a first chunk");
        let last = arrivals.last().expect("a last chunk");
        assert!(
            *first >= std::time::Duration::from_millis(190),
            "first chunk came after {first:?}"
        );
        assert!(
            *last >= std::time::Duration::from_millis(590),
            "stream ended after {last:?}"
        );
        assert!(
            arrivals.len() >= 3,
            "the events must arrive in separate writes, got {arrivals:?}"
        );
        assert!(
            arrivals[1] - arrivals[0] >= std::time::Duration::from_millis(150),
            "the second event must wait after the first, got {arrivals:?}"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn binary_server_streams_at_once_without_a_chunk_delay() {
        let route = MockRoute {
            status: 200,
            body: Vec::new(),
            is_streaming: true,
            stream_chunks: vec!["one".to_string(), "two".to_string()],
            headers: Vec::new(),
            delay_ms: None,
            stream_chunk_delay_ms: None,
        };
        let address = spawn_binary_server(std::collections::HashMap::from([("/fixtures/s".to_string(), route)])).await;
        let (arrivals, text) = chunk_arrival_times(&format!("http://{address}/fixtures/s")).await;
        assert_eq!(text, "data: one\n\ndata: two\n\ndata: [DONE]\n\n");
        assert!(
            *arrivals.last().expect("a chunk") < std::time::Duration::from_millis(150),
            "an unpaced stream must not wait, got {arrivals:?}"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn per_test_server_waits_before_each_stream_chunk() {
        let route = per_test::MockRoute {
            path: "/fixtures/p",
            method: "GET",
            status: 200,
            body: String::new(),
            is_streaming: true,
            stream_chunks: vec!["one".to_string(), "two".to_string()],
            headers: Vec::new(),
            delay_ms: None,
            stream_chunk_delay_ms: Some(200),
        };
        let server = per_test::MockServer::start(vec![route]).await;
        let (arrivals, text) = chunk_arrival_times(&format!("{}/fixtures/p", server.url)).await;
        assert_eq!(text, "data: one\n\ndata: two\n\ndata: [DONE]\n\n");
        assert!(
            *arrivals.last().expect("a chunk") >= std::time::Duration::from_millis(390),
            "stream ended after {arrivals:?}"
        );
        assert!(
            arrivals.len() >= 2,
            "the events must arrive in separate writes, got {arrivals:?}"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn per_test_server_records_request_bodies() {
        let route = per_test::MockRoute {
            path: "/fixtures/q",
            method: "POST",
            status: 200,
            body: "{}".to_string(),
            is_streaming: false,
            stream_chunks: Vec::new(),
            headers: Vec::new(),
            delay_ms: None,
            stream_chunk_delay_ms: None,
        };
        let server = per_test::MockServer::start(vec![route]).await;
        let client = reqwest::Client::new();
        client
            .post(format!("{}/fixtures/q", server.url))
            .body(r#"{"options":{"num_ctx":8192}}"#)
            .send()
            .await
            .expect("post");
        assert_eq!(
            control_body(
                &client,
                &server.url,
                "POST%20%2Ffixtures%2Fq",
                "options.num_ctx",
                "equals",
                "8192"
            )
            .await,
            "1"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn per_test_server_fails_not_equals_for_a_body_that_did_not_parse() {
        let route = per_test::MockRoute {
            path: "/fixtures/u",
            method: "POST",
            status: 200,
            body: "{}".to_string(),
            is_streaming: false,
            stream_chunks: Vec::new(),
            headers: Vec::new(),
            delay_ms: None,
            stream_chunk_delay_ms: None,
        };
        let server = per_test::MockServer::start(vec![route]).await;
        let client = reqwest::Client::new();
        client
            .post(format!("{}/fixtures/u", server.url))
            .body("hello")
            .send()
            .await
            .expect("post");
        let answer = control_body(
            &client,
            &server.url,
            "POST%20%2Ffixtures%2Fu",
            "model",
            "not_equals",
            "%22m%22",
        )
        .await;
        assert!(answer.contains("not valid JSON"), "got {answer:?}");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn binary_server_streams_ndjson_when_the_content_type_says_so() {
        let route = MockRoute {
            status: 200,
            body: Vec::new(),
            is_streaming: true,
            stream_chunks: vec![r#"{"a":1}"#.to_string(), r#"{"done":true}"#.to_string()],
            headers: vec![("content-type".to_string(), "application/x-ndjson".to_string())],
            delay_ms: None,
            stream_chunk_delay_ms: None,
        };
        let address = spawn_binary_server(std::collections::HashMap::from([("/fixtures/n".to_string(), route)])).await;
        let response = reqwest::Client::new()
            .get(format!("http://{address}/fixtures/n"))
            .send()
            .await
            .expect("ndjson request");
        let types: Vec<_> = response.headers().get_all("content-type").iter().collect();
        assert_eq!(types.len(), 1, "one content-type header, got {types:?}");
        assert_eq!(types[0], "application/x-ndjson");
        assert_eq!(
            response.text().await.expect("ndjson body"),
            "{\"a\":1}\n{\"done\":true}\n"
        );
    }

    // -----------------------------------------------------------------------
    // Number equality in the body predicate: integers compare as integers.
    // -----------------------------------------------------------------------

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn body_endpoint_tells_two_large_integers_apart() {
        let routes = std::collections::HashMap::from([("/fixtures/n".to_string(), binary_route("ok"))]);
        let address = spawn_binary_server(routes).await;
        let base = format!("http://{address}");
        let client = reqwest::Client::new();
        client
            .post(format!("{base}/fixtures/n"))
            .body(r#"{"big":9007199254740993,"small":8192}"#)
            .send()
            .await
            .expect("post large integer");
        let key = "POST%20%2Ffixtures%2Fn";

        assert_eq!(
            control_body(&client, &base, key, "big", "equals", "9007199254740993").await,
            "1"
        );
        assert_eq!(
            control_body(&client, &base, key, "big", "equals", "9007199254740992").await,
            "0",
            "2^53 + 1 is not 2^53"
        );
        assert_eq!(
            control_body(&client, &base, key, "big", "not_equals", "9007199254740992").await,
            "1"
        );
        assert_eq!(
            control_body(&client, &base, key, "small", "equals", "8192.0").await,
            "1",
            "an integer still equals the same number written with a fraction"
        );
    }

    // -----------------------------------------------------------------------
    // The body size cap: a larger body is counted and stored empty.
    // -----------------------------------------------------------------------

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn binary_server_counts_but_does_not_store_a_body_over_the_size_cap() {
        let routes = std::collections::HashMap::from([("/fixtures/big".to_string(), binary_route("ok"))]);
        let address = spawn_binary_server(routes).await;
        let base = format!("http://{address}");
        let client = reqwest::Client::new();
        let key = "POST%20%2Ffixtures%2Fbig";
        let body_with_padding = |len: usize| format!(r#"{{"a":1,"pad":"{}"}}"#, "x".repeat(len));

        client
            .post(format!("{base}/fixtures/big"))
            .body(body_with_padding(900 * 1024))
            .send()
            .await
            .expect("post a body under the cap");
        assert_eq!(control_one(&client, &base, "POST%20/fixtures/big").await, "1");
        assert_eq!(
            control_body(&client, &base, key, "a", "equals", "1").await,
            "1",
            "a body under 1 MiB is stored"
        );

        client
            .post(format!("{base}/__alef/requests/reset?prefix=%2Ffixtures%2Fbig"))
            .send()
            .await
            .expect("reset");
        // The server stops reading at the cap, so the send may report a closed connection.
        let _ = client
            .post(format!("{base}/fixtures/big"))
            .body(body_with_padding(1024 * 1024 + 4096))
            .send()
            .await;
        assert_eq!(
            control_one(&client, &base, "POST%20/fixtures/big").await,
            "1",
            "a body over the cap is still counted"
        );
        for op in ["equals", "not_equals"] {
            let answer = control_body(&client, &base, key, "a", op, "1").await;
            assert!(
                answer.contains("larger than 1048576 bytes"),
                "{op}: a body over 1 MiB is not stored and must say so, got {answer:?}"
            );
        }
    }

    // -----------------------------------------------------------------------
    // NDJSON framing on both servers: newline framing, no DONE line, one content-type header.
    // -----------------------------------------------------------------------

    const NDJSON_BODY: &str = "{\"a\":1}\n{\"done\":true}\n";

    fn ndjson_chunks() -> Vec<String> {
        vec![r#"{"a":1}"#.to_string(), r#"{"done":true}"#.to_string()]
    }

    /// Fetch `url` and return every content-type header value and the body text.
    async fn content_types_and_body(url: &str) -> (Vec<String>, String) {
        let response = reqwest::Client::new().get(url).send().await.expect("ndjson request");
        let types = response
            .headers()
            .get_all("content-type")
            .iter()
            .map(|value| value.to_str().expect("ascii header").to_string())
            .collect();
        (types, response.text().await.expect("ndjson body"))
    }

    fn per_test_ndjson_route(
        content_type_name: &str,
        content_type: &str,
        delay_ms: Option<u64>,
    ) -> per_test::MockRoute {
        per_test::MockRoute {
            path: "/fixtures/n",
            method: "GET",
            status: 200,
            body: String::new(),
            is_streaming: true,
            stream_chunks: ndjson_chunks(),
            headers: vec![(content_type_name.to_string(), content_type.to_string())],
            delay_ms: None,
            stream_chunk_delay_ms: delay_ms,
        }
    }

    fn binary_ndjson_route(content_type_name: &str, content_type: &str, delay_ms: Option<u64>) -> MockRoute {
        MockRoute {
            status: 200,
            body: Vec::new(),
            is_streaming: true,
            stream_chunks: ndjson_chunks(),
            headers: vec![(content_type_name.to_string(), content_type.to_string())],
            delay_ms: None,
            stream_chunk_delay_ms: delay_ms,
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn per_test_server_streams_ndjson_when_the_content_type_says_so() {
        let server = per_test::MockServer::start(vec![per_test_ndjson_route(
            "content-type",
            "application/x-ndjson",
            None,
        )])
        .await;
        let (types, body) = content_types_and_body(&format!("{}/fixtures/n", server.url)).await;
        assert_eq!(types, vec!["application/x-ndjson"], "one content-type header");
        assert_eq!(body, NDJSON_BODY);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn per_test_server_matches_the_ndjson_content_type_in_any_case() {
        let route = per_test_ndjson_route("Content-Type", "Application/X-NDJSON; charset=utf-8", None);
        let server = per_test::MockServer::start(vec![route]).await;
        let (types, body) = content_types_and_body(&format!("{}/fixtures/n", server.url)).await;
        assert_eq!(types, vec!["application/x-ndjson"], "one content-type header");
        assert_eq!(body, NDJSON_BODY);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn per_test_server_paces_an_ndjson_stream_without_a_done_line() {
        let server = per_test::MockServer::start(vec![per_test_ndjson_route(
            "content-type",
            "application/x-ndjson",
            Some(30),
        )])
        .await;
        let (types, body) = content_types_and_body(&format!("{}/fixtures/n", server.url)).await;
        assert_eq!(types, vec!["application/x-ndjson"], "one content-type header");
        assert_eq!(body, NDJSON_BODY, "a paced NDJSON stream has no DONE line");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn binary_server_matches_the_ndjson_content_type_in_any_case() {
        let route = binary_ndjson_route("Content-Type", "Application/X-NDJSON; charset=utf-8", None);
        let address = spawn_binary_server(std::collections::HashMap::from([("/fixtures/n".to_string(), route)])).await;
        let (types, body) = content_types_and_body(&format!("http://{address}/fixtures/n")).await;
        assert_eq!(types, vec!["application/x-ndjson"], "one content-type header");
        assert_eq!(body, NDJSON_BODY);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn binary_server_paces_an_ndjson_stream_without_a_done_line() {
        let route = binary_ndjson_route("content-type", "application/x-ndjson", Some(30));
        let address = spawn_binary_server(std::collections::HashMap::from([("/fixtures/n".to_string(), route)])).await;
        let (types, body) = content_types_and_body(&format!("http://{address}/fixtures/n")).await;
        assert_eq!(types, vec!["application/x-ndjson"], "one content-type header");
        assert_eq!(body, NDJSON_BODY, "a paced NDJSON stream has no DONE line");
    }
}
