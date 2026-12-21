# Download & Install

Official packages are published on [GitHub Releases](https://github.com/leoninew/conflua/releases/latest).

| Platform | Download | How to run |
| --- | --- | --- |
| **Windows x64** | `conflua-<version>-windows-x64.zip` | Unzip and run `conflua.exe` (needs WebView2 Runtime) |
| **macOS (Apple Silicon / Intel)** | `macos-arm64.zip` / `macos-amd64.zip` | Unzip and drag `Conflua.app` into Applications |
| **Android** | `conflua-<version>-android.apk` | Install on your phone and connect via LAN or GATE |
| **Mobile Web / PWA** | No download | Open your PC’s address in a mobile browser and Add to Home Screen |

## Windows Desktop

1. Download and unzip `conflua-<version>-windows-x64.zip` into a permanent folder.
2. Keep `_internal/` right next to `conflua.exe`.
3. Double-click `conflua.exe` (install Microsoft Edge WebView2 Runtime if prompted).
4. For CLI use, run `conflua.exe` from that folder (or add it to `PATH`).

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
make deps         # Install dependencies
make desktop-dev  # Build Web assets and launch desktop app from source
make install      # Install editable conflua CLI (bundled plugin syncs automatically on launch)
make uninstall    # Uninstall CLI, plugins, and local marketplace registrations
```

Headless server mode (`make webapi` or `uv run --locked --no-sync python -m conflua.server`) listens on `http://127.0.0.1:9081` by default. See [CLI Reference](../reference/cli.md#desktop-entry).
