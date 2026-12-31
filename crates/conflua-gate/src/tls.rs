//! Pure-Rust direct TLS support (`rustls` + `tokio-rustls` + `hyper-util`, zero OpenSSL).

use std::fs;
use std::future::Future;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::Router;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use hyper_util::server::conn::auto::Builder as AutoBuilder;
use rustls::ServerConfig;
use rustls_pki_types::{
    CertificateDer, PrivateKeyDer, PrivatePkcs1KeyDer, PrivatePkcs8KeyDer, PrivateSec1KeyDer,
};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;
use tower_service::Service;

/// Request extension inserted on every connection accepted over direct TLS (equivalent to Go `r.TLS != nil`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirectTlsMarker;

/// Parse one or more PEM-encoded certificates from `raw` without external PEM crates or OpenSSL.
pub fn parse_pem_certificates(raw: &str) -> Result<Vec<CertificateDer<'static>>, String> {
    let blocks = extract_pem_blocks(raw)?;
    let mut certs = Vec::new();
    for (label, der) in blocks {
        if label == "CERTIFICATE" {
            certs.push(CertificateDer::from(der));
        }
    }
    if certs.is_empty() {
        return Err("no CERTIFICATE PEM blocks found".to_string());
    }
    Ok(certs)
}

/// Parse a PEM-encoded private key (`PRIVATE KEY`, `RSA PRIVATE KEY`, or `EC PRIVATE KEY`).
pub fn parse_pem_private_key(raw: &str) -> Result<PrivateKeyDer<'static>, String> {
    let blocks = extract_pem_blocks(raw)?;
    for (label, der) in blocks {
        match label.as_str() {
            "PRIVATE KEY" => return Ok(PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(der))),
            "RSA PRIVATE KEY" => return Ok(PrivateKeyDer::Pkcs1(PrivatePkcs1KeyDer::from(der))),
            "EC PRIVATE KEY" => return Ok(PrivateKeyDer::Sec1(PrivateSec1KeyDer::from(der))),
            _ => {}
        }
    }
    Err("no supported private key PEM block found (expected PRIVATE KEY, RSA PRIVATE KEY, or EC PRIVATE KEY)".to_string())
}

fn extract_pem_blocks(raw: &str) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut out = Vec::new();
    let mut current_label: Option<String> = None;
    let mut b64_buf = String::new();

    for raw_line in raw.lines() {
        let line = raw_line.trim();
        if let Some(rest) = line.strip_prefix("-----BEGIN ") {
            if let Some(label) = rest.strip_suffix("-----") {
                if current_label.is_some() {
                    return Err("nested PEM BEGIN marker".to_string());
                }
                current_label = Some(label.trim().to_string());
                b64_buf.clear();
                continue;
            }
        }
        if let Some(rest) = line.strip_prefix("-----END ") {
            if let Some(end_label) = rest.strip_suffix("-----") {
                let Some(start_label) = current_label.take() else {
                    return Err("unexpected PEM END marker".to_string());
                };
                if start_label != end_label.trim() {
                    return Err(format!(
                        "mismatched PEM markers: BEGIN {start_label} vs END {}",
                        end_label.trim()
                    ));
                }
                let der = STANDARD
                    .decode(b64_buf.as_bytes())
                    .map_err(|err| format!("invalid base64 in PEM block {start_label}: {err}"))?;
                out.push((start_label, der));
                b64_buf.clear();
                continue;
            }
        }
        if current_label.is_some() && !line.is_empty() {
            b64_buf.push_str(line);
        }
    }
    if let Some(unclosed) = current_label {
        return Err(format!("unclosed PEM block: {unclosed}"));
    }
    Ok(out)
}

/// Build a `tokio_rustls::TlsAcceptor` from certificate and private key PEM files on disk.
pub fn build_tls_acceptor(
    cert_file: impl AsRef<Path>,
    key_file: impl AsRef<Path>,
) -> Result<TlsAcceptor, String> {
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());

    let cert_raw = fs::read_to_string(cert_file.as_ref())
        .map_err(|err| format!("read tls.certFile {}: {err}", cert_file.as_ref().display()))?;
    let key_raw = fs::read_to_string(key_file.as_ref())
        .map_err(|err| format!("read tls.keyFile {}: {err}", key_file.as_ref().display()))?;

    let certs = parse_pem_certificates(&cert_raw)?;
    let key = parse_pem_private_key(&key_raw)?;

    let mut server_cfg = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|err| format!("configure rustls TLS versions: {err}"))?
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|err| format!("build rustls ServerConfig: {err}"))?;
    server_cfg.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    Ok(TlsAcceptor::from(Arc::new(server_cfg)))
}

/// Serve an Axum `Router` over a bound `TcpListener` using direct `rustls` TLS, injecting
/// `ConnectInfo<SocketAddr>` and [`DirectTlsMarker`] on every request.
pub async fn serve_tls<F>(
    listener: TcpListener,
    acceptor: TlsAcceptor,
    router: Router,
    shutdown: F,
) -> Result<(), String>
where
    F: Future<Output = ()> + Send,
{
    tokio::pin!(shutdown);
    let mut conn_tasks = tokio::task::JoinSet::new();

    loop {
        let accepted = tokio::select! {
            biased;
            _ = &mut shutdown => break,
            res = listener.accept() => res,
        };
        let (tcp_stream, peer_addr) = match accepted {
            Ok(pair) => pair,
            Err(err) => {
                tracing::warn!(error = %err, "TLS accept error");
                continue;
            }
        };

        let acceptor_clone = acceptor.clone();
        let router_clone = router.clone();
        conn_tasks.spawn(async move {
            let tls_stream = match tokio::time::timeout(
                Duration::from_secs(10),
                acceptor_clone.accept(tcp_stream),
            )
            .await
            {
                Ok(Ok(stream)) => stream,
                Ok(Err(err)) => {
                    tracing::debug!(peer = %peer_addr, error = %err, "TLS handshake failed");
                    return;
                }
                Err(_) => {
                    tracing::debug!(peer = %peer_addr, "TLS handshake timed out");
                    return;
                }
            };

            let io = TokioIo::new(tls_stream);
            let svc = service_fn(move |req: hyper::Request<Incoming>| {
                let mut tower_svc = router_clone.clone();
                let mut axum_req = req.map(Body::new);
                axum_req.extensions_mut().insert(ConnectInfo(peer_addr));
                axum_req.extensions_mut().insert(DirectTlsMarker);
                async move {
                    std::future::poll_fn(|cx| {
                        <Router as Service<axum::http::Request<Body>>>::poll_ready(
                            &mut tower_svc,
                            cx,
                        )
                    })
                    .await?;
                    <Router as Service<axum::http::Request<Body>>>::call(&mut tower_svc, axum_req)
                        .await
                }
            });

            let mut builder = AutoBuilder::new(TokioExecutor::new());
            builder
                .http1()
                .timer(TokioTimer::new())
                .header_read_timeout(Duration::from_secs(10));
            builder.http2().timer(TokioTimer::new());
            if let Err(err) = builder.serve_connection_with_upgrades(io, svc).await {
                tracing::debug!(peer = %peer_addr, error = %err, "TLS connection ended");
            }
        });

        while conn_tasks.try_join_next().is_some() {}
    }

    let _ = tokio::time::timeout(Duration::from_secs(5), async {
        while conn_tasks.join_next().await.is_some() {}
    })
    .await;
    Ok(())
}
