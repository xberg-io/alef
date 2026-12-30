//! Minimal HTTP and HTTPS clients for the TLS probes. Certificate verification is always on.

use std::sync::Arc;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::rustls::pki_types::pem::PemObject;
use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName};
use tokio_rustls::rustls::{ClientConfig, RootCertStore, crypto};

async fn get(mut stream: impl AsyncRead + AsyncWrite + Unpin, path: &str) -> String {
    let request = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.expect("send request");
    let mut response = String::new();
    stream.read_to_string(&mut response).await.expect("read response");
    response
}

#[allow(deprecated)] // The server's provider; see the generated `tls_identity`.
async fn handshake(
    authority: &str,
    roots: RootCertStore,
) -> std::io::Result<tokio_rustls::client::TlsStream<TcpStream>> {
    let config = ClientConfig::builder_with_provider(Arc::new(crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .expect("protocol versions")
        .with_root_certificates(roots)
        .with_no_client_auth();
    let tcp = TcpStream::connect(authority).await.expect("connect");
    let name = ServerName::try_from("127.0.0.1").expect("server name");
    tokio_rustls::TlsConnector::from(Arc::new(config))
        .connect(name, tcp)
        .await
}

/// Follow `/` on `base_url` to its TLS redirect target and check both sides of verification:
/// an untrusting client is refused, then a client trusting `certificate_pem` is served.
pub async fn assert_tls_redirect(base_url: &str, certificate_pem: impl FnOnce() -> String) {
    let authority = base_url.strip_prefix("http://").expect("plain base url");
    let redirect = get(TcpStream::connect(authority).await.expect("connect"), "/").await;
    let location = redirect
        .lines()
        .find_map(|line| line.strip_prefix("location: "))
        .unwrap_or_else(|| panic!("no location header: {redirect}"));
    let target = location
        .strip_prefix("https://")
        .and_then(|rest| rest.strip_suffix("/secure"))
        .unwrap_or_else(|| panic!("unexpected redirect target {location}"));

    let error = handshake(target, RootCertStore::empty())
        .await
        .expect_err("an untrusted self-signed certificate must be refused");
    assert!(error.to_string().contains("UnknownIssuer"), "{error}");

    let mut roots = RootCertStore::empty();
    let certificate = CertificateDer::from_pem_slice(certificate_pem().as_bytes()).expect("certificate PEM");
    roots.add(certificate).expect("trust the certificate");
    let stream = handshake(target, roots).await.expect("verified handshake");
    let response = get(stream, "/secure").await;
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    assert!(response.ends_with("over tls"), "{response}");
}
