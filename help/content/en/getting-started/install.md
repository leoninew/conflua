# Download & Install

Official packages are published on [GitHub Releases](https://github.com/leoninew/conflua/releases/latest).

| Platform | Download | How to run |
| --- | --- | --- |
| **Windows x64** | `conflua-<version>-windows-x64-setup.exe` / `conflua-<version>-windows-x64.zip` | Recommended per-user NSIS installer (no admin required, signed `latest.json` auto-updates); portable `.zip` also available (with `.sha256` and in-place auto-updates) |
| **macOS (Apple Silicon / Intel)** | `conflua-<version>-macos-arm64.zip` / `conflua-<version>-macos-amd64.zip` | Unzip and drag `Conflua.app` into Applications (with `.sha256`) |
| **Android** | `conflua-<version>-android.apk` | Install on your phone (with `.sha256`) and connect via LAN or GATE |
| **Mobile Web / PWA** | No download | Open your PC’s address in a mobile browser and Add to Home Screen |

## Windows Desktop

Windows x64 ships on Tauri 2 (single-process embedded Rust backend + WebView2) as both a **per-user NSIS installer** (recommended) and a **portable ZIP**:

1. **Installer (recommended)**: Download and run `conflua-<version>-windows-x64-setup.exe` to install for the current user (no administrator privileges required; install Microsoft Edge WebView2 Runtime if prompted).
2. **Portable ZIP**: Download `conflua-<version>-windows-x64.zip`, extract it to a writable folder, and run `conflua.exe` directly; in-app updates verify `.sha256` and replace the portable folder in place automatically.
3. Keep `conflua-cli.exe` and `_internal/` right next to `conflua.exe` in the app folder—do not copy `conflua.exe` alone.
4. For CLI or stdio MCP use, run `conflua-cli.exe` from the app folder (or add it to `PATH`).
5. **Upgrading from legacy `v0.228.0` / `v0.237.1`**: Builds from `v0.239.2` onward auto-upgrade seamlessly to the current non-suffixed releases; legacy `v0.228.0` / `v0.237.1` PyWebView or portable builds should upgrade via `v0.239.2` first or download the latest installer manually. The old portable folder is left untouched with a first-launch cleanup notice (never deleted automatically); `conflua.com` changes to `conflua-cli.exe` (managed MCP re-syncs automatically; update manual CLI scripts); `~/.conflua/` data carries over automatically.

## macOS Desktop

1. Unzip the matching Apple Silicon (`arm64`) or Intel (`amd64`) `.zip` and move `Conflua.app` into **Applications**.
2. **First-launch Gatekeeper approval**: Builds are not yet notarized with an Apple Developer ID. If macOS warns on first launch, right-click **Open** or allow it in **System Settings → Privacy & Security → Open Anyway**. When using a fixed self-signed certificate on your own Macs, import and trust the public `.cer` once (see `docs/guide/macos-signing-release.md`) so macOS privacy (TCC) grants persist across updates.
3. On startup, Conflua loads `PATH` from your login shell so installed agent CLIs are found automatically. The CLI binary lives at `Conflua.app/Contents/Resources/backend/conflua-cli`.
4. **Upgrading from legacy `v0.228.0` / `v0.237.1`**: `v0.239.2` and newer auto-upgrade cleanly to the current non-suffixed `.zip` packages; legacy `v0.228.0` / `v0.237.1` PyWebView installs should upgrade via `v0.239.2` first or replace `Conflua.app` manually. All `~/.conflua/` core data is preserved, though lightweight WKWebView `localStorage` state (UI zoom, alert toggles, unsent drafts) resets once, and the CLI path moves from `Contents/MacOS/conflua` to `Contents/Resources/backend/conflua-cli`.

## Android App

1. Download and install `conflua-<version>-android.apk` (allow “Install unknown apps” when prompted).
2. Open the app to land immediately in **Connections**, tap **Add Device**, and paste your PC’s LAN or GATE address. See [Mobile (Android App & PWA)](../multi-device/mobile.md).

> Developer debug builds install separately as `Conflua Debug` so they coexist cleanly with the release app.

## Mobile Browser / PWA (including iOS)

Open your PC’s LAN URL or GATE link in a mobile browser and install it to your home screen:

- **iOS Safari**: Tap Share → **Add to Home Screen**.
- **Android Chrome**: Tap Menu → **Install app** or **Add to Home screen**.

## Running from Source

```bash
make deps               # Install dependencies
make desktop            # Build Web assets and launch desktop app from source (Tauri 2, requires Rust 1.90+)
make install            # Build and install the Rust conflua CLI (bundled plugin syncs automatically on launch)
make uninstall          # Uninstall CLI, plugins, and local marketplace registrations
```

Headless server mode (`make webapi` or `cargo run --locked -p conflua-server`) listens on `http://127.0.0.1:9081` by default. See [CLI Reference](../reference/cli.md#desktop-entry).
