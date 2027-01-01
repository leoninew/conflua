use conflua_desktop_host::exit_flow::{DesktopExitSessionFailure, ExitSessionPort};
use conflua_desktop_host::shell_actions::{WorkspaceActionResult, WorkspaceDirectoryResolver};
use conflua_desktop_host::update::archive::{
    compute_file_sha256, extract_desktop_archive, validate_desktop_archive,
};
use conflua_desktop_host::update::bridge::{
    dismiss_portable_migration_marker, read_portable_migration_marker,
    write_portable_migration_marker, PORTABLE_MIGRATION_FILENAME,
};
use conflua_desktop_host::update::installer::{
    build_macos_updater_script, build_windows_updater_script, clear_last_update_error,
    detect_install_capability, is_packaged_desktop_executable, ps_quote, read_last_update_error,
    sanitized_updater_env, sh_quote, InstallCapability, UpdaterScriptParams,
    LAST_UPDATE_ERROR_FILENAME,
};
use conflua_desktop_host::update::manager::DesktopUpdateManager;
use conflua_desktop_host::update::operations::download_and_verify_archive;
use conflua_desktop_host::update::release::{
    detect_desktop_target, expected_desktop_asset_name, expected_desktop_asset_names,
    expected_windows_nsis_asset_name, extract_desktop_release_candidate,
    extract_windows_nsis_release_candidate, is_newer_version, is_trusted_github_url, parse_semver,
    parse_sha256_text, select_desktop_release_from_list, DesktopPlatformTarget,
    GITHUB_API_LATEST_URL, GITHUB_API_RELEASES_URL,
};
use conflua_desktop_host::update::state::UpdateStatus;
use conflua_desktop_host::update::transport::{
    download_archive_stream, fetch_latest_candidate, parse_content_range, HttpRequest,
    HttpResponseStream, ReqwestHttpTransport, TransportError, UpdateHttpTransport,
};
use conflua_desktop_host::{
    CloseBehaviorRequest, DesktopEventBus, DesktopHostService, DesktopWindowStateStore,
    InitialDirectoryRequest, ResolvedLanguage, UpdaterMode, WindowGeometryRequest,
    WorkspaceActionRequest, WorkspaceEditorRequest,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, VecDeque};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tempfile::TempDir;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

fn build_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let file = File::create(path).expect("create zip");
    let mut writer = ZipWriter::new(file);
    let opts = SimpleFileOptions::default();
    for (name, data) in entries {
        writer.start_file(*name, opts).expect("start_file");
        writer.write_all(data).expect("write_all");
    }
    writer.finish().expect("finish zip");
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    hex::encode(h.finalize())
}

struct MockStream {
    status: u16,
    headers: BTreeMap<String, String>,
    chunks: VecDeque<Result<Vec<u8>, TransportError>>,
}

impl HttpResponseStream for MockStream {
    fn status(&self) -> u16 {
        self.status
    }

    fn header(&self, name: &str) -> Option<String> {
        let lower = name.to_ascii_lowercase();
        self.headers
            .iter()
            .find(|(k, _)| k.to_ascii_lowercase() == lower)
            .map(|(_, v)| v.clone())
    }

    fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, TransportError> {
        match self.chunks.pop_front() {
            Some(Ok(bytes)) => Ok(Some(bytes)),
            Some(Err(err)) => Err(err),
            None => Ok(None),
        }
    }
}

type MockHandler =
    Box<dyn Fn(&HttpRequest) -> Result<Box<dyn HttpResponseStream>, TransportError> + Send + Sync>;

struct MockTransport {
    handler: MockHandler,
    recorded: Mutex<Vec<(String, BTreeMap<String, String>)>>,
}

impl MockTransport {
    fn new<F>(handler: F) -> Arc<Self>
    where
        F: Fn(&HttpRequest) -> Result<Box<dyn HttpResponseStream>, TransportError>
            + Send
            + Sync
            + 'static,
    {
        Arc::new(Self {
            handler: Box::new(handler),
            recorded: Mutex::new(Vec::new()),
        })
    }

    fn requests(&self) -> Vec<(String, BTreeMap<String, String>)> {
        self.recorded.lock().unwrap().clone()
    }
}

impl UpdateHttpTransport for MockTransport {
    fn get(&self, request: HttpRequest) -> Result<Box<dyn HttpResponseStream>, TransportError> {
        self.recorded
            .lock()
            .unwrap()
            .push((request.url.clone(), request.headers.clone()));
        (self.handler)(&request)
    }
}

fn ok_bytes_stream(bytes: Vec<u8>) -> Box<dyn HttpResponseStream> {
    let mut headers = BTreeMap::new();
    headers.insert("content-length".to_string(), bytes.len().to_string());
    Box::new(MockStream {
        status: 200,
        headers,
        chunks: VecDeque::from([Ok(bytes)]),
    })
}

fn sample_windows_zip(path: &Path) -> Vec<u8> {
    build_zip(
        path,
        &[
            ("conflua/conflua.exe", b"win-exe"),
            ("conflua/conflua-cli.exe", b"win-cli"),
            ("conflua/_internal/runtime.dll", b"dll"),
        ],
    );
    fs::read(path).expect("read zip")
}

fn sample_macos_zip(path: &Path) -> Vec<u8> {
    build_zip(
        path,
        &[
            ("Conflua.app/Contents/MacOS/conflua", b"mac-exe"),
            ("Conflua.app/Contents/Info.plist", b"<plist/>"),
            (
                "Conflua.app/Contents/Resources/backend/conflua-cli",
                b"mac-cli",
            ),
            (
                "Conflua.app/Contents/Resources/backend/_internal/lib.dylib",
                b"dylib",
            ),
        ],
    );
    fs::read(path).expect("read zip")
}

#[test]
fn release_asset_matching_prefers_plain_names_and_supports_fallback() {
    assert_eq!(parse_semver("v1.2.3"), Some((1, 2, 3)));
    assert_eq!(parse_semver("01.2.3"), None);
    assert_eq!(parse_semver("1.2.3-rc1"), None);
    assert!(is_newer_version("1.0.1", "1.0.0"));
    assert!(!is_newer_version("1.0.0", "1.0.0"));

    let win = DesktopPlatformTarget::windows_x64();
    let mac_amd = DesktopPlatformTarget::macos_amd64();
    let mac_arm = DesktopPlatformTarget::macos_arm64();

    assert_eq!(
        expected_desktop_asset_name("2.0.0", win),
        "conflua-2.0.0-windows-x64.zip"
    );
    assert_eq!(
        expected_desktop_asset_names("2.0.0", win),
        [
            "conflua-2.0.0-windows-x64.zip".to_string(),
            "conflua-2.0.0-windows-x64-tauri.zip".to_string(),
        ]
    );
    assert_eq!(
        expected_windows_nsis_asset_name("2.0.0"),
        "conflua-2.0.0-windows-x64-setup.exe"
    );
    assert_eq!(
        expected_desktop_asset_name("2.0.0", mac_amd),
        "conflua-2.0.0-macos-amd64.zip"
    );
    assert_eq!(
        expected_desktop_asset_name("2.0.0", mac_arm),
        "conflua-2.0.0-macos-arm64.zip"
    );
    assert_eq!(
        detect_desktop_target(Some("win32"), Some("x86_64")),
        Some(win)
    );
    assert_eq!(
        detect_desktop_target(Some("darwin"), Some("amd64")),
        Some(mac_amd)
    );
    assert_eq!(
        detect_desktop_target(Some("darwin"), Some("aarch64")),
        Some(mac_arm)
    );
    assert_eq!(detect_desktop_target(Some("linux"), Some("x86_64")), None);

    assert!(is_trusted_github_url(
        "https://api.github.com/repos/leoninew/conflua/releases/latest"
    ));
    assert!(is_trusted_github_url(
        "https://objects.githubusercontent.com/pkg.zip"
    ));
    assert!(!is_trusted_github_url("http://github.com/a/b"));
    assert!(!is_trusted_github_url(
        "https://evil.github.com.attacker.test/pkg.zip"
    ));

    let digest = "a".repeat(64);
    assert_eq!(
        parse_sha256_text(&format!("{digest}  conflua.zip\n")),
        Some(digest.clone())
    );

    let release_both = json!({
        "tag_name": "v1.5.0",
        "name": "Release 1.5.0",
        "html_url": "https://github.com/leoninew/conflua/releases/tag/v1.5.0",
        "body": "Notes",
        "published_at": "2026-12-28T00:00:00Z",
        "draft": false,
        "prerelease": false,
        "assets": [
            {
                "name": "conflua-1.5.0-windows-x64-tauri.zip",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v1.5.0/conflua-1.5.0-windows-x64-tauri.zip",
                "size": 100
            },
            {
                "name": "conflua-1.5.0-windows-x64.zip",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v1.5.0/conflua-1.5.0-windows-x64.zip",
                "size": 200,
                "digest": format!("sha256:{digest}")
            },
            {
                "name": "conflua-1.5.0-windows-x64.zip.sha256",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v1.5.0/conflua-1.5.0-windows-x64.zip.sha256",
                "size": 80
            },
            {
                "name": "conflua-1.5.0-windows-x64-setup.exe",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v1.5.0/conflua-1.5.0-windows-x64-setup.exe",
                "size": 300
            },
            {
                "name": "conflua-1.5.0-macos-arm64.zip",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v1.5.0/conflua-1.5.0-macos-arm64.zip",
                "size": 250
            },
            {
                "name": "conflua-1.5.0-macos-arm64.zip.sha256",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v1.5.0/conflua-1.5.0-macos-arm64.zip.sha256",
                "size": 80
            }
        ]
    });

    let win_cand = extract_desktop_release_candidate(&release_both, win).expect("win cand");
    assert_eq!(win_cand.asset_name, "conflua-1.5.0-windows-x64.zip");
    assert_eq!(win_cand.expected_sha256.as_deref(), Some(digest.as_str()));
    assert!(win_cand.sha256_url.is_some());

    let nsis_cand = extract_windows_nsis_release_candidate(&release_both).expect("nsis cand");
    assert_eq!(nsis_cand.asset_name, "conflua-1.5.0-windows-x64-setup.exe");

    let mac_cand = extract_desktop_release_candidate(&release_both, mac_arm).expect("mac cand");
    assert_eq!(mac_cand.asset_name, "conflua-1.5.0-macos-arm64.zip");
    assert!(mac_cand.sha256_url.is_some());

    // Fallback to legacy -tauri asset when plain asset is absent.
    let release_legacy = json!({
        "tag_name": "v1.4.0",
        "assets": [
            {
                "name": "conflua-1.4.0-macos-amd64-tauri.zip",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v1.4.0/conflua-1.4.0-macos-amd64-tauri.zip",
                "size": 150
            }
        ]
    });
    let legacy_cand = extract_desktop_release_candidate(&release_legacy, mac_amd).expect("legacy");
    assert_eq!(
        legacy_cand.asset_name,
        "conflua-1.4.0-macos-amd64-tauri.zip"
    );

    // Draft / prerelease and untrusted URLs are ignored.
    let draft = json!({ "tag_name": "v9.9.9", "draft": true, "assets": [] });
    assert!(extract_desktop_release_candidate(&draft, win).is_none());

    let list = json!([release_legacy, draft, release_both]);
    assert_eq!(
        select_desktop_release_from_list(&list, win)
            .unwrap()
            .version,
        "1.5.0"
    );
}

#[test]
fn archive_validation_blocks_traversal_and_platform_mixing() {
    let tmp = TempDir::new().expect("tempdir");
    let win = DesktopPlatformTarget::windows_x64();
    let mac = DesktopPlatformTarget::macos_arm64();

    let win_zip = tmp.path().join("win.zip");
    sample_windows_zip(&win_zip);
    assert!(validate_desktop_archive(&win_zip, win).is_ok());
    assert!(validate_desktop_archive(&win_zip, mac).is_err());

    let mac_zip = tmp.path().join("mac.zip");
    sample_macos_zip(&mac_zip);
    assert!(validate_desktop_archive(&mac_zip, mac).is_ok());
    assert!(validate_desktop_archive(&mac_zip, win).is_err());

    // Mixed archive containing both Windows exe and macOS app bundle must fail.
    let mixed_zip = tmp.path().join("mixed.zip");
    build_zip(
        &mixed_zip,
        &[
            ("conflua/conflua.exe", b"win"),
            ("conflua/conflua-cli.exe", b"cli"),
            ("conflua/_internal/a.dll", b"dll"),
            ("Conflua.app/Contents/MacOS/conflua", b"mac"),
        ],
    );
    assert!(validate_desktop_archive(&mixed_zip, win).is_err());
    assert!(validate_desktop_archive(&mixed_zip, mac).is_err());

    // Traversal & absolute paths must fail.
    let traversal_zip = tmp.path().join("traversal.zip");
    build_zip(&traversal_zip, &[("conflua/../evil.exe", b"x")]);
    assert!(validate_desktop_archive(&traversal_zip, win).is_err());

    let abs_zip = tmp.path().join("abs.zip");
    build_zip(&abs_zip, &[("C:\\Windows\\evil.exe", b"x")]);
    assert!(validate_desktop_archive(&abs_zip, win).is_err());

    // Valid Windows extraction succeeds.
    let stage = tmp.path().join("stage");
    let extracted = extract_desktop_archive(&win_zip, &stage, win).expect("extract win");
    assert!(extracted.join("conflua.exe").is_file());
    assert!(extracted.join("conflua-cli.exe").is_file());
    assert!(extracted.join("_internal").is_dir());

    // SHA-256 helper matches direct hash.
    let bytes = fs::read(&win_zip).expect("read");
    assert_eq!(
        compute_file_sha256(&win_zip).expect("sha"),
        sha256_hex(&bytes)
    );
}

#[test]
fn portable_migration_marker_write_read_and_dismiss() {
    let tmp = TempDir::new().expect("tempdir");
    let user_root = tmp.path().join("user");
    let old_portable = tmp.path().join("old-portable");
    let new_nsis = tmp.path().join("new-nsis");
    fs::create_dir_all(&user_root).unwrap();
    fs::create_dir_all(&old_portable).unwrap();
    fs::create_dir_all(&new_nsis).unwrap();

    write_portable_migration_marker(
        &user_root,
        &old_portable,
        Some("1.5.0"),
        Some("2026-12-28T00:00:00Z"),
    )
    .expect("write marker");
    assert!(user_root.join(PORTABLE_MIGRATION_FILENAME).is_file());

    // Hidden when running from the same portable install dir.
    assert!(read_portable_migration_marker(&user_root, Some(&old_portable)).is_none());

    // Shown when running from the new NSIS install dir.
    let marker = read_portable_migration_marker(&user_root, Some(&new_nsis)).expect("read marker");
    assert_eq!(marker.target_version.as_deref(), Some("1.5.0"));
    assert!(marker.exists);

    // Dismiss removes marker without touching old portable dir.
    assert!(dismiss_portable_migration_marker(&user_root));
    assert!(!dismiss_portable_migration_marker(&user_root));
    assert!(old_portable.is_dir());
}

#[test]
fn updater_scripts_capability_and_persisted_error() {
    assert_eq!(ps_quote("a'b"), "'a''b'");
    assert_eq!(sh_quote("a'b"), "'a'\"'\"'b'");

    let mut env = BTreeMap::new();
    env.insert("PATH".to_string(), "/bin".to_string());
    env.insert("_MEIPASS2".to_string(), "/tmp/mei".to_string());
    env.insert("PYTHONPATH".to_string(), "/tmp/py".to_string());
    let cleaned = sanitized_updater_env(&env);
    assert!(cleaned.contains_key("PATH"));
    assert!(!cleaned.contains_key("_MEIPASS2"));
    assert!(!cleaned.contains_key("PYTHONPATH"));

    let tmp = TempDir::new().expect("tempdir");
    let install_win = tmp.path().join("install-win");
    let staged_win = tmp.path().join("stage-win");
    let updates_dir = tmp.path().join("updates").join("2.0.0");
    let log_file = tmp.path().join("logs").join("updater.log");

    let win_script = build_windows_updater_script(&UpdaterScriptParams {
        old_pid: 1234,
        install_root: &install_win,
        staged_root: &staged_win,
        updates_dir: &updates_dir,
        log_file: &log_file,
        version: "2.0.0",
        stage_parent_dir: Some(tmp.path()),
        launch_work_dir: None,
        error_file: None,
        extra_wait_pids: &[5678, 1234],
    });
    assert!(win_script.contains("[System.IO.Directory]::Move"));
    assert!(win_script.contains("Restore-Backup"));
    assert!(win_script.contains("$WaitPids = @(1234, 5678)"));
    assert!(win_script.contains("install_dir_locked"));

    let install_mac = tmp.path().join("Conflua.app");
    let staged_mac = tmp.path().join("stage-mac/Conflua.app");
    let mac_script = build_macos_updater_script(&UpdaterScriptParams {
        old_pid: 42,
        install_root: &install_mac,
        staged_root: &staged_mac,
        updates_dir: &updates_dir,
        log_file: &log_file,
        version: "2.0.0",
        stage_parent_dir: Some(tmp.path()),
        launch_work_dir: None,
        error_file: None,
        extra_wait_pids: &[99],
    });
    assert!(mac_script.starts_with("#!/bin/sh\n"));
    assert!(mac_script.contains(r#"WAIT_PIDS="42 99""#));
    assert!(mac_script.contains("com.apple.quarantine"));
    assert!(mac_script.contains("install_dir_locked"));

    // Persisted apply error handling.
    fs::create_dir_all(&updates_dir).unwrap();
    let updates_root = tmp.path().join("updates");
    let err_file = updates_root.join(LAST_UPDATE_ERROR_FILENAME);
    fs::write(
        &err_file,
        r#"{"version":"2.0.0","errorCode":"install_dir_locked","message":"busy","failedAt":123}"#,
    )
    .unwrap();
    let persisted = read_last_update_error(&updates_root, "1.0.0").expect("persisted");
    assert_eq!(persisted.error_code, "install_dir_locked");
    assert_eq!(persisted.failed_at, Some(123));
    assert!(clear_last_update_error(&updates_root));
    assert!(read_last_update_error(&updates_root, "1.0.0").is_none());

    // Install capability detection.
    assert_eq!(
        detect_install_capability(false, None, Some("windows"))
            .reason
            .as_deref(),
        Some("not_frozen")
    );
    fs::create_dir_all(install_win.join("_internal")).unwrap();
    fs::write(install_win.join("conflua.exe"), b"exe").unwrap();
    assert!(
        detect_install_capability(true, Some(&install_win.join("conflua.exe")), Some("win32"))
            .can_apply_in_place
    );
    fs::write(install_win.join("uninstall.exe"), b"unins").unwrap();
    assert_eq!(
        detect_install_capability(true, Some(&install_win.join("conflua.exe")), Some("win32"))
            .reason
            .as_deref(),
        Some("nsis_managed")
    );
    let app_exe = tmp.path().join("Conflua.app/Contents/MacOS/conflua");
    fs::create_dir_all(app_exe.parent().unwrap()).unwrap();
    fs::write(&app_exe, b"bin").unwrap();
    assert!(detect_install_capability(true, Some(&app_exe), Some("darwin")).can_apply_in_place);
}

#[test]
fn download_stream_resumes_with_range_and_verifies_sha256() {
    assert_eq!(parse_content_range("bytes 5-9/20"), Some((5, 9, Some(20))));
    assert_eq!(parse_content_range("bytes 0-9/*"), Some((0, 9, None)));
    assert_eq!(parse_content_range("bytes 10-5/20"), None);

    let tmp = TempDir::new().expect("tempdir");
    let win_zip = tmp.path().join("source.zip");
    let payload = sample_windows_zip(&win_zip);
    let split = payload.len() / 2;
    let first_half = payload[..split].to_vec();
    let second_half = payload[split..].to_vec();
    let total_len = payload.len() as u64;
    let expected_sha = sha256_hex(&payload);

    let dest = tmp.path().join("downloaded.zip");
    let attempt_counter = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter_clone = Arc::clone(&attempt_counter);
    let transport = MockTransport::new(move |req| {
        let idx = counter_clone.fetch_add(1, Ordering::SeqCst);
        if idx == 0 {
            let mut headers = BTreeMap::new();
            headers.insert("content-length".to_string(), total_len.to_string());
            Ok(Box::new(MockStream {
                status: 200,
                headers,
                chunks: VecDeque::from([
                    Ok(first_half.clone()),
                    Err(TransportError::TransientNetwork("connection reset".into())),
                ]),
            }))
        } else {
            let range = req.headers.get("Range").cloned().unwrap_or_default();
            assert_eq!(range, format!("bytes={split}-"));
            let mut headers = BTreeMap::new();
            headers.insert("content-length".to_string(), second_half.len().to_string());
            headers.insert(
                "content-range".to_string(),
                format!("bytes {split}-{}/{}", total_len - 1, total_len),
            );
            Ok(Box::new(MockStream {
                status: 206,
                headers,
                chunks: VecDeque::from([Ok(second_half.clone())]),
            }))
        }
    });

    let (dl, actual_sha, total) = download_archive_stream(
        transport.as_ref(),
        "https://github.com/leoninew/conflua/releases/download/v2.0.0/conflua-2.0.0-windows-x64.zip",
        &dest,
        "1.0.0",
        Some(total_len),
        &|| false,
        &|_, _| {},
        Duration::from_millis(0),
        3,
        Duration::from_millis(0),
    )
    .expect("download ok")
    .expect("not cancelled");

    assert_eq!(dl, total_len);
    assert_eq!(total, Some(total_len));
    assert_eq!(actual_sha, expected_sha);
    assert_eq!(fs::read(&dest).unwrap(), payload);
    assert_eq!(transport.requests().len(), 2);
}

#[test]
fn update_manager_discovers_via_fallback_and_downloads_verified_archive() {
    let tmp = TempDir::new().expect("tempdir");
    let win = DesktopPlatformTarget::windows_x64();
    let zip_src = tmp.path().join("release.zip");
    let zip_bytes = sample_windows_zip(&zip_src);
    let zip_sha = sha256_hex(&zip_bytes);
    let zip_bytes_clone = zip_bytes.clone();
    let sha_text = format!("{zip_sha}  conflua-2.1.0-windows-x64.zip\n");

    let transport = MockTransport::new(move |req| {
        if req.url == GITHUB_API_LATEST_URL {
            return Err(TransportError::HttpStatus {
                status: 404,
                url: req.url.clone(),
            });
        }
        if req.url == GITHUB_API_RELEASES_URL {
            let body = json!([{
                "tag_name": "v2.1.0",
                "name": "Conflua 2.1.0",
                "html_url": "https://github.com/leoninew/conflua/releases/tag/v2.1.0",
                "assets": [
                    {
                        "name": "conflua-2.1.0-windows-x64.zip",
                        "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v2.1.0/conflua-2.1.0-windows-x64.zip",
                        "size": zip_bytes_clone.len()
                    },
                    {
                        "name": "conflua-2.1.0-windows-x64.zip.sha256",
                        "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v2.1.0/conflua-2.1.0-windows-x64.zip.sha256",
                        "size": sha_text.len()
                    }
                ]
            }]);
            return Ok(ok_bytes_stream(serde_json::to_vec(&body).unwrap()));
        }
        if req.url.ends_with(".sha256") {
            return Ok(ok_bytes_stream(sha_text.as_bytes().to_vec()));
        }
        if req.url.ends_with(".zip") {
            return Ok(ok_bytes_stream(zip_bytes_clone.clone()));
        }
        Err(TransportError::HttpStatus {
            status: 404,
            url: req.url.clone(),
        })
    });

    // Verify fallback fetch_latest_candidate directly.
    let cand = fetch_latest_candidate(transport.as_ref(), win, "1.0.0")
        .expect("fetch")
        .expect("candidate");
    assert_eq!(cand.version, "2.1.0");

    // Verify SHA-256 mismatch cleans up .part file.
    let bad_cand = conflua_desktop_host::update::release::ReleaseAssetCandidate {
        expected_sha256: Some("0".repeat(64)),
        ..cand.clone()
    };
    let bad_err = download_and_verify_archive(
        &tmp.path().join("bad-updates"),
        &bad_cand,
        win,
        transport.as_ref(),
        "1.0.0",
        &|| false,
        &|_, _| {},
        &|_, _| {},
        Duration::from_millis(0),
    );
    assert!(bad_err.is_err());
    assert!(!tmp
        .path()
        .join("bad-updates/2.1.0/conflua-2.1.0-windows-x64.zip.part")
        .exists());

    // Full manager flow: check -> available -> download -> ready_to_install.
    let mgr = DesktopUpdateManager::with_options(
        tmp.path().join("user"),
        "1.0.0",
        Some(win),
        InstallCapability::denied(None, "not_frozen"),
        transport,
        Some(Arc::new(|| 1_700_000_000_000)),
        None,
        None,
    );
    let _ = mgr.check_for_update(true);
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while mgr.get_state().status == UpdateStatus::Checking && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    let after_check = mgr.get_state();
    assert_eq!(after_check.status, UpdateStatus::Available);
    assert_eq!(after_check.latest_version.as_deref(), Some("2.1.0"));

    let _ = mgr.download_update();
    while matches!(
        mgr.get_state().status,
        UpdateStatus::Downloading | UpdateStatus::Verifying
    ) && std::time::Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(10));
    }
    let after_dl = mgr.get_state();
    assert_eq!(after_dl.status, UpdateStatus::ReadyToInstall);
    assert_eq!(after_dl.progress, Some(100));
    assert!(after_dl
        .downloaded_path
        .as_deref()
        .is_some_and(|p| Path::new(p).is_file()));
}

struct StubExitSessions;
impl ExitSessionPort for StubExitSessions {
    fn active_session_ids(&self) -> Vec<String> {
        vec!["sess-1".to_string(), "sess-2".to_string()]
    }

    fn close_active_sessions(&self) -> Result<Vec<DesktopExitSessionFailure>, String> {
        Ok(vec![DesktopExitSessionFailure::new(
            "sess-1", "busy", "timeout",
        )])
    }
}

struct StubWorkspaceResolver(PathBuf);
impl WorkspaceDirectoryResolver for StubWorkspaceResolver {
    fn resolve_workspace_directory(
        &self,
        room_id: &str,
        _channel_id: Option<&str>,
    ) -> Result<PathBuf, WorkspaceActionResult> {
        if room_id == "r1" {
            Ok(self.0.clone())
        } else {
            Err(WorkspaceActionResult::err("not_found", "room_not_found"))
        }
    }

    fn resolve_git_worktree_directory(
        &self,
        _room_id: &str,
        _worktree_root_id: &str,
    ) -> Result<PathBuf, WorkspaceActionResult> {
        Err(WorkspaceActionResult::err(
            "not_found",
            "workspace_root_not_found",
        ))
    }
}

#[test]
fn desktop_host_service_covers_all_21_endpoint_behaviors() {
    let tmp = TempDir::new().expect("tempdir");
    let user_root = tmp.path().join("user");
    let old_portable = tmp.path().join("old-portable");
    let nsis_dir = tmp.path().join("nsis");
    fs::create_dir_all(&user_root).unwrap();
    fs::create_dir_all(&old_portable).unwrap();
    fs::create_dir_all(&nsis_dir).unwrap();
    write_portable_migration_marker(&user_root, &old_portable, Some("1.2.3"), None).unwrap();

    let notified = Arc::new(AtomicBool::new(false));
    let notified_clone = Arc::clone(&notified);
    let activated = Arc::new(AtomicBool::new(false));
    let activated_clone = Arc::clone(&activated);
    let shutdown_called = Arc::new(AtomicBool::new(false));
    let shutdown_clone = Arc::clone(&shutdown_called);

    let service = DesktopHostService::builder()
        .current_version("0.239.2")
        .window_state_store(Arc::new(DesktopWindowStateStore::new(&user_root)))
        .exit_sessions(Arc::new(StubExitSessions))
        .workspace_resolver(Arc::new(StubWorkspaceResolver(tmp.path().to_path_buf())))
        .event_bus(DesktopEventBus::default())
        .language(Arc::new(|| ResolvedLanguage::En))
        .tray_available(Some(true))
        .updater_mode(UpdaterMode::Tauri)
        .user_root(user_root.clone())
        .current_install_dir(Some(nsis_dir))
        .notify_offline(Arc::new(move |_| {
            notified_clone.store(true, Ordering::SeqCst);
        }))
        .on_activate(Arc::new(move || {
            activated_clone.store(true, Ordering::SeqCst);
        }))
        .on_shutdown(Arc::new(move |_| {
            shutdown_clone.store(true, Ordering::SeqCst);
        }))
        .build();

    let info = service.get_shell_info();
    assert!(info.tray_available);
    assert_eq!(info.language, ResolvedLanguage::En);
    assert!(info.portable_migration.is_some());

    let dismissed = service.dismiss_portable_migration();
    assert!(dismissed.dismissed && dismissed.removed);
    assert!(service.get_shell_info().portable_migration.is_none());

    let cb = service.set_close_behavior("minimize_to_tray").unwrap();
    assert_eq!(cb.close_behavior, "minimize_to_tray");
    assert!(service.set_close_behavior("nope").is_err());

    let geo = service
        .update_window_geometry(&WindowGeometryRequest {
            width: Some(1280),
            height: Some(720),
            x: Some(100),
            y: Some(80),
            maximized: Some(false),
        })
        .unwrap();
    assert_eq!(geo.width, 1280);
    assert_eq!(geo.height, 720);

    let active = service.get_active_exit_sessions();
    assert_eq!(active.count, 2);
    let closed = service.close_exit_sessions().unwrap();
    assert_eq!(closed.status, "partial");
    assert_eq!(closed.failures.len(), 1);

    assert_eq!(service.notify_offline().status, "ok");
    assert!(notified.load(Ordering::SeqCst));

    assert_eq!(service.update_state().unwrap().managed_by_shell, Some(true));
    assert_eq!(
        service.update_check(true).unwrap().managed_by_shell,
        Some(true)
    );
    assert_eq!(
        service.update_download().unwrap().managed_by_shell,
        Some(true)
    );
    assert_eq!(
        service.update_cancel().unwrap().managed_by_shell,
        Some(true)
    );
    assert_eq!(
        service.update_install().unwrap().managed_by_shell,
        Some(true)
    );
    assert_eq!(
        service.update_open_download().unwrap().get("ok"),
        Some(&json!(false))
    );

    let explorer_err = service.open_workspace_in_explorer(&WorkspaceActionRequest {
        room_id: "missing".into(),
        channel_id: None,
        root_id: None,
        relative_path: None,
    });
    assert_eq!(explorer_err.code.as_deref(), Some("room_not_found"));
    let terminal_err = service.open_workspace_in_terminal(&WorkspaceActionRequest {
        room_id: "missing".into(),
        channel_id: None,
        root_id: None,
        relative_path: None,
    });
    assert_eq!(terminal_err.code.as_deref(), Some("room_not_found"));
    let editor_err = service.open_workspace_in_editor(&WorkspaceEditorRequest {
        room_id: "r1".into(),
        channel_id: None,
        root_id: Some("bad-root".into()),
        relative_path: None,
        line: None,
        column: None,
    });
    assert_eq!(editor_err.code.as_deref(), Some("invalid_root"));

    let init_dir = service.resolve_initial_directory(&InitialDirectoryRequest {
        initial_path: tmp
            .path()
            .join("nonexistent/file.txt")
            .to_string_lossy()
            .into_owned(),
        resolve_command: false,
    });
    assert_eq!(init_dir.path, tmp.path().to_string_lossy());

    let png = service.render_tray_icon(true).expect("tray png");
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));

    assert_eq!(service.activate().status, "activated");
    assert!(activated.load(Ordering::SeqCst));

    // Close behavior DTO serde sanity check.
    let _req: CloseBehaviorRequest = serde_json::from_str(r#"{"behavior":"exit"}"#).unwrap();

    assert_eq!(service.request_shutdown(true).unwrap().status, "stopping");
    std::thread::sleep(Duration::from_millis(120));
    assert!(shutdown_called.load(Ordering::SeqCst));
}

#[test]
fn sanitized_updater_env_strips_pyinstaller_and_orca_host_vars() {
    let mut base = BTreeMap::new();
    base.insert("PATH".into(), "/usr/local/bin:/usr/bin".into());
    base.insert("CONFLUA_PROFILE".into(), "prod".into());
    base.insert("ORCA".into(), "keep-exact".into());
    base.insert("MY_ORCA_FLAG".into(), "keep-non-prefix".into());
    base.insert("_MEIPASS2".into(), "/tmp/meipass".into());
    base.insert("PYTHONHOME".into(), "/tmp/py".into());
    base.insert("ORCA_PANE_KEY".into(), "pane-1".into());
    base.insert("orca_agent_hook_port".into(), "4321".into());
    base.insert("TERM_PROGRAM".into(), "Orca".into());
    base.insert("TERM_PROGRAM_VERSION".into(), "1.4.2".into());

    let clean = sanitized_updater_env(&base);
    assert_eq!(
        clean.get("PATH").map(String::as_str),
        Some("/usr/local/bin:/usr/bin")
    );
    assert_eq!(
        clean.get("CONFLUA_PROFILE").map(String::as_str),
        Some("prod")
    );
    assert_eq!(clean.get("ORCA").map(String::as_str), Some("keep-exact"));
    assert_eq!(
        clean.get("MY_ORCA_FLAG").map(String::as_str),
        Some("keep-non-prefix")
    );
    for stripped in [
        "_MEIPASS2",
        "PYTHONHOME",
        "ORCA_PANE_KEY",
        "orca_agent_hook_port",
        "TERM_PROGRAM",
        "TERM_PROGRAM_VERSION",
    ] {
        assert!(
            !clean.contains_key(stripped),
            "expected {stripped} to be stripped from updater env"
        );
    }

    let mut non_orca = BTreeMap::new();
    non_orca.insert("PATH".into(), "/usr/bin".into());
    non_orca.insert("ORCA_TAB_ID".into(), "tab-1".into());
    non_orca.insert("TERM_PROGRAM".into(), "WezTerm".into());
    non_orca.insert("TERM_PROGRAM_VERSION".into(), "20260101".into());
    let clean_non_orca = sanitized_updater_env(&non_orca);
    assert!(!clean_non_orca.contains_key("ORCA_TAB_ID"));
    assert_eq!(
        clean_non_orca.get("TERM_PROGRAM").map(String::as_str),
        Some("WezTerm")
    );
    assert_eq!(
        clean_non_orca
            .get("TERM_PROGRAM_VERSION")
            .map(String::as_str),
        Some("20260101")
    );
}

#[test]
fn reqwest_transport_fetches_and_times_out_from_non_tokio_thread() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("build tokio runtime");

    let addr = rt.block_on(async {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind local test server");
        let addr = listener.local_addr().expect("local_addr");
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = [0u8; 1024];
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    if req.starts_with("GET /ok ") {
                        let body = r#"{"ok":true}"#;
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        );
                        let _ = socket.write_all(resp.as_bytes()).await;
                    } else if req.starts_with("GET /notfound ") {
                        let resp = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                        let _ = socket.write_all(resp.as_bytes()).await;
                    } else if req.starts_with("GET /slow ") {
                        tokio::time::sleep(Duration::from_secs(5)).await;
                    }
                });
            }
        });
        addr
    });

    let transport = Arc::new(
        ReqwestHttpTransport::new(rt.handle().clone()).expect("init ReqwestHttpTransport"),
    );

    // Run every transport call from a plain OS thread with NO Tokio runtime entered,
    // reproducing `conflua-desktop-update-check`'s exact threading model.
    let t_ok = Arc::clone(&transport);
    let ok_body = std::thread::spawn(move || {
        let mut stream = t_ok
            .get(HttpRequest {
                url: format!("http://{addr}/ok"),
                headers: BTreeMap::new(),
                timeout: Duration::from_secs(5),
            })
            .expect("GET /ok should succeed from non-tokio OS thread");
        assert_eq!(stream.status(), 200);
        let mut out = Vec::new();
        while let Some(chunk) = stream.next_chunk().expect("read chunk") {
            out.extend_from_slice(&chunk);
        }
        String::from_utf8(out).expect("utf8 body")
    })
    .join()
    .expect("ok worker thread must not panic");
    assert_eq!(ok_body, r#"{"ok":true}"#);

    let t_404 = Arc::clone(&transport);
    let err_404 = std::thread::spawn(move || {
        t_404
            .get(HttpRequest {
                url: format!("http://{addr}/notfound"),
                headers: BTreeMap::new(),
                timeout: Duration::from_secs(5),
            })
            .err()
            .expect("404 should return HttpStatus error")
    })
    .join()
    .expect("404 worker thread must not panic");
    assert!(matches!(
        err_404,
        TransportError::HttpStatus { status: 404, .. }
    ));

    let t_slow = Arc::clone(&transport);
    let err_timeout = std::thread::spawn(move || {
        t_slow
            .get(HttpRequest {
                url: format!("http://{addr}/slow"),
                headers: BTreeMap::new(),
                timeout: Duration::from_millis(200),
            })
            .err()
            .expect("slow endpoint should time out")
    })
    .join()
    .expect("timeout worker thread must not panic");
    assert!(matches!(err_timeout, TransportError::Timeout));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn update_manager_recovers_from_panicking_transport_and_emits_error_event() {
    let tmp = TempDir::new().expect("tempdir");
    let bus = DesktopEventBus::new(16, Duration::from_secs(2));
    let sub = bus.subscribe().expect("subscribe SSE");

    let transport = MockTransport::new(
        |_req| -> Result<Box<dyn HttpResponseStream>, TransportError> {
            panic!("simulated reactor panic in update transport");
        },
    );

    let mgr = DesktopUpdateManager::with_options(
        tmp.path().join("user"),
        "0.247.3",
        Some(DesktopPlatformTarget::macos_arm64()),
        InstallCapability::denied(None, "not_frozen"),
        transport,
        Some(Arc::new(|| 1_700_000_000_000)),
        None,
        None,
    );
    mgr.attach_event_sink(Some(Arc::new(bus.clone())));

    let initial = mgr.check_for_update(true);
    assert_eq!(initial.status, UpdateStatus::Checking);

    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while mgr.get_state().status == UpdateStatus::Checking && std::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let settled = mgr.get_state();
    assert_eq!(settled.status, UpdateStatus::Error);
    assert_eq!(settled.error_code.as_deref(), Some("check_failed"));
    assert!(settled
        .error_message
        .as_deref()
        .is_some_and(|m| m.contains("simulated reactor panic")));

    // Event bus must receive both the initial `checking` frame and the terminal `error` frame.
    let frame1 = sub.next_frame().await.expect("checking SSE frame");
    let frame2 = sub.next_frame().await.expect("error SSE frame");
    assert!(frame1.contains("\"status\":\"checking\""));
    assert!(frame2.contains("\"status\":\"error\""));
    assert!(frame2.contains("\"errorCode\":\"check_failed\""));
}

#[test]
fn packaged_desktop_executable_detection_distinguishes_bundles_from_dev_builds() {
    let tmp = TempDir::new().expect("tempdir");

    // macOS .app bundle sidecar -> packaged.
    let mac_sidecar = tmp
        .path()
        .join("Conflua.app/Contents/Resources/backend/conflua-cli");
    fs::create_dir_all(mac_sidecar.parent().unwrap()).unwrap();
    fs::write(&mac_sidecar, b"bin").unwrap();
    assert!(is_packaged_desktop_executable(
        Some(&mac_sidecar),
        Some("macos")
    ));

    // macOS dev build in target/debug -> NOT packaged.
    let mac_dev = tmp.path().join("target/debug/conflua-cli");
    fs::create_dir_all(mac_dev.parent().unwrap()).unwrap();
    fs::write(&mac_dev, b"bin").unwrap();
    assert!(!is_packaged_desktop_executable(
        Some(&mac_dev),
        Some("macos")
    ));

    // Windows portable install dir with conflua.exe + _internal -> packaged.
    let win_dir = tmp.path().join("win-portable");
    fs::create_dir_all(win_dir.join("_internal")).unwrap();
    fs::write(win_dir.join("conflua.exe"), b"exe").unwrap();
    let win_cli = win_dir.join("conflua-cli.exe");
    fs::write(&win_cli, b"cli").unwrap();
    assert!(is_packaged_desktop_executable(
        Some(&win_cli),
        Some("windows")
    ));

    // Windows dev dir without conflua.exe -> NOT packaged.
    let win_dev = tmp.path().join("win-dev/conflua-cli.exe");
    fs::create_dir_all(win_dev.parent().unwrap()).unwrap();
    fs::write(&win_dev, b"cli").unwrap();
    assert!(!is_packaged_desktop_executable(
        Some(&win_dev),
        Some("windows")
    ));
}

#[cfg(windows)]
#[test]
fn windows_updater_script_has_no_verbatim_paths_and_executes_atomic_swap() {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let tmp = TempDir::new().expect("tempdir");
    let install_dir = tmp.path().join("Conflua");
    let stage_parent = tmp.path().join("stage-parent");
    let staged_dir = stage_parent.join("Conflua");
    let updates_dir = tmp.path().join("updates").join("9.9.9");
    let log_file = tmp.path().join("logs").join("updater.log");
    let error_file = tmp.path().join("updates").join(LAST_UPDATE_ERROR_FILENAME);

    fs::create_dir_all(install_dir.join("_internal")).unwrap();
    fs::write(install_dir.join("version.txt"), b"0.1.0").unwrap();
    fs::create_dir_all(staged_dir.join("_internal")).unwrap();
    fs::write(staged_dir.join("version.txt"), b"9.9.9").unwrap();
    fs::create_dir_all(&updates_dir).unwrap();
    // Pre-seed a stale error marker that successful apply must clear.
    fs::write(
        &error_file,
        r#"{"version":"9.9.9","errorCode":"install_failed","message":"stale"}"#,
    )
    .unwrap();

    // Use a nonexistent/already-exited PID so WaitPids finishes immediately.
    let script = build_windows_updater_script(&UpdaterScriptParams {
        old_pid: 999_999,
        install_root: &install_dir,
        staged_root: &staged_dir,
        updates_dir: &updates_dir,
        log_file: &log_file,
        version: "9.9.9",
        stage_parent_dir: Some(&stage_parent),
        launch_work_dir: Some(tmp.path()),
        error_file: Some(&error_file),
        extra_wait_pids: &[],
    });

    assert!(
        !script.contains(r"\\?\"),
        "Windows updater script must never contain verbatim \\\\?\\ prefixes:\n{script}"
    );

    let script_path = tmp.path().join("apply-update-9.9.9.ps1");
    let mut bom = vec![0xEF, 0xBB, 0xBF];
    bom.extend_from_slice(script.as_bytes());
    fs::write(&script_path, bom).unwrap();

    let status = Command::new("powershell.exe")
        .args([
            "-NoLogo",
            "-NonInteractive",
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&script_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .expect("run powershell updater script");

    assert!(status.success(), "updater script failed: {status:?}");
    assert_eq!(
        fs::read_to_string(install_dir.join("version.txt")).unwrap(),
        "9.9.9"
    );
    assert!(
        !error_file.exists(),
        "successful apply must clear last-update-error.json"
    );
    assert!(
        !stage_parent.exists(),
        "successful apply must clean up stage parent dir"
    );
    assert!(
        !updates_dir.exists(),
        "successful apply must clean up version updates dir"
    );
    let log_text = fs::read_to_string(&log_file).unwrap_or_default();
    assert!(
        log_text.contains("Updater finished successfully"),
        "unexpected updater log: {log_text}"
    );
}

#[test]
fn workspace_action_request_serde_compat_and_sandbox_errors() {
    let legacy_minimal: WorkspaceActionRequest =
        serde_json::from_str(r#"{"roomId":"r1"}"#).unwrap();
    assert_eq!(legacy_minimal.room_id, "r1");
    assert_eq!(legacy_minimal.channel_id, None);
    assert_eq!(legacy_minimal.root_id, None);
    assert_eq!(legacy_minimal.relative_path, None);

    let legacy_channel: WorkspaceActionRequest =
        serde_json::from_str(r#"{"roomId":"r1","channelId":"c1"}"#).unwrap();
    assert_eq!(legacy_channel.room_id, "r1");
    assert_eq!(legacy_channel.channel_id.as_deref(), Some("c1"));
    assert_eq!(legacy_channel.root_id, None);
    assert_eq!(legacy_channel.relative_path, None);

    let extended: WorkspaceActionRequest = serde_json::from_str(
        r#"{"roomId":"r1","channelId":"c1","rootId":"worktree:0123456789ab","relativePath":"src/main.rs"}"#,
    )
    .unwrap();
    assert_eq!(extended.room_id, "r1");
    assert_eq!(extended.channel_id.as_deref(), Some("c1"));
    assert_eq!(extended.root_id.as_deref(), Some("worktree:0123456789ab"));
    assert_eq!(extended.relative_path.as_deref(), Some("src/main.rs"));

    assert!(
        serde_json::from_str::<WorkspaceActionRequest>(r#"{"roomId":"r1","extra":1}"#).is_err()
    );

    let tmp = TempDir::new().expect("tempdir");
    let service = DesktopHostService::builder()
        .workspace_resolver(Arc::new(StubWorkspaceResolver(tmp.path().to_path_buf())))
        .build();

    for (root_id, relative_path, expected_status, expected_code) in [
        (Some("bad-root"), None, "invalid_request", "invalid_root"),
        (
            Some("main"),
            Some("../escape"),
            "invalid_path",
            "invalid_relative_path",
        ),
        (
            Some("main"),
            Some("/etc/passwd"),
            "invalid_path",
            "invalid_relative_path",
        ),
        (
            Some("main"),
            Some("a\nb.txt"),
            "invalid_path",
            "invalid_relative_path",
        ),
        (
            Some("main"),
            Some("missing.rs"),
            "missing_path",
            "file_not_found",
        ),
    ] {
        let req = WorkspaceActionRequest {
            room_id: "r1".into(),
            channel_id: Some("c1".into()),
            root_id: root_id.map(str::to_string),
            relative_path: relative_path.map(str::to_string),
        };
        let explorer_res = service.open_workspace_in_explorer(&req);
        assert_eq!(explorer_res.status, expected_status);
        assert_eq!(explorer_res.code.as_deref(), Some(expected_code));
        let terminal_res = service.open_workspace_in_terminal(&req);
        assert_eq!(terminal_res.status, expected_status);
        assert_eq!(terminal_res.code.as_deref(), Some(expected_code));
    }

    // Ensure worktree root_id is forwarded to resolver (StubWorkspaceResolver returns workspace_root_not_found).
    let wt_req = WorkspaceActionRequest {
        room_id: "r1".into(),
        channel_id: None,
        root_id: Some("worktree:0123456789ab".into()),
        relative_path: Some("src/main.rs".into()),
    };
    assert_eq!(
        service.open_workspace_in_explorer(&wt_req).code.as_deref(),
        Some("workspace_root_not_found")
    );
    assert_eq!(
        service.open_workspace_in_terminal(&wt_req).code.as_deref(),
        Some("workspace_root_not_found")
    );
}
