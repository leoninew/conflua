use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

pub const GITHUB_REPO: &str = "leoninew/conflua";
pub const GITHUB_API_LATEST_URL: &str =
    "https://api.github.com/repos/leoninew/conflua/releases/latest";
pub const GITHUB_API_RELEASES_URL: &str =
    "https://api.github.com/repos/leoninew/conflua/releases?per_page=10";
pub const MAX_RELEASE_NOTES_LENGTH: usize = 2000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DesktopSystem {
    Windows,
    Macos,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DesktopArch {
    X64,
    Amd64,
    Arm64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DesktopPlatformTarget {
    pub system: DesktopSystem,
    pub architecture: DesktopArch,
}

impl DesktopPlatformTarget {
    pub fn windows_x64() -> Self {
        Self {
            system: DesktopSystem::Windows,
            architecture: DesktopArch::X64,
        }
    }

    pub fn macos_amd64() -> Self {
        Self {
            system: DesktopSystem::Macos,
            architecture: DesktopArch::Amd64,
        }
    }

    pub fn macos_arm64() -> Self {
        Self {
            system: DesktopSystem::Macos,
            architecture: DesktopArch::Arm64,
        }
    }

    pub fn suffix(self) -> String {
        let sys = match self.system {
            DesktopSystem::Windows => "windows",
            DesktopSystem::Macos => "macos",
        };
        let arch = match self.architecture {
            DesktopArch::X64 => "x64",
            DesktopArch::Amd64 => "amd64",
            DesktopArch::Arm64 => "arm64",
        };
        format!("{sys}-{arch}")
    }
}

/// Primary release ZIP asset name (without legacy `-tauri` suffix).
pub fn expected_desktop_asset_name(version: &str, target: DesktopPlatformTarget) -> String {
    format!("conflua-{version}-{}.zip", target.suffix())
}

/// Candidate ZIP asset names in priority order (plain name first, `-tauri` fallback).
pub fn expected_desktop_asset_names(version: &str, target: DesktopPlatformTarget) -> [String; 2] {
    [
        expected_desktop_asset_name(version, target),
        format!("conflua-{version}-{}-tauri.zip", target.suffix()),
    ]
}

/// Primary Windows NSIS installer asset name (without legacy `-tauri` suffix).
pub fn expected_windows_nsis_asset_name(version: &str) -> String {
    format!("conflua-{version}-windows-x64-setup.exe")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseAssetCandidate {
    pub version: String,
    pub release_tag: String,
    pub release_name: String,
    pub release_url: String,
    pub release_notes: Option<String>,
    pub published_at: Option<String>,
    pub asset_name: String,
    pub download_url: String,
    pub asset_size: Option<u64>,
    pub expected_sha256: Option<String>,
    pub sha256_url: Option<String>,
}

fn parse_uint_no_leading_zero(s: &str) -> Option<u64> {
    if s.is_empty() || (s.len() > 1 && s.starts_with('0')) {
        return None;
    }
    if !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse::<u64>().ok()
}

/// Parse strict `v?MAJOR.MINOR.PATCH` semver without leading zeros or prerelease suffixes.
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim();
    let stripped = trimmed.strip_prefix('v').unwrap_or(trimmed);
    let mut parts = stripped.split('.');
    let major = parse_uint_no_leading_zero(parts.next()?)?;
    let minor = parse_uint_no_leading_zero(parts.next()?)?;
    let patch = parse_uint_no_leading_zero(parts.next()?)?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

pub fn is_newer_version(latest: &str, current: &str) -> bool {
    match (parse_semver(latest), parse_semver(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

/// Extract the first standalone 64-hex-char SHA-256 digest token from checksum text.
pub fn parse_sha256_text(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    for token in trimmed.split(|c: char| !c.is_ascii_alphanumeric()) {
        if token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(token.to_ascii_lowercase());
        }
    }
    None
}

pub fn parse_asset_digest(digest: Option<&Value>) -> Option<String> {
    let raw = digest?.as_str()?.trim();
    let rest = raw
        .get(..7)
        .filter(|prefix| prefix.eq_ignore_ascii_case("sha256:"))
        .map(|_| &raw[7..])?;
    parse_sha256_text(rest)
}

pub fn is_trusted_github_url(url: &str) -> bool {
    let Ok(parsed) = Url::parse(url.trim()) else {
        return false;
    };
    if parsed.scheme() != "https" {
        return false;
    }
    let Some(raw_host) = parsed.host_str() else {
        return false;
    };
    let host = raw_host.to_ascii_lowercase();
    let host = host.trim_end_matches('.');
    host == "api.github.com"
        || host == "github.com"
        || host == "githubusercontent.com"
        || host.ends_with(".githubusercontent.com")
}

pub fn detect_desktop_target(
    platform_name: Option<&str>,
    machine_name: Option<&str>,
) -> Option<DesktopPlatformTarget> {
    let plat = platform_name
        .unwrap_or(std::env::consts::OS)
        .to_ascii_lowercase();
    let machine = machine_name
        .unwrap_or(std::env::consts::ARCH)
        .to_ascii_lowercase();
    if matches!(plat.as_str(), "win32" | "windows")
        && matches!(machine.as_str(), "amd64" | "x86_64")
    {
        return Some(DesktopPlatformTarget::windows_x64());
    }
    if matches!(plat.as_str(), "darwin" | "macos") && matches!(machine.as_str(), "x86_64" | "amd64")
    {
        return Some(DesktopPlatformTarget::macos_amd64());
    }
    if matches!(plat.as_str(), "darwin" | "macos")
        && matches!(machine.as_str(), "arm64" | "aarch64")
    {
        return Some(DesktopPlatformTarget::macos_arm64());
    }
    None
}

pub fn trim_release_notes(raw: Option<&Value>) -> Option<String> {
    let cleaned = raw?.as_str()?.trim();
    if cleaned.is_empty() {
        return None;
    }
    if cleaned.chars().count() > MAX_RELEASE_NOTES_LENGTH {
        let truncated: String = cleaned.chars().take(MAX_RELEASE_NOTES_LENGTH - 1).collect();
        return Some(format!("{}…", truncated.trim_end()));
    }
    Some(cleaned.to_string())
}

pub fn extract_desktop_release_candidate(
    release: &Value,
    target: DesktopPlatformTarget,
) -> Option<ReleaseAssetCandidate> {
    extract_candidate_with_names(release, |ver| {
        expected_desktop_asset_names(ver, target).to_vec()
    })
}

/// Extract a Windows NSIS setup installer candidate if present in a GitHub release object.
pub fn extract_windows_nsis_release_candidate(release: &Value) -> Option<ReleaseAssetCandidate> {
    extract_candidate_with_names(release, |ver| vec![expected_windows_nsis_asset_name(ver)])
}

fn extract_candidate_with_names<F>(
    release: &Value,
    candidate_names: F,
) -> Option<ReleaseAssetCandidate>
where
    F: FnOnce(&str) -> Vec<String>,
{
    let obj = release.as_object()?;
    if obj.get("draft").and_then(Value::as_bool) == Some(true)
        || obj.get("prerelease").and_then(Value::as_bool) == Some(true)
    {
        return None;
    }
    let raw_tag = obj.get("tag_name")?.as_str()?.trim();
    let (major, minor, patch) = parse_semver(raw_tag)?;
    let version = format!("{major}.{minor}.{patch}");
    let assets = obj.get("assets")?.as_array()?;

    let mut matched_name: Option<String> = None;
    let mut matched_asset: Option<&serde_json::Map<String, Value>> = None;
    let names = candidate_names(&version);
    for wanted in &names {
        for item in assets {
            if let Some(asset_obj) = item.as_object() {
                if asset_obj.get("name").and_then(Value::as_str) == Some(wanted.as_str()) {
                    matched_name = Some(wanted.clone());
                    matched_asset = Some(asset_obj);
                    break;
                }
            }
        }
        if matched_asset.is_some() {
            break;
        }
    }

    let matched_name = matched_name?;
    let matched_asset = matched_asset?;
    let download_url = matched_asset
        .get("browser_download_url")?
        .as_str()?
        .trim()
        .to_string();
    if !is_trusted_github_url(&download_url) {
        return None;
    }

    let sha_name = format!("{matched_name}.sha256");
    let sha256_url = assets.iter().find_map(|item| {
        let asset_obj = item.as_object()?;
        if asset_obj.get("name").and_then(Value::as_str) != Some(sha_name.as_str()) {
            return None;
        }
        let u = asset_obj.get("browser_download_url")?.as_str()?.trim();
        is_trusted_github_url(u).then(|| u.to_string())
    });

    let asset_size = matched_asset
        .get("size")
        .and_then(Value::as_u64)
        .filter(|&s| s > 0);
    let release_url = obj
        .get("html_url")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|u| is_trusted_github_url(u))
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("https://github.com/{GITHUB_REPO}/releases/tag/{raw_tag}"));
    let release_name = obj
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(raw_tag)
        .to_string();
    let published_at = obj
        .get("published_at")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);

    Some(ReleaseAssetCandidate {
        version,
        release_tag: raw_tag.to_string(),
        release_name,
        release_url,
        release_notes: trim_release_notes(obj.get("body")),
        published_at,
        asset_name: matched_name,
        download_url,
        asset_size,
        expected_sha256: parse_asset_digest(matched_asset.get("digest")),
        sha256_url,
    })
}

pub fn select_desktop_release_from_list(
    releases: &Value,
    target: DesktopPlatformTarget,
) -> Option<ReleaseAssetCandidate> {
    let list = releases.as_array()?;
    let mut best: Option<(ReleaseAssetCandidate, (u64, u64, u64))> = None;
    for item in list {
        if let Some(candidate) = extract_desktop_release_candidate(item, target) {
            if let Some(semver) = parse_semver(&candidate.version) {
                if best.as_ref().is_none_or(|(_, b)| semver > *b) {
                    best = Some((candidate, semver));
                }
            }
        }
    }
    best.map(|(c, _)| c)
}
