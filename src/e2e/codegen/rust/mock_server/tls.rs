//! Opt-in TLS support for the generated Rust mock servers.
//!
//! The non-TLS source fragments are left untouched and TLS is spliced into them, so a project
//! whose fixtures never use `{{mock_tls_origin}}` generates byte-identical output.

/// Replace the single occurrence of `anchor`. A fragment edit that loses an anchor must fail
/// loudly rather than emit a server that silently never substitutes the TLS origin.
fn splice(source: String, anchor: &str, replacement: &str) -> String {
    assert_eq!(
        source.matches(anchor).count(),
        1,
        "mock server TLS anchor {anchor:?} must occur exactly once"
    );
    source.replacen(anchor, replacement, 1)
}

fn render_tls_source(standalone: bool) -> String {
    crate::e2e::template_env::render("rust/mock_server_tls.rs.jinja", crate::alef_context! { standalone })
}

/// Add the `{{mock_tls_origin}}` token to the shared origin-substitution fragment.
fn splice_origins(source: String) -> String {
    let source = splice(
        source,
        "    foreign_origin: String,\n}",
        "    foreign_origin: String,\n    /// `{{mock_tls_origin}}` -> this listener's TLS sibling, when it has one.\n    \
         tls_origin: Option<String>,\n}",
    );
    let source = splice(
        source,
        "    fn token_pairs(&self) -> [(&'static str, &str); 4] {\n        [\n",
        "    fn token_pairs(&self) -> Vec<(&'static str, &str)> {\n        let mut pairs = vec![\n",
    );
    let source = splice(
        source,
        "self.foreign_origin.as_str()),\n        ]\n    }",
        "self.foreign_origin.as_str()),\n        ];\n        if let Some(tls_origin) = &self.tls_origin {\n            \
         pairs.push((\"{{mock_tls_origin}}\", tls_origin.as_str()));\n        }\n        pairs\n    }",
    );
    splice(
        source,
        "        foreign_origin: format!(\"http://127.0.0.2:{port}\"),\n",
        "        foreign_origin: format!(\"http://127.0.0.2:{port}\"),\n        tls_origin: None,\n",
    )
}

/// Turn the standalone binary source into its TLS-serving variant.
pub(super) fn add_tls_to_binary(source: String) -> String {
    let source = splice_origins(source);
    // A fixture naming the TLS origin needs its own listener, like any other origin token.
    let source = splice(
        source,
        "const ORIGIN_SUBSTITUTION_TOKENS: [&str; 4] = [\n",
        "const ORIGIN_SUBSTITUTION_TOKENS: [&str; 5] = [\n    \"{{mock_tls_origin}}\",\n",
    );
    let source = splice(
        source,
        "    let loaded = load_routes(fixtures_dir);\n",
        "    export_tls_certificate();\n\n    let loaded = load_routes(fixtures_dir);\n",
    );
    let source = splice(
        source,
        "    let shared_state = AppState { routes: shared_table, origins: resolve_origins(shared_addr.port()) };\n",
        "    let mut shared_origins = resolve_origins(shared_addr.port());\n    \
         serve_tls_sibling(&shared_table, &mut shared_origins).await;\n    \
         let shared_state = AppState { routes: shared_table, origins: shared_origins };\n",
    );
    let source = splice(
        source,
        "        let state = AppState { routes: table, origins: resolve_origins(addr.port()) };\n",
        "        let mut origins = resolve_origins(addr.port());\n        \
         serve_tls_sibling(&table, &mut origins).await;\n        \
         let state = AppState { routes: table, origins };\n",
    );
    source + &render_tls_source(true)
}

/// Turn the in-process `mock_server.rs` source into its TLS-serving variant.
pub(super) fn add_tls_to_module(source: String) -> String {
    let source = splice_origins(source);
    let source = splice(
        source,
        "    handle: tokio::task::JoinHandle<()>,\n}",
        "    handle: tokio::task::JoinHandle<()>,\n    tls_handle: Option<tokio::task::JoinHandle<()>>,\n}",
    );
    let source = splice(
        source,
        "        let state = Arc::new(ServerState { routes, origins: resolve_origins(addr.port()) });\n",
        "        let mut origins = resolve_origins(addr.port());\n        \
         let tls_handle = serve_tls_sibling(&routes, &mut origins).await;\n        \
         let state = Arc::new(ServerState { routes, origins });\n",
    );
    let source = splice(
        source,
        "MockServer { url, handle }",
        "MockServer { url, handle, tls_handle }",
    );
    let source = splice(
        source,
        "    pub fn shutdown(self) {\n        self.handle.abort();\n",
        "    pub fn shutdown(self) {\n        drop(self);\n",
    );
    let source = splice(
        source,
        "    fn drop(&mut self) {\n        self.handle.abort();\n",
        "    fn drop(&mut self) {\n        self.handle.abort();\n        \
         if let Some(tls_handle) = &self.tls_handle {\n            tls_handle.abort();\n        }\n",
    );
    source + &render_tls_source(false)
}
