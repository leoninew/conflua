# Download & Install

Official packages are published on [GitHub Releases](https://github.com/leoninew/conflua/releases/latest).

| Platform | Download | How to run |
| --- | --- | --- |
| **Windows x64 (PyWebView)** | `conflua-<version>-windows-x64.zip` | Unzip and run `conflua.exe` (needs WebView2 Runtime) |
| **Windows x64 (Tauri 2, parallel)** | `conflua-<version>-windows-x64-tauri.zip` | Unzip and run `conflua.exe` (needs WebView2 Runtime; Rust shell + Python sidecar) |
| **macOS (Apple Silicon / Intel)** | `macos-arm64.zip` / `macos-amd64.zip` | Unzip and drag `Conflua.app` into Applications |
| **Android** | `conflua-<version>-android.apk` | Install on your phone and connect via LAN or GATE |
| **Mobile Web / PWA** | No download | Open your PC’s address in a mobile browser and Add to Home Screen |

## Windows Desktop

Windows x64 ships in two parallel editions—**PyWebView** and **Tauri 2**—with equivalent features. Both share `~/.conflua/` (config, databases, window state, and single-instance lock so only one instance runs at a time):

1. Download and unzip `conflua-<version>-windows-x64.zip` (PyWebView) or `conflua-<version>-windows-x64-tauri.zip` (Tauri 2) into a permanent folder.
2. Keep `_internal/` right next to `conflua.exe` (and keep `conflua-cli.exe` alongside it in the Tauri 2 edition).
3. Double-click `conflua.exe` (install Microsoft Edge WebView2 Runtime if prompted).
4. For CLI or stdio MCP use, run `conflua.exe` in the PyWebView folder or `conflua-cli.exe` in the Tauri 2 folder (or add that folder to `PATH`).
5. In-app updates stay on the same edition track (PyWebView updates to PyWebView; Tauri 2 updates to Tauri 2). To switch editions, exit one and launch the other—your local data carries over automatically.

## macOS Desktop

1. Unzip `macos-arm64.zip` (Apple Silicon) or `macos-amd64.zip` (Intel) and move `Conflua.app` into **Applications**.
2. If macOS warns on first launch, allow it in **System Settings → Privacy & Security → Open Anyway**.
3. On startup, Conflua loads `PATH` from your login shell so installed agent CLIs are found automatically. The CLI binary lives at `Conflua.app/Contents/MacOS/conflua`.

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
