//! Dedicated process-isolated tracing test verifying structured device auth logs never leak secrets.

use std::io::Write;
use std::sync::{Arc, Mutex};

use conflua_gate::devices::DeviceStore;

#[derive(Clone)]
struct BufferWriter(Arc<Mutex<Vec<u8>>>);

impl Write for BufferWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn device_auth_logs_structured_reasons_without_secrets() {
    let captured = Arc::new(Mutex::new(Vec::<u8>::new()));
    let writer_buf = Arc::clone(&captured);
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .with_ansi(false)
        .with_writer(move || BufferWriter(Arc::clone(&writer_buf)))
        .finish();
    tracing::subscriber::set_global_default(subscriber).expect("set global tracing subscriber");

    let dir = tempfile::tempdir().expect("tempdir");
    let store = DeviceStore::open(dir.path().join("gate.db"))
        .await
        .expect("open store");
    let secret = "top_secret_never_logged_1234567890";
    let wrong_secret = "wrong_secret_never_logged_09876543";

    assert!(
        !store
            .authenticate_or_register("pc-log-01", secret, false, 16)
            .await
    );
    assert!(
        store
            .authenticate_or_register("pc-log-01", secret, true, 16)
            .await
    );
    assert!(
        !store
            .authenticate_or_register("pc-log-01", wrong_secret, true, 16)
            .await
    );

    let logs = String::from_utf8_lossy(&captured.lock().unwrap()).to_string();
    for want in [
        "auto_register_disabled",
        "tunnel device auto-registered",
        "secret_mismatch",
    ] {
        assert!(
            logs.contains(want),
            "expected log to contain {want:?}, got:\n{logs}"
        );
    }
    for forbidden in [secret, wrong_secret] {
        assert!(
            !logs.contains(forbidden),
            "log leaked plaintext secret:\n{logs}"
        );
    }
}
