//! `conflua-gate` CLI entrypoint supporting `serve` and `device <add|list|rotate|revoke>`
//! (with `instance` kept as a backward-compatible alias).

use std::io::Write;
use std::process::ExitCode;
use std::sync::Arc;

use clap::{Args, Parser, Subcommand};
use conflua_gate::config::GateConfig;
use conflua_gate::devices::DeviceStore;
use conflua_gate::server::GateServer;
use tracing_subscriber::EnvFilter;

#[derive(Debug, Parser)]
#[command(name = "conflua-gate", about = "Conflua public relay Gate service")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Start the Conflua Gate relay HTTP/HTTPS server
    Serve(ServeArgs),
    /// Manage registered PC devices in the SQLite device store
    #[command(alias = "instance")]
    Device {
        #[command(subcommand)]
        action: DeviceCommand,
    },
}

#[derive(Debug, Args)]
struct ServeArgs {
    #[arg(long, value_name = "PATH")]
    config: Option<String>,
    #[arg(long, value_name = "ADDR")]
    listen: Option<String>,
    #[arg(long = "public-origin", value_name = "ORIGIN")]
    public_origin: Option<String>,
    #[arg(long = "static-dir", value_name = "PATH")]
    static_dir: Option<String>,
    #[arg(long = "portal-dir", value_name = "PATH")]
    portal_dir: Option<String>,
    #[arg(long = "docs-dir", value_name = "PATH")]
    docs_dir: Option<String>,
    #[arg(long = "db-file", value_name = "PATH")]
    db_file: Option<String>,
    #[arg(long = "instances-file", value_name = "PATH")]
    instances_file: Option<String>,
    #[arg(long = "tls-cert", value_name = "PATH")]
    tls_cert: Option<String>,
    #[arg(long = "tls-key", value_name = "PATH")]
    tls_key: Option<String>,
    #[arg(
        long = "trusted-proxy",
        num_args = 0..=1,
        default_missing_value = "true",
        action = clap::ArgAction::Set
    )]
    trusted_proxy: Option<bool>,
    #[arg(
        long = "allow-insecure-http",
        num_args = 0..=1,
        default_missing_value = "true",
        action = clap::ArgAction::Set
    )]
    allow_insecure_http: Option<bool>,
    #[arg(
        long = "auto-register",
        num_args = 0..=1,
        default_missing_value = "true",
        action = clap::ArgAction::Set
    )]
    auto_register: Option<bool>,
    #[arg(long = "max-devices", alias = "max-instances", value_name = "N")]
    max_devices: Option<usize>,
    #[arg(long = "admin-path", value_name = "PATH")]
    admin_path: Option<String>,
}

#[derive(Debug, Subcommand)]
enum DeviceCommand {
    Add(DeviceActionArgs),
    List(DeviceActionArgs),
    Rotate(DeviceActionArgs),
    Revoke(DeviceActionArgs),
}

#[derive(Debug, Args)]
struct DeviceActionArgs {
    #[arg(long, value_name = "PATH")]
    config: Option<String>,
    #[arg(long = "db-file", value_name = "PATH")]
    db_file: Option<String>,
    #[arg(long = "instances-file", value_name = "PATH")]
    instances_file: Option<String>,
    #[arg(long = "id", value_name = "ID")]
    id: Option<String>,
    #[arg(long = "public-origin", value_name = "ORIGIN")]
    public_origin: Option<String>,
    #[arg(long = "gate-url", value_name = "URL")]
    gate_url: Option<String>,
    #[arg(long = "json")]
    json: bool,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = run(&args, &mut std::io::stdout(), &mut std::io::stderr());
    ExitCode::from(code as u8)
}

pub fn run(args: &[String], stdout: &mut dyn Write, stderr: &mut dyn Write) -> i32 {
    if args.is_empty() {
        let _ = print_usage(stderr);
        return 2;
    }
    if matches!(args[0].as_str(), "-h" | "--help" | "help") && args.len() == 1 {
        let _ = print_usage(stdout);
        return 0;
    }
    let mut argv = Vec::with_capacity(args.len() + 1);
    argv.push("conflua-gate".to_string());
    argv.extend(args.iter().cloned());

    let parsed = match Cli::try_parse_from(&argv) {
        Ok(cli) => cli,
        Err(err) => {
            if matches!(
                err.kind(),
                clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion
            ) {
                let _ = write!(stdout, "{err}");
                return 0;
            }
            let _ = write!(stderr, "{err}");
            return 2;
        }
    };

    match parsed.command {
        Command::Serve(serve_args) => run_serve(serve_args, stderr),
        Command::Device { action } => run_device(action, stdout, stderr),
    }
}

fn print_usage(w: &mut dyn Write) -> std::io::Result<()> {
    writeln!(w, "Usage:")?;
    writeln!(w, "  conflua-gate serve [flags]")?;
    writeln!(w, "  conflua-gate device <add|list|rotate|revoke> [flags]")
}

fn build_serve_config(args: &ServeArgs) -> Result<GateConfig, String> {
    let mut cfg = if let Some(ref path) = args.config {
        GateConfig::load_file(path).map_err(|err| format!("config error: {err}"))?
    } else {
        GateConfig::default()
    };
    cfg.apply_env()
        .map_err(|err| format!("config env error: {err}"))?;

    if let Some(ref v) = args.listen {
        cfg.listen_addr = v.clone();
    }
    if let Some(ref v) = args.public_origin {
        cfg.public_origin = v.clone();
    }
    if let Some(ref v) = args.static_dir {
        cfg.static_dir = v.clone();
    }
    if let Some(ref v) = args.portal_dir {
        cfg.portal_dir = v.clone();
    }
    if let Some(ref v) = args.docs_dir {
        cfg.docs_dir = v.clone();
    }
    if let Some(ref v) = args.db_file {
        cfg.db_file = v.clone();
    }
    if let Some(ref v) = args.instances_file {
        cfg.instances_file = v.clone();
    }
    if let Some(ref v) = args.tls_cert {
        cfg.tls.cert_file = v.clone();
    }
    if let Some(ref v) = args.tls_key {
        cfg.tls.key_file = v.clone();
    }
    if let Some(v) = args.trusted_proxy {
        cfg.trusted_proxy = v;
    }
    if let Some(v) = args.allow_insecure_http {
        cfg.allow_insecure_http = v;
    }
    if let Some(v) = args.auto_register {
        cfg.auto_register = v;
    }
    if let Some(v) = args.max_devices {
        cfg.max_registered_devices = v;
    }
    if let Some(ref v) = args.admin_path {
        cfg.admin.path = v.clone();
    }
    Ok(cfg)
}

fn init_serve_logging() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stdout)
        .with_ansi(false)
        .try_init();
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}

fn run_serve(args: ServeArgs, stderr: &mut dyn Write) -> i32 {
    let mut cfg = match build_serve_config(&args) {
        Ok(c) => c,
        Err(err) => {
            let _ = writeln!(stderr, "{err}");
            return 1;
        }
    };

    init_serve_logging();

    if let Err(err) = cfg.validate() {
        tracing::error!(error = %err, "invalid gate config");
        let _ = writeln!(stderr, "initialize gate: {err}");
        return 1;
    }

    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(err) => {
            let _ = writeln!(stderr, "initialize runtime: {err}");
            return 1;
        }
    };

    let (db_path, legacy_json) = cfg.resolved_storage_paths();
    let result = rt.block_on(async move {
        let store = Arc::new(
            DeviceStore::open_with_legacy_json(&db_path, legacy_json.clone())
                .await
                .map_err(|err| format!("open device store: {err}"))?,
        );
        let devices_count = store.count_all().await.unwrap_or(0);
        let gate = GateServer::new(cfg.clone(), Arc::clone(&store))?;
        tracing::info!(
            listen = %cfg.listen_addr,
            mode = cfg.mode(),
            publicOrigin = %cfg.public_origin,
            allowHttp = cfg.allow_insecure_http,
            autoRegister = cfg.auto_register,
            maxDevices = cfg.max_registered_devices,
            devicesCount = devices_count,
            dbFile = %db_path.display(),
            legacyInstancesFile = ?legacy_json,
            staticDir = %cfg.static_dir,
            portalDir = %cfg.portal_dir,
            docsDir = %cfg.docs_dir,
            adminEnabled = cfg.admin_enabled(),
            "conflua gate starting"
        );
        let serve_res = gate.listen_and_serve(shutdown_signal()).await;
        store.close().await;
        if serve_res.is_ok() {
            tracing::info!("conflua gate stopped");
        }
        serve_res
    });

    match result {
        Ok(()) => 0,
        Err(err) => {
            tracing::error!(error = %err, "conflua gate stopped with error");
            let _ = writeln!(stderr, "gate server stopped with error: {err}");
            1
        }
    }
}

fn run_device(action: DeviceCommand, stdout: &mut dyn Write, stderr: &mut dyn Write) -> i32 {
    let (kind, args) = match action {
        DeviceCommand::Add(a) => ("add", a),
        DeviceCommand::List(a) => ("list", a),
        DeviceCommand::Rotate(a) => ("rotate", a),
        DeviceCommand::Revoke(a) => ("revoke", a),
    };

    let mut cfg = if let Some(ref path) = args.config {
        match GateConfig::load_file(path) {
            Ok(loaded) => loaded,
            Err(err) => {
                let _ = writeln!(stderr, "config error: {err}");
                return 1;
            }
        }
    } else {
        GateConfig::default()
    };
    if let Err(err) = cfg.apply_env() {
        let _ = writeln!(stderr, "config env error: {err}");
        return 1;
    }
    if let Some(ref path) = args.db_file {
        if !path.is_empty() {
            cfg.db_file = path.clone();
        }
    }
    if let Some(ref path) = args.instances_file {
        if !path.is_empty() {
            cfg.instances_file = path.clone();
        }
    }

    let mut origin = cfg.public_origin.clone();
    if let Some(ref v) = args.public_origin {
        if !v.trim().is_empty() {
            origin = v.trim().to_string();
        }
    }
    if let Some(ref v) = args.gate_url {
        if !v.trim().is_empty() {
            origin = v.trim().to_string();
        }
    }
    if origin.is_empty() {
        origin = "https://conflua.example.com".to_string();
    }

    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(err) => {
            let _ = writeln!(stderr, "initialize runtime: {err}");
            return 1;
        }
    };

    let (db_path, legacy_json) = cfg.resolved_storage_paths();
    rt.block_on(async move {
        let store = match DeviceStore::open_with_legacy_json(&db_path, legacy_json).await {
            Ok(s) => s,
            Err(err) => {
                let _ = writeln!(stderr, "open device store: {err}");
                return 1;
            }
        };

        let code = match kind {
            "add" => {
                let id = args.id.as_deref().map(str::trim).unwrap_or("");
                if id.is_empty() {
                    let _ = writeln!(stderr, "--id is required");
                    2
                } else {
                    match store.add(id, &origin).await {
                        Ok(out) => print_json(stdout, stderr, &out),
                        Err(err) => {
                            let _ = writeln!(stderr, "add device failed: {err}");
                            1
                        }
                    }
                }
            }
            "rotate" => {
                let id = args.id.as_deref().map(str::trim).unwrap_or("");
                if id.is_empty() {
                    let _ = writeln!(stderr, "--id is required");
                    2
                } else {
                    match store.rotate(id, &origin).await {
                        Ok(out) => print_json(stdout, stderr, &out),
                        Err(err) => {
                            let _ = writeln!(stderr, "rotate device failed: {err}");
                            1
                        }
                    }
                }
            }
            "revoke" => {
                let id = args.id.as_deref().map(str::trim).unwrap_or("");
                if id.is_empty() {
                    let _ = writeln!(stderr, "--id is required");
                    2
                } else if let Err(err) = store.revoke(id).await {
                    let _ = writeln!(stderr, "revoke device failed: {err}");
                    1
                } else {
                    let payload = serde_json::json!({
                        "serverDeviceId": id,
                        "status": "revoked",
                    });
                    print_json(stdout, stderr, &payload)
                }
            }
            "list" => match store.list().await {
                Ok(items) => {
                    if args.json {
                        print_json(stdout, stderr, &items)
                    } else {
                        for item in items {
                            let version = item.last_app_version.as_deref().unwrap_or("-");
                            let platform = match (&item.last_platform, &item.last_arch) {
                                (Some(p), Some(a)) => format!("{p}/{a}"),
                                (Some(p), None) => p.clone(),
                                (None, Some(a)) => format!("-/{a}"),
                                (None, None) => "-".to_string(),
                            };
                            let last_seen = item
                                .last_connected_at
                                .map(|ts| ts.format("%Y-%m-%dT%H:%M:%SZ").to_string())
                                .unwrap_or_else(|| "-".to_string());
                            let _ = writeln!(
                                stdout,
                                "{}\t{}\t{}\t{}\t{}\t{}\t{}",
                                item.server_device_id,
                                item.status,
                                item.updated_at.format("%Y-%m-%dT%H:%M:%SZ"),
                                item.secret_digest_hint,
                                version,
                                platform,
                                last_seen
                            );
                        }
                        0
                    }
                }
                Err(err) => {
                    let _ = writeln!(stderr, "list devices failed: {err}");
                    1
                }
            },
            _ => 2,
        };
        store.close().await;
        code
    })
}

fn print_json<T: serde::Serialize>(
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
    value: &T,
) -> i32 {
    match serde_json::to_string_pretty(value) {
        Ok(text) => {
            let _ = writeln!(stdout, "{text}");
            0
        }
        Err(err) => {
            let _ = writeln!(stderr, "encode json: {err}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use conflua_gate::devices::{ClientConnectConfig, DeviceSummary};

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn cli_instance_add_list_rotate_revoke() {
        let dir = tempfile::tempdir().expect("tempdir");
        let instances_path = dir.path().join("instances.json");
        let instances_str = instances_path.to_str().expect("utf8 path");

        // 1. Add instance -> outputs RemoteAccessCard.vue compatible JSON config.
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run(
            &args(&[
                "instance",
                "add",
                "--id",
                "pc-office-01",
                "--instances-file",
                instances_str,
                "--public-origin",
                "https://gate.example.com",
            ]),
            &mut out,
            &mut err,
        );
        assert_eq!(code, 0, "add failed: {}", String::from_utf8_lossy(&err));
        let add_cfg: ClientConnectConfig =
            serde_json::from_slice(&out).expect("unmarshal add output");
        assert_eq!(add_cfg.gate_url, "https://gate.example.com");
        assert_eq!(add_cfg.server_device_id, "pc-office-01");
        assert!(!add_cfg.device_secret.is_empty());

        // Verify SQLite database on disk never stores plaintext secret.
        let db_path = dir.path().join("instances.db");
        let raw_disk = std::fs::read(&db_path).expect("read instances.db");
        assert!(
            !raw_disk
                .windows(add_cfg.device_secret.len())
                .any(|w| w == add_cfg.device_secret.as_bytes()),
            "plaintext secret leaked to disk"
        );

        // 2. List instance in JSON & TSV -> shows active instance without plaintext secret.
        out.clear();
        err.clear();
        let code = run(
            &args(&[
                "instance",
                "list",
                "--instances-file",
                instances_str,
                "--json",
            ]),
            &mut out,
            &mut err,
        );
        assert_eq!(code, 0, "list failed: {}", String::from_utf8_lossy(&err));
        let list_text = String::from_utf8_lossy(&out);
        assert!(
            !list_text.contains(&add_cfg.device_secret),
            "list output leaked plaintext secret"
        );
        let list: Vec<DeviceSummary> = serde_json::from_slice(&out).expect("parse list json");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].status, "active");

        out.clear();
        err.clear();
        let code = run(
            &args(&["instance", "list", "--instances-file", instances_str]),
            &mut out,
            &mut err,
        );
        assert_eq!(code, 0);
        let tsv = String::from_utf8_lossy(&out);
        assert!(tsv.contains("pc-office-01\tactive\t"));
        assert!(!tsv.contains(&add_cfg.device_secret));

        // 3. Rotate instance -> outputs new secret cleanly.
        out.clear();
        err.clear();
        let code = run(
            &args(&[
                "instance",
                "rotate",
                "--id",
                "pc-office-01",
                "--instances-file",
                instances_str,
                "--public-origin",
                "https://gate.example.com",
            ]),
            &mut out,
            &mut err,
        );
        assert_eq!(code, 0, "rotate failed: {}", String::from_utf8_lossy(&err));
        let rot_cfg: ClientConnectConfig =
            serde_json::from_slice(&out).expect("unmarshal rotate output");
        assert!(!rot_cfg.device_secret.is_empty());
        assert_ne!(rot_cfg.device_secret, add_cfg.device_secret);

        // 4. Revoke instance -> updates status to revoked.
        out.clear();
        err.clear();
        let code = run(
            &args(&[
                "instance",
                "revoke",
                "--id",
                "pc-office-01",
                "--instances-file",
                instances_str,
            ]),
            &mut out,
            &mut err,
        );
        assert_eq!(code, 0, "revoke failed: {}", String::from_utf8_lossy(&err));

        out.clear();
        err.clear();
        let code = run(
            &args(&[
                "instance",
                "list",
                "--instances-file",
                instances_str,
                "--json",
            ]),
            &mut out,
            &mut err,
        );
        assert_eq!(code, 0);
        let after: Vec<DeviceSummary> = serde_json::from_slice(&out).expect("parse after json");
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].status, "revoked");
    }

    #[test]
    fn cli_device_add_list_rotate_revoke_with_db_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("gate.db");
        let db_str = db_path.to_str().expect("utf8 path");

        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run(
            &args(&[
                "device",
                "add",
                "--id",
                "pc-dev-01",
                "--db-file",
                db_str,
                "--public-origin",
                "https://gate.example.com",
            ]),
            &mut out,
            &mut err,
        );
        assert_eq!(
            code,
            0,
            "device add failed: {}",
            String::from_utf8_lossy(&err)
        );
        let add_cfg: ClientConnectConfig =
            serde_json::from_slice(&out).expect("unmarshal device add output");
        assert_eq!(add_cfg.server_device_id, "pc-dev-01");

        out.clear();
        err.clear();
        let code = run(
            &args(&["device", "list", "--db-file", db_str, "--json"]),
            &mut out,
            &mut err,
        );
        assert_eq!(code, 0);
        let list: Vec<DeviceSummary> = serde_json::from_slice(&out).expect("list json");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].server_device_id, "pc-dev-01");
        assert_eq!(list[0].status, "active");

        out.clear();
        err.clear();
        let code = run(
            &args(&["device", "revoke", "--id", "pc-dev-01", "--db-file", db_str]),
            &mut out,
            &mut err,
        );
        assert_eq!(code, 0);
    }

    #[test]
    fn cli_serve_flags_and_exit_codes() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        assert_eq!(run(&[], &mut out, &mut err), 2);

        out.clear();
        err.clear();
        assert_eq!(run(&args(&["--help"]), &mut out, &mut err), 0);
        assert!(String::from_utf8_lossy(&out).contains("conflua-gate serve"));

        // Missing --id on device add returns exit code 2.
        let dir = tempfile::tempdir().expect("tempdir");
        let db_str = dir.path().join("gate.db");
        out.clear();
        err.clear();
        assert_eq!(
            run(
                &args(&["device", "add", "--db-file", db_str.to_str().unwrap(),]),
                &mut out,
                &mut err
            ),
            2
        );

        // Parse serve args including Go-style `:8443`, `--auto-register=false`, `--allow-insecure-http`.
        let parsed = Cli::try_parse_from([
            "conflua-gate",
            "serve",
            "--listen",
            ":8443",
            "--public-origin",
            "https://gate.example.com",
            "--static-dir",
            "/srv/web",
            "--portal-dir",
            "/srv/portal",
            "--docs-dir",
            "/srv/docs",
            "--instances-file",
            "/srv/instances.json",
            "--trusted-proxy",
            "--auto-register=false",
            "--allow-insecure-http",
            "--max-instances",
            "64",
        ])
        .expect("parse serve flags");
        match parsed.command {
            Command::Serve(serve_args) => {
                let cfg = build_serve_config(&serve_args).expect("build serve config");
                assert_eq!(cfg.listen_addr, ":8443");
                assert_eq!(cfg.normalized_listen_addr(), "0.0.0.0:8443");
                assert_eq!(cfg.public_origin, "https://gate.example.com");
                assert_eq!(cfg.static_dir, "/srv/web");
                assert_eq!(cfg.portal_dir, "/srv/portal");
                assert_eq!(cfg.docs_dir, "/srv/docs");
                assert_eq!(cfg.instances_file, "/srv/instances.json");
                assert!(cfg.trusted_proxy);
                assert!(!cfg.auto_register);
                assert!(cfg.allow_insecure_http);
                assert_eq!(cfg.max_registered_devices, 64);
            }
            _ => panic!("expected serve subcommand"),
        }
    }
}
