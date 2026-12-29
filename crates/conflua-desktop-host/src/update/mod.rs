pub mod archive;
pub mod bridge;
pub mod installer;
pub mod manager;
pub mod operations;
pub mod release;
pub mod state;
pub mod transport;

pub use archive::{
    compute_file_sha256, extract_desktop_archive, validate_desktop_archive,
    ArchiveVerificationError, DOWNLOAD_CHUNK_BYTES,
};
pub use bridge::{
    detect_current_install_dir, dismiss_portable_migration_marker, read_portable_migration_marker,
    write_portable_migration_marker, PortableMigrationMarker, PORTABLE_MIGRATION_FILENAME,
};
pub use installer::{
    build_macos_updater_script, build_windows_updater_script, clear_last_update_error,
    detect_install_capability, is_directory_writable, is_packaged_desktop_executable,
    launch_external_updater, open_file_location, ps_quote, read_last_update_error,
    sanitized_updater_env, sh_quote, InstallCapability, PersistedApplyError, UpdaterScriptParams,
    LAST_UPDATE_ERROR_FILENAME,
};
pub use manager::{
    DesktopUpdateManager, CHECK_COOLDOWN_SECONDS, PROGRESS_EMIT_INTERVAL_MS, UPDATE_EVENT_NAME,
};
pub use operations::{
    cleanup_stale_update_files, download_and_verify_archive, fetch_and_probe_latest,
    is_cached_archive_valid, probe_cached_candidate, revalidate_or_discard_cached_archive,
    verify_and_stage_archive, DownloadedArchive,
};
pub use release::{
    detect_desktop_target, expected_desktop_asset_name, expected_desktop_asset_names,
    expected_windows_nsis_asset_name, extract_desktop_release_candidate,
    extract_windows_nsis_release_candidate, is_newer_version, is_trusted_github_url,
    parse_asset_digest, parse_semver, parse_sha256_text, select_desktop_release_from_list,
    DesktopArch, DesktopPlatformTarget, DesktopSystem, ReleaseAssetCandidate,
    GITHUB_API_LATEST_URL, GITHUB_API_RELEASES_URL, GITHUB_REPO, MAX_RELEASE_NOTES_LENGTH,
};
pub use state::{
    classify_check_error, classify_download_error, DesktopUpdateState, UpdateSnapshot, UpdateStatus,
};
pub use transport::{
    download_archive_stream, fetch_json, fetch_latest_candidate, fetch_sha256, parse_content_range,
    HttpRequest, HttpResponseStream, ReqwestHttpTransport, TransportError, UpdateHttpTransport,
    DOWNLOAD_RETRY_DELAY_MS, DOWNLOAD_STREAM_MAX_ATTEMPTS, DOWNLOAD_TIMEOUT_SECONDS,
    MAX_JSON_RESPONSE_BYTES, MAX_SHA256_RESPONSE_BYTES, REQUEST_TIMEOUT_SECONDS,
};
