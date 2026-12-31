use crate::window_ops::MAIN_WINDOW_LABEL;
use tauri::ipc::CapabilityBuilder;
use url::{Host, Url};

pub const DYNAMIC_CAPABILITY_ID: &str = "main-dynamic-loopback";

/// Minimal runtime IPC permissions granted solely to the exact bound loopback origin.
///
/// Broad `core:default` is intentionally omitted; only `core:resources:allow-close`
/// (for `@tauri-apps/plugin-updater`'s `Update.close()`) and `core:event:allow-listen` /
/// `core:event:allow-unlisten` (for `@tauri-apps/api/event` native desktop events) are granted.
pub const DYNAMIC_PERMISSIONS: &[&str] = &[
    "dialog:allow-open",
    "dialog:allow-message",
    "dialog:allow-confirm",
    "updater:allow-check",
    "updater:allow-download",
    "updater:allow-install",
    "updater:allow-download-and-install",
    "process:allow-restart",
    "core:resources:allow-close",
    "core:event:allow-listen",
    "core:event:allow-unlisten",
    "allow-exit-app",
    "allow-cancel-exit",
    "allow-shell-set-unread",
    "allow-shell-sync-language",
    "allow-shell-info",
    "allow-prepare-update-install",
    "allow-desktop-shell-get-state",
    "allow-desktop-shell-set-close-behavior",
    "allow-desktop-shell-dismiss-portable-migration",
    "allow-desktop-exit-close-sessions",
    "allow-desktop-exit-notify-offline",
    "allow-desktop-exit-ack",
    "allow-desktop-update-get-state",
    "allow-desktop-update-check",
    "allow-desktop-update-download",
    "allow-desktop-update-cancel",
    "allow-desktop-update-install",
    "allow-desktop-update-open-download",
    "allow-desktop-open-workspace-explorer",
    "allow-desktop-open-workspace-terminal",
    "allow-desktop-open-workspace-editor",
    "allow-desktop-resolve-initial-directory",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DynamicCapabilitySpec {
    pub identifier: &'static str,
    pub window: &'static str,
    pub remote_url_pattern: String,
    pub permissions: Vec<&'static str>,
}

/// Validate a loopback `origin` (`http://127.0.0.1:<port>` or `http://localhost:<port>`)
/// and construct the exact-port capability specification.
pub fn build_dynamic_capability_spec(origin: &str) -> Result<DynamicCapabilitySpec, String> {
    let trimmed = origin.trim();
    if trimmed.contains('*') {
        return Err(format!(
            "Dynamic capability origin must not contain wildcards: '{trimmed}'"
        ));
    }
    let parsed = Url::parse(trimmed).map_err(|err| format!("Invalid origin '{trimmed}': {err}"))?;
    if parsed.scheme() != "http" {
        return Err(format!(
            "Dynamic capability origin must use http scheme: '{trimmed}'"
        ));
    }
    if parsed.path() != "/" || parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(format!(
            "Dynamic capability origin must not include path, query, or fragment: '{trimmed}'"
        ));
    }
    let is_loopback = match parsed.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        Some(Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
        None => false,
    };
    if !is_loopback {
        return Err(format!(
            "Dynamic capability origin must be loopback: '{trimmed}'"
        ));
    }
    let port = parsed.port().ok_or_else(|| {
        format!("Dynamic capability origin must specify an explicit port: '{trimmed}'")
    })?;
    let host = parsed
        .host_str()
        .ok_or_else(|| format!("Dynamic capability origin missing host: '{trimmed}'"))?;

    Ok(DynamicCapabilitySpec {
        identifier: DYNAMIC_CAPABILITY_ID,
        window: MAIN_WINDOW_LABEL,
        remote_url_pattern: format!("http://{host}:{port}/**"),
        permissions: DYNAMIC_PERMISSIONS.to_vec(),
    })
}

/// Build the runtime `CapabilityBuilder` granting minimal IPC permissions only to
/// the exact loopback origin bound by this embedded desktop instance.
pub fn build_dynamic_capability(origin: &str) -> Result<CapabilityBuilder, String> {
    let spec = build_dynamic_capability_spec(origin)?;
    let mut builder = CapabilityBuilder::new(spec.identifier)
        .local(false)
        .window(spec.window)
        .remote(spec.remote_url_pattern);
    for permission in spec.permissions {
        builder = builder.permission(permission);
    }
    Ok(builder)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn static_capabilities_disallow_wildcard_ports_and_core_default() {
        let raw = include_str!("../capabilities/main.json");
        assert!(
            !raw.contains(":*"),
            "static capability must not grant wildcard loopback ports"
        );
        assert!(
            !raw.contains("core:default"),
            "static capability must not grant broad core:default"
        );

        let parsed: Value = serde_json::from_str(raw).expect("valid capabilities/main.json");
        assert_eq!(parsed.get("local"), Some(&Value::Bool(false)));
        assert!(
            parsed.get("remote").is_none(),
            "static capability must not declare static remote.urls"
        );
        let perms = parsed
            .get("permissions")
            .and_then(Value::as_array)
            .expect("permissions array");
        assert!(
            perms.is_empty(),
            "static capability should remain empty; runtime registers exact-origin permissions"
        );
    }

    #[test]
    fn dynamic_capability_binds_exact_origin_and_minimal_permissions() {
        let spec = build_dynamic_capability_spec("http://127.0.0.1:53332").unwrap();
        assert_eq!(spec.identifier, DYNAMIC_CAPABILITY_ID);
        assert_eq!(spec.window, MAIN_WINDOW_LABEL);
        assert_eq!(spec.remote_url_pattern, "http://127.0.0.1:53332/**");
        assert!(!spec.remote_url_pattern.contains(":*"));
        assert!(!spec.permissions.contains(&"core:default"));
        assert!(spec
            .permissions
            .iter()
            .filter(|p| p.starts_with("core:"))
            .all(|p| matches!(
                *p,
                "core:resources:allow-close"
                    | "core:event:allow-listen"
                    | "core:event:allow-unlisten"
            )));
        assert_eq!(
            spec.permissions,
            vec![
                "dialog:allow-open",
                "dialog:allow-message",
                "dialog:allow-confirm",
                "updater:allow-check",
                "updater:allow-download",
                "updater:allow-install",
                "updater:allow-download-and-install",
                "process:allow-restart",
                "core:resources:allow-close",
                "core:event:allow-listen",
                "core:event:allow-unlisten",
                "allow-exit-app",
                "allow-cancel-exit",
                "allow-shell-set-unread",
                "allow-shell-sync-language",
                "allow-shell-info",
                "allow-prepare-update-install",
                "allow-desktop-shell-get-state",
                "allow-desktop-shell-set-close-behavior",
                "allow-desktop-shell-dismiss-portable-migration",
                "allow-desktop-exit-close-sessions",
                "allow-desktop-exit-notify-offline",
                "allow-desktop-exit-ack",
                "allow-desktop-update-get-state",
                "allow-desktop-update-check",
                "allow-desktop-update-download",
                "allow-desktop-update-cancel",
                "allow-desktop-update-install",
                "allow-desktop-update-open-download",
                "allow-desktop-open-workspace-explorer",
                "allow-desktop-open-workspace-terminal",
                "allow-desktop-open-workspace-editor",
                "allow-desktop-resolve-initial-directory",
            ]
        );

        // Ensure CapabilityBuilder accepts every permission identifier without panicking.
        let _builder = build_dynamic_capability("http://127.0.0.1:53332").unwrap();
    }

    #[test]
    fn build_rs_commands_and_dynamic_permissions_stay_in_strict_sync() {
        let build_rs = include_str!("../build.rs");
        let main_rs = include_str!("main.rs");
        let app_permissions: Vec<&str> = DYNAMIC_PERMISSIONS
            .iter()
            .copied()
            .filter(|p| p.starts_with("allow-"))
            .collect();
        assert_eq!(app_permissions.len(), 22);
        for perm in app_permissions {
            let cmd = perm.strip_prefix("allow-").unwrap().replace('-', "_");
            assert!(
                build_rs.contains(&format!("\"{cmd}\"")),
                "build.rs AppManifest missing command {cmd}"
            );
            assert!(
                main_rs.contains(&format!("commands::{cmd}")),
                "main.rs generate_handler! missing commands::{cmd}"
            );
        }
    }

    #[test]
    fn dynamic_capability_rejects_wildcard_non_loopback_or_missing_port() {
        assert!(build_dynamic_capability_spec("http://127.0.0.1:*").is_err());
        assert!(build_dynamic_capability_spec("http://127.0.0.1").is_err());
        assert!(build_dynamic_capability_spec("https://127.0.0.1:53332").is_err());
        assert!(build_dynamic_capability_spec("http://example.com:53332").is_err());
        assert!(build_dynamic_capability_spec("http://127.0.0.1:53332/static/").is_err());
        assert!(build_dynamic_capability_spec("http://localhost:8080").is_ok());
    }

    #[test]
    fn opener_js_click_interception_is_disabled_when_ipc_opener_is_ungranted() {
        assert!(
            !DYNAMIC_PERMISSIONS
                .iter()
                .any(|permission| permission.starts_with("opener:")),
            "minimal dynamic capability must not expose opener IPC commands to web content"
        );
        let main_rs = include_str!("main.rs");
        assert!(
            !main_rs.contains("tauri_plugin_opener::init()"),
            "default tauri_plugin_opener::init() injects JS click interception that calls ungranted plugin:opener|open_url"
        );
        assert!(
            main_rs.contains("open_js_links_on_click(false)"),
            "opener plugin must disable JS link interception so target=_blank links reach on_new_window"
        );
    }
}
