//! Config validation, env overrides, instance store lifecycle, TOFU, log sanitization,
//! and Go `instances.json` cross-format interoperability tests.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::Duration;

use axum::http::{HeaderMap, HeaderValue};
use conflua_gate::config::{GateConfig, MAX_PAIRING_TTL};
use conflua_gate::instances::InstanceStore;
use conflua_protocol::{MAX_PAIRING_TTL_SECONDS, PAIRING_TTL_SECONDS};

fn headers_from(pairs: &[(&str, &str)]) -> HeaderMap {
    let mut map = HeaderMap::new();
    for (k, v) in pairs {
        map.append(
            axum::http::HeaderName::from_bytes(k.as_bytes()).unwrap(),
            HeaderValue::from_str(v).unwrap(),
        );
    }
    map
}

#[test]
fn config_validation_modes_origin_secure_and_client_ip() {
    // Missing TLS, trustedProxy, and allowInsecureHttp must fail.
    let mut cfg = GateConfig::default();
    assert!(cfg.validate().is_err());

    // Partial TLS flags must fail.
    let mut partial = GateConfig::default();
    partial.tls.cert_file = "cert.pem".to_string();
    assert!(partial.validate().is_err());

    // Direct TLS mode passes.
    let mut direct = GateConfig::default();
    direct.tls.cert_file = "cert.pem".to_string();
    direct.tls.key_file = "key.pem".to_string();
    assert!(direct.validate().is_ok());
    assert_eq!(direct.mode(), "direct_tls");

    // Direct TLS + TrustedProxy mutually exclusive.
    let mut both = direct.clone();
    both.trusted_proxy = true;
    both.public_origin = "https://gate.example.com".to_string();
    assert!(both.validate().is_err());

    // TrustedProxy without https publicOrigin must fail.
    let mut proxy_no_origin = GateConfig::default();
    proxy_no_origin.trusted_proxy = true;
    assert!(proxy_no_origin.validate().is_err());

    let mut proxy_http_origin = GateConfig::default();
    proxy_http_origin.trusted_proxy = true;
    proxy_http_origin.public_origin = "http://gate.example.com".to_string();
    assert!(proxy_http_origin.validate().is_err());

    // Valid trustedProxy mode.
    let mut proxy_ok = GateConfig::default();
    proxy_ok.trusted_proxy = true;
    proxy_ok.public_origin = "https://gate.example.com/".to_string();
    proxy_ok.trusted_proxy_cidrs = vec!["10.0.0.0/8".to_string(), "127.0.0.1".to_string()];
    proxy_ok.validate().expect("trustedProxy validate");
    assert_eq!(proxy_ok.public_origin, "https://gate.example.com");
    assert_eq!(proxy_ok.mode(), "trusted_proxy");

    // Origin & Secure enforcement in trustedProxy mode.
    let trusted_peer: SocketAddr = "10.1.2.3:50000".parse().unwrap();
    let req_headers = headers_from(&[
        ("origin", "https://gate.example.com"),
        ("x-forwarded-proto", "https"),
        ("x-forwarded-for", "203.0.113.9, 10.1.2.3"),
    ]);
    assert!(proxy_ok.origin_allowed(Some(trusted_peer), false, "127.0.0.1:8443", &req_headers));
    assert!(proxy_ok.is_secure_request(Some(trusted_peer), false, &req_headers));
    assert_eq!(
        proxy_ok.client_ip(Some(trusted_peer), &req_headers),
        "203.0.113.9"
    );

    let bad_origin = headers_from(&[("origin", "https://evil.example.com")]);
    assert!(!proxy_ok.origin_allowed(Some(trusted_peer), false, "127.0.0.1:8443", &bad_origin));

    // Traefik / reverse proxies set X-Forwarded-Proto: wss (or comma-separated wss, https).
    let ws_headers = headers_from(&[
        ("origin", "https://gate.example.com"),
        ("x-forwarded-proto", "wss"),
    ]);
    assert!(proxy_ok.origin_allowed(Some(trusted_peer), false, "127.0.0.1:8443", &ws_headers));

    let ws_multi = headers_from(&[
        ("origin", "https://gate.example.com"),
        ("x-forwarded-proto", "wss, https"),
    ]);
    assert!(proxy_ok.origin_allowed(Some(trusted_peer), false, "127.0.0.1:8443", &ws_multi));

    let ws_insecure = headers_from(&[
        ("origin", "https://gate.example.com"),
        ("x-forwarded-proto", "ws"),
    ]);
    assert!(!proxy_ok.origin_allowed(Some(trusted_peer), false, "127.0.0.1:8443", &ws_insecure));

    // Direct TLS request origin check without PublicOrigin.
    let tls_headers = headers_from(&[("origin", "https://localhost:8443")]);
    assert!(direct.origin_allowed(None, true, "localhost:8443", &tls_headers));
    assert!(direct.is_secure_request(None, true, &tls_headers));
}

#[test]
fn instance_store_lifecycle_and_zero_plaintext_persistence() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("instances.json");

    let store = InstanceStore::open(&path).expect("open empty store");
    let cfg1 = store
        .add("pc-home-01", "https://gate.example.com")
        .expect("add instance");
    assert_eq!(cfg1.server_device_id, "pc-home-01");
    assert_eq!(cfg1.gate_url, "https://gate.example.com");
    assert!(cfg1.device_secret.starts_with("sec_"));
    assert!(store.authenticate_or_register("pc-home-01", &cfg1.device_secret, false, 0));
    assert!(!store.authenticate_or_register("pc-home-01", "wrong-secret", false, 0));

    // Plaintext secret must never exist in file on disk.
    let raw_disk = std::fs::read_to_string(&path).expect("read instances.json");
    assert!(!raw_disk.contains(&cfg1.device_secret));

    // Duplicate add fails.
    assert!(store.add("pc-home-01", "https://gate.example.com").is_err());

    // Rotate invalidates previous secret and issues a fresh secret.
    let cfg2 = store
        .rotate("pc-home-01", "https://gate.example.com")
        .expect("rotate instance");
    assert_ne!(cfg2.device_secret, cfg1.device_secret);
    assert!(!store.authenticate_or_register("pc-home-01", &cfg1.device_secret, false, 0));
    assert!(store.authenticate_or_register("pc-home-01", &cfg2.device_secret, false, 0));

    // Reload from disk preserves hashed credentials.
    let reloaded = InstanceStore::open(&path).expect("reopen store");
    assert!(reloaded.authenticate_or_register("pc-home-01", &cfg2.device_secret, false, 0));

    // Revoke disables verification & active check.
    reloaded.revoke("pc-home-01").expect("revoke");
    assert!(!reloaded.has_active_instance("pc-home-01"));
    assert!(!reloaded.authenticate_or_register("pc-home-01", &cfg2.device_secret, false, 0));
    let list = reloaded.list();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].status, "revoked");
}

#[test]
fn config_env_overrides_and_smart_trusted_proxy_default() {
    let env1: HashMap<&str, &str> = HashMap::from([
        ("CONFLUA_GATE_PUBLIC_ORIGIN", "https://conflua.example.com/"),
        ("CONFLUA_GATE_ALLOW_HTTP", "false"),
        ("CONFLUA_GATE_AUTO_REGISTER", "false"),
        ("CONFLUA_GATE_MAX_INSTANCES", "256"),
        ("CONFLUA_GATE_PORTAL_DIR", "/srv/conflua/portal"),
        ("CONFLUA_GATE_DOCS_DIR", "/srv/conflua/docs"),
    ]);

    let mut cfg = GateConfig::default();
    cfg.apply_env_with(|k| env1.get(k).map(|v| (*v).to_string()))
        .expect("apply_env");
    cfg.validate()
        .expect("validate with only https PUBLIC_ORIGIN");
    assert!(
        cfg.trusted_proxy,
        "expected smart TrustedProxy=true default"
    );
    assert_eq!(cfg.public_origin, "https://conflua.example.com");
    assert!(!cfg.auto_register);
    assert_eq!(cfg.portal_dir, "/srv/conflua/portal");
    assert_eq!(cfg.docs_dir, "/srv/conflua/docs");
    assert_eq!(cfg.max_registered_instances, 256);

    // Invalid CONFLUA_GATE_MAX_INSTANCES=0 must fail.
    let mut bad_max = GateConfig::default();
    assert!(bad_max
        .apply_env_with(|k| (k == "CONFLUA_GATE_MAX_INSTANCES").then(|| "0".to_string()))
        .is_err());

    // HTTP toggle mode requires no PUBLIC_ORIGIN or TLS certs.
    let env_http: HashMap<&str, &str> = HashMap::from([
        ("CONFLUA_GATE_ALLOW_HTTP", "true"),
        ("CONFLUA_GATE_AUTO_REGISTER", "true"),
    ]);
    let mut http_cfg = GateConfig::default();
    http_cfg
        .apply_env_with(|k| env_http.get(k).map(|v| (*v).to_string()))
        .expect("apply_env http");
    http_cfg.validate().expect("validate http mode");
    assert!(http_cfg.allow_insecure_http);
    assert!(http_cfg.auto_register);
    assert_eq!(http_cfg.mode(), "http");
}

#[test]
fn instance_store_auto_register_tofu_and_revoke_lockout() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("instances.json");
    let store = InstanceStore::open(&path).expect("open store");

    let secret1 = "auto_generated_secret_token_1234567890";
    // Weak secret rejected even when autoRegister=true.
    assert!(!store.authenticate_or_register("pc-tofu-01", "short", true, 2));
    // Disabled autoRegister rejects unseen instance.
    assert!(!store.authenticate_or_register("pc-tofu-01", secret1, false, 2));
    // First connect registers SHA-256 digest on disk.
    assert!(store.authenticate_or_register("pc-tofu-01", secret1, true, 2));
    let raw_disk = std::fs::read_to_string(&path).expect("read disk");
    assert!(!raw_disk.contains(secret1));

    // Matching reconnect succeeds even with autoRegister=false.
    assert!(store.authenticate_or_register("pc-tofu-01", secret1, false, 2));
    // Different secret for same ID must fail (anti-hijack).
    assert!(!store.authenticate_or_register(
        "pc-tofu-01",
        "attacker_different_secret_987654321",
        true,
        2
    ));
    // Max instances cap enforced.
    assert!(store.authenticate_or_register(
        "pc-tofu-02",
        "second_machine_secret_token_12345678",
        true,
        2
    ));
    assert!(!store.authenticate_or_register(
        "pc-tofu-03",
        "third_machine_secret_token_123456789",
        true,
        2
    ));
    // Revoked ID cannot be re-registered even with autoRegister=true.
    store.revoke("pc-tofu-01").expect("revoke");
    assert!(!store.authenticate_or_register("pc-tofu-01", secret1, true, 16));
}

#[test]
fn config_pairing_ttl_bounds_and_go_duration_json() {
    assert_eq!(MAX_PAIRING_TTL, Duration::from_secs(180));
    let def = GateConfig::default();
    assert_eq!(def.pairing_ttl, Duration::from_secs(120));
    assert!(def.pairing_ttl <= MAX_PAIRING_TTL);
    assert_eq!(PAIRING_TTL_SECONDS, 120);
    assert_eq!(MAX_PAIRING_TTL_SECONDS, 180);

    let mut at_max = GateConfig::default();
    at_max.allow_insecure_http = true;
    at_max.pairing_ttl = Duration::from_secs(180);
    assert!(at_max.validate().is_ok());

    let mut over_max = GateConfig::default();
    over_max.allow_insecure_http = true;
    over_max.pairing_ttl = Duration::from_secs(181);
    assert!(over_max.validate().is_err());

    let mut zero_ttl = GateConfig::default();
    zero_ttl.allow_insecure_http = true;
    zero_ttl.pairing_ttl = Duration::ZERO;
    assert!(zero_ttl.validate().is_ok());
    assert_eq!(zero_ttl.pairing_ttl, Duration::from_secs(120));

    // Go JSON config with time.Duration nanoseconds deserializes cleanly.
    let dir = tempfile::tempdir().expect("tempdir");
    let cfg_path = dir.path().join("gate.json");
    std::fs::write(
        &cfg_path,
        r#"{
  "listenAddr": ":9443",
  "allowInsecureHttp": true,
  "heartbeatInterval": 15000000000,
  "heartbeatTimeout": 5000000000,
  "pairingTtl": 90000000000,
  "claimMemoryTtl": 45000000000,
  "upstreamTimeout": 20000000000
}"#,
    )
    .expect("write gate.json");
    let loaded = GateConfig::load_file(&cfg_path).expect("load Go JSON config");
    assert_eq!(loaded.listen_addr, ":9443");
    assert_eq!(loaded.normalized_listen_addr(), "0.0.0.0:9443");
    assert_eq!(loaded.heartbeat_interval, Duration::from_secs(15));
    assert_eq!(loaded.heartbeat_timeout, Duration::from_secs(5));
    assert_eq!(loaded.pairing_ttl, Duration::from_secs(90));
    assert_eq!(loaded.claim_memory_ttl, Duration::from_secs(45));
    assert_eq!(loaded.upstream_timeout, Duration::from_secs(20));
}

#[test]
fn instance_store_interoperates_with_go_instances_json_format() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("instances.json");

    // Seed an exact Go-serialized instances.json file for a known secret.
    let known_secret = "sec_go_generated_interop_secret_0123456789";
    let expected_hash = {
        use sha2::{Digest, Sha256};
        format!(
            "sha256:{}",
            hex::encode(Sha256::digest(known_secret.as_bytes()))
        )
    };
    let go_json = format!(
        r#"{{
  "version": 1,
  "instances": {{
    "pc-from-go-01": {{
      "serverDeviceId": "pc-from-go-01",
      "secretHash": "{expected_hash}",
      "createdAt": "2026-12-12T10:00:00Z",
      "updatedAt": "2026-12-12T10:05:00Z"
    }}
  }}
}}
"#
    );
    std::fs::write(&path, go_json).expect("write Go instances.json");

    // Rust InstanceStore reads and authenticates Go-written record, preserving hint format.
    let store = InstanceStore::open(&path).expect("open Go instances.json");
    assert!(store.authenticate_or_register("pc-from-go-01", known_secret, false, 128));
    let summaries = store.list();
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].server_device_id, "pc-from-go-01");
    assert_eq!(
        summaries[0].secret_digest_hint,
        format!("{}...", &expected_hash[..19])
    );

    // Rust writes a new instance; verify JSON schema matches Go's exact keys and `version: 1`.
    let rust_added = store
        .add("pc-from-rust-02", "https://gate.example.com")
        .expect("add rust instance");
    let persisted: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("read back")).expect("json");
    assert_eq!(persisted["version"], 1);
    let rec = &persisted["instances"]["pc-from-rust-02"];
    assert_eq!(rec["serverDeviceId"], "pc-from-rust-02");
    assert!(rec.get("revoked").is_none());
    let sha = rec["secretHash"].as_str().expect("secretHash");
    assert!(sha.starts_with("sha256:") && sha.len() == 7 + 64);
    assert!(!sha.contains(&rust_added.device_secret));
    assert!(rec["createdAt"].as_str().is_some());
    assert!(rec["updatedAt"].as_str().is_some());
}
