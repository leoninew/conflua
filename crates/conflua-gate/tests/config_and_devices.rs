//! Config validation, env overrides, device store lifecycle, TOFU, log sanitization,
//! and Go `instances.json` cross-format interoperability tests.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::Duration;

use axum::http::{HeaderMap, HeaderValue};
use conflua_gate::config::{GateConfig, MAX_PAIRING_TTL};
use conflua_gate::devices::DeviceStore;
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

#[tokio::test]
async fn device_store_lifecycle_and_zero_plaintext_persistence() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("gate.db");

    let store = DeviceStore::open(&path).await.expect("open empty store");
    assert_eq!(store.count_all().await.expect("count empty"), 0);
    let cfg1 = store
        .add("pc-home-01", "https://gate.example.com")
        .await
        .expect("add device");
    assert_eq!(store.count_all().await.expect("count after add"), 1);
    assert_eq!(cfg1.server_device_id, "pc-home-01");
    assert_eq!(cfg1.gate_url, "https://gate.example.com");
    assert!(cfg1.device_secret.starts_with("sec_"));
    assert!(
        store
            .authenticate_or_register("pc-home-01", &cfg1.device_secret, false, 0)
            .await
    );
    assert!(
        !store
            .authenticate_or_register("pc-home-01", "wrong-secret", false, 0)
            .await
    );

    // Plaintext secret must never exist in SQLite file on disk.
    let raw_disk = std::fs::read(&path).expect("read gate.db");
    assert!(
        !raw_disk
            .windows(cfg1.device_secret.len())
            .any(|w| w == cfg1.device_secret.as_bytes()),
        "plaintext secret leaked to sqlite file"
    );

    // Duplicate add fails.
    assert!(store
        .add("pc-home-01", "https://gate.example.com")
        .await
        .is_err());

    // Rotate invalidates previous secret, increments revision, and issues a fresh secret.
    let cfg2 = store
        .rotate("pc-home-01", "https://gate.example.com")
        .await
        .expect("rotate device");
    assert_ne!(cfg2.device_secret, cfg1.device_secret);
    assert!(
        !store
            .authenticate_or_register("pc-home-01", &cfg1.device_secret, false, 0)
            .await
    );
    assert!(
        store
            .authenticate_or_register("pc-home-01", &cfg2.device_secret, false, 0)
            .await
    );
    let after_rotate = store.list_records().await.expect("records");
    assert_eq!(after_rotate[0].revision, 1);

    // Reload from disk preserves hashed credentials and revision.
    let reloaded = DeviceStore::open(&path).await.expect("reopen store");
    assert!(
        reloaded
            .authenticate_or_register("pc-home-01", &cfg2.device_secret, false, 0)
            .await
    );

    // Revoke disables verification, increments revision, and updates active cache.
    reloaded.revoke("pc-home-01").await.expect("revoke");
    assert!(!reloaded.has_active_device("pc-home-01"));
    assert!(
        !reloaded
            .authenticate_or_register("pc-home-01", &cfg2.device_secret, false, 0)
            .await
    );
    let list = reloaded.list().await.expect("list");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].status, "revoked");
    let after_revoke = reloaded.list_records().await.expect("records");
    assert_eq!(after_revoke[0].revision, 2);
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
    assert_eq!(cfg.max_registered_devices, 256);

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

#[tokio::test]
async fn device_store_auto_register_tofu_and_revoke_lockout() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("gate.db");
    let store = DeviceStore::open(&path).await.expect("open store");

    let secret1 = "auto_generated_secret_token_1234567890";
    // Weak secret rejected even when autoRegister=true.
    assert!(
        !store
            .authenticate_or_register("pc-tofu-01", "short", true, 2)
            .await
    );
    // Disabled autoRegister rejects unseen device.
    assert!(
        !store
            .authenticate_or_register("pc-tofu-01", secret1, false, 2)
            .await
    );
    // First connect registers SHA-256 digest in SQLite.
    assert!(
        store
            .authenticate_or_register("pc-tofu-01", secret1, true, 2)
            .await
    );
    let raw_disk = std::fs::read(&path).expect("read disk");
    assert!(!raw_disk
        .windows(secret1.len())
        .any(|w| w == secret1.as_bytes()));

    // Matching reconnect succeeds even with autoRegister=false.
    assert!(
        store
            .authenticate_or_register("pc-tofu-01", secret1, false, 2)
            .await
    );
    // Different secret for same ID must fail (anti-hijack).
    assert!(
        !store
            .authenticate_or_register("pc-tofu-01", "attacker_different_secret_987654321", true, 2)
            .await
    );
    // Max devices cap enforced atomically.
    assert!(
        store
            .authenticate_or_register(
                "pc-tofu-02",
                "second_machine_secret_token_12345678",
                true,
                2
            )
            .await
    );
    assert!(
        !store
            .authenticate_or_register(
                "pc-tofu-03",
                "third_machine_secret_token_123456789",
                true,
                2
            )
            .await
    );
    // Revoked ID cannot be re-registered even with autoRegister=true.
    store.revoke("pc-tofu-01").await.expect("revoke");
    assert!(
        !store
            .authenticate_or_register("pc-tofu-01", secret1, true, 16)
            .await
    );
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

#[tokio::test]
async fn device_store_interoperates_with_go_instances_json_format() {
    let dir = tempfile::tempdir().expect("tempdir");
    let json_path = dir.path().join("instances.json");
    let db_path = dir.path().join("instances.db");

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
    std::fs::write(&json_path, go_json).expect("write Go instances.json");

    // Opening the legacy JSON path automatically derives sibling SQLite DB and imports records.
    let store = DeviceStore::open(&json_path)
        .await
        .expect("open Go instances.json via sqlite migration");
    assert_eq!(store.db_path(), Some(db_path.as_path()));
    assert!(
        store
            .authenticate_or_register("pc-from-go-01", known_secret, false, 128)
            .await
    );
    let summaries = store.list().await.expect("list");
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].server_device_id, "pc-from-go-01");
    assert_eq!(
        summaries[0].secret_digest_hint,
        format!("{}...", &expected_hash[..19])
    );

    // Rotate in SQLite, then re-open with legacy JSON still present: idempotent INSERT OR IGNORE
    // must NOT overwrite the rotated SQLite credential with the stale JSON record.
    let rotated = store
        .rotate("pc-from-go-01", "https://gate.example.com")
        .await
        .expect("rotate migrated device");
    let rust_added = store
        .add("pc-from-rust-02", "https://gate.example.com")
        .await
        .expect("add rust device");
    store.close().await;

    let reopened = DeviceStore::open(&json_path)
        .await
        .expect("reopen after migration");
    assert!(
        !reopened
            .authenticate_or_register("pc-from-go-01", known_secret, false, 128)
            .await
    );
    assert!(
        reopened
            .authenticate_or_register("pc-from-go-01", &rotated.device_secret, false, 128)
            .await
    );
    assert!(
        reopened
            .authenticate_or_register("pc-from-rust-02", &rust_added.device_secret, false, 128)
            .await
    );
    // Original legacy JSON file remains untouched on disk as safe rollback backup.
    assert!(json_path.is_file());
    assert!(db_path.is_file());

    // Also verify GateConfig::resolved_storage_paths resolution rules.
    let mut cfg = GateConfig::default();
    assert_eq!(
        cfg.resolved_storage_paths(),
        (std::path::PathBuf::from("./gate.db"), None)
    );
    cfg.instances_file = "/srv/gate/instances.json".to_string();
    assert_eq!(
        cfg.resolved_storage_paths(),
        (
            std::path::PathBuf::from("/srv/gate/instances.db"),
            Some(std::path::PathBuf::from("/srv/gate/instances.json"))
        )
    );
    cfg.apply_env_with(|k| (k == "CONFLUA_GATE_DB_FILE").then(|| "/data/custom.db".to_string()))
        .expect("apply env db file");
    assert_eq!(
        cfg.resolved_storage_paths(),
        (
            std::path::PathBuf::from("/data/custom.db"),
            Some(std::path::PathBuf::from("/srv/gate/instances.json"))
        )
    );
    // Non-JSON legacy path alongside explicit db_file must not be treated as JSON import source.
    cfg.instances_file = "/srv/gate/other.db".to_string();
    assert_eq!(
        cfg.resolved_storage_paths(),
        (std::path::PathBuf::from("/data/custom.db"), None)
    );

    // Direct import_legacy_json call must immediately refresh active_ids without requiring reload().
    let fresh_db = dir.path().join("direct-import.db");
    let direct_store = DeviceStore::open(&fresh_db).await.expect("open fresh db");
    assert!(!direct_store.has_active_device("pc-from-go-01"));
    let imported = direct_store
        .import_legacy_json(&json_path)
        .await
        .expect("direct import");
    assert_eq!(imported, 1);
    assert!(direct_store.has_active_device("pc-from-go-01"));
    assert_eq!(direct_store.count_all().await.expect("count_all"), 1);
    direct_store.close().await;

    // Concurrent cold open + multi-handle BEGIN IMMEDIATE rotate/revoke on shared WAL DB.
    let shared_db = dir.path().join("concurrent-init.db");
    let (s1, s2, s3) = tokio::join!(
        DeviceStore::open(&shared_db),
        DeviceStore::open(&shared_db),
        DeviceStore::open(&shared_db),
    );
    let (s1, s2, s3) = (s1.expect("s1"), s2.expect("s2"), s3.expect("s3"));
    s1.add("pc-shared-01", "https://gate.example.com")
        .await
        .expect("add shared");
    let (r1, r2) = tokio::join!(
        s2.rotate("pc-shared-01", "https://gate.example.com"),
        s3.rotate("pc-shared-01", "https://gate.example.com"),
    );
    assert!(r1.is_ok() && r2.is_ok());
    s2.revoke("pc-shared-01").await.expect("revoke shared");
    let recs = s1.list_records().await.expect("list records");
    assert_eq!(recs[0].revision, 3);
    s1.close().await;
    s2.close().await;
    s3.close().await;
}
