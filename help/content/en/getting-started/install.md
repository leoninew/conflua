# Download & Install

Official packages are published on [GitHub Releases](https://github.com/leoninew/conflua/releases/latest).

| Platform | Download | How to run |
| --- | --- | --- |
| **Windows x64 (PyWebView)** | `conflua-<version>-windows-x64.zip` | Unzip and run `conflua.exe` (needs WebView2 Runtime) |
| **Windows x64 (Tauri 2, parallel)** | `conflua-<version>-windows-x64-tauri.zip` | Unzip and run `conflua.exe` (needs WebView2 Runtime; Rust shell + Python sidecar) |
| **macOS (Apple Silicon / Intel, PyWebView)** | `conflua-<version>-macos-arm64.zip` / `conflua-<version>-macos-amd64.zip` | Unzip and drag `Conflua.app` into Applications |
| **macOS (Apple Silicon / Intel, Tauri 2 parallel)** | `conflua-<version>-macos-arm64-tauri.zip` / `conflua-<version>-macos-amd64-tauri.zip` | Unzip and drag `Conflua.app` into Applications (Rust shell + WKWebView + Python sidecar) |
| **Android** | `conflua-<version>-android.apk` | Install on your phone and connect via LAN or GATE |
| **Mobile Web / PWA** | No download | Open your PC’s address in a mobile browser and Add to Home Screen |

## Windows Desktop

Windows x64 ships in two parallel editions—**PyWebView** and **Tauri 2**—with equivalent features. Both share `~/.conflua/` (config, databases, window state, and single-instance lock so only one instance runs at a time):

1. Download and unzip `conflua-<version>-windows-x64.zip` (PyWebView) or `conflua-<version>-windows-x64-tauri.zip` (Tauri 2) into a permanent folder.
2. Keep `_internal/` right next to `conflua.exe` (and keep `conflua-cli.exe` alongside it in the Tauri 2 edition).
3. Double-click `conflua.exe` (install Microsoft Edge WebView2 Runtime if prompted).
4. For CLI or stdio MCP use, run `conflua.exe` in the PyWebView folder or `conflua-cli.exe` in the Tauri 2 folder (or add that folder to `PATH`).
5. During the transition, PyWebView prefers newer PyWebView assets; once future Tauri-only releases stop shipping PyWebView assets (while keeping `-tauri` asset names), the transitional PyWebView release automatically upgrades in place to Tauri 2 (`conflua.com` becomes `conflua-cli.exe` for manual CLI scripts; `~/.conflua/` data carries over automatically).

## macOS Desktop

1. Unzip the matching Apple Silicon (`arm64`) or Intel (`amd64`) ZIP (including the parallel `-tauri.zip` edition) and move `Conflua.app` into **Applications**.
2. **First-launch Gatekeeper approval**: Builds are not yet notarized with an Apple Developer ID. If macOS warns on first launch, right-click **Open** or allow it in **System Settings → Privacy & Security → Open Anyway**. When using a fixed self-signed certificate on your own Macs, import and trust the public `.cer` once (see `docs/guide/macos-signing-release.md`) so macOS privacy (TCC) grants persist across updates.
3. On startup, Conflua loads `PATH` from your login shell so installed agent CLIs are found automatically. The CLI binary lives at `Conflua.app/Contents/MacOS/conflua` (PyWebView) or `Conflua.app/Contents/Resources/backend/conflua-cli` (Tauri 2).
4. **Cross-edition upgrade note**: When a future Tauri-only release ships without PyWebView assets, transitional PyWebView automatically replaces `Conflua.app` with Tauri 2. All `~/.conflua/` data is preserved, though lightweight browser `localStorage` state (UI zoom, alert toggles, unsent drafts) resets because WKWebView uses a separate storage container.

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
make desktop-dev        # Build Web assets and launch desktop app from source (PyWebView)
make desktop-tauri-dev  # Build Web assets and launch desktop app from source (Tauri 2, requires Rust 1.90+)
make install            # Install editable conflua CLI (bundled plugin syncs automatically on launch)
make uninstall          # Uninstall CLI, plugins, and local marketplace registrations
```

Headless server mode (`make webapi` or `uv run --locked --no-sync python -m conflua.server`) listens on `http://127.0.0.1:9081` by default. See [CLI Reference](../reference/cli.md#desktop-entry).
