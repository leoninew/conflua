# Download & Install

Conflua ships as a desktop app, a native Android app, and an installable mobile Web / PWA client. All official packages and `.sha256` checksum files are published on [GitHub Releases](https://github.com/leoninew/conflua/releases/latest).

## Packages & Requirements

| Client | Asset | Role | Requirements |
| --- | --- | --- | --- |
| **Windows x64** | `conflua-<version>-windows-x64.zip` | Host PC / Multi-PC controller / CLI | Windows 10/11 x64 + Microsoft Edge WebView2 Runtime |
| **macOS Apple Silicon** | `conflua-<version>-macos-arm64.zip` | Host PC / Multi-PC controller / CLI | Apple Silicon macOS |
| **macOS Intel** | `conflua-<version>-macos-amd64.zip` | Host PC / Multi-PC controller / CLI | x86_64 Intel macOS |
| **Android App** | `conflua-<version>-android.apk` | Mobile multi-PC controller (Local Hub + TTS) | Android device (allow installing unknown apps) |
| **Mobile Web / PWA** | No separate download | Quick browser / home-screen access | Modern mobile browser (Chrome, Safari, etc.) |

> Every package is accompanied by a matching `.sha256` file verified automatically by desktop and Android in-app updaters.

## Windows Desktop

1. Download and extract `conflua-<version>-windows-x64.zip` to a permanent folder.
2. Keep `conflua.exe` alongside its `_internal/` directory.
3. Launch `conflua.exe`. Install Microsoft Edge WebView2 Runtime first if prompted.
4. For CLI usage, invoke `conflua.exe` from the extracted folder (or add that folder to `PATH`).

## macOS Desktop

1. Download `macos-arm64.zip` (Apple Silicon) or `macos-amd64.zip` (Intel) and extract it.
2. Move `Conflua.app` into **Applications** and open it.
   - Packaged macOS builds use ad-hoc signing (no Developer ID notarization or DMG installer yet). If Gatekeeper blocks first launch, allow it under **System Settings → Privacy & Security → Open Anyway**.
3. On startup, Conflua hydrates `PATH` and environment variables from your login shell so installed agent CLIs and Node resolve reliably. The CLI binary is at `Conflua.app/Contents/MacOS/conflua`.

## Android App

1. Download `conflua-<version>-android.apk` on your phone and install it (grant “Install unknown apps” when prompted).
2. On first launch, Android opens its built-in **local Connection Hub in 0ms** without needing a remote server first.
3. Tap **Add Device** and paste a host PC’s LAN URL or GATE pairing link. See [Mobile (Android App & PWA)](../multi-device/mobile.md).

> **Debug and Release coexistence**: Developer debug APKs use package ID `cn.preflite.conflua.debug`, launcher label `Conflua Debug`, and an isolated pairing label so they install side-by-side with the signed release build (`cn.preflite.conflua`).

## Mobile Web / PWA

On iOS or any mobile browser without the APK, open your host PC’s LAN URL or GATE link and install it to your home screen:

- **Android Chrome**: Menu → **Install app** / **Add to Home screen**.
- **iOS Safari**: Share → **Add to Home Screen**.

Standalone PWA mode adapts to top safe areas and reconnects WebSocket event streams automatically on foreground resume.

## Running from Source

For local development or headless server deployments:

```bash
make deps      # Install locked backend, Web, and help-site dependencies
make desktop   # Build Web assets and launch the local desktop shell
make install   # Install conflua CLI and sync the plugin to installed clients
```

Headless server mode (`conflua serve` or `make webapi`) listens on `http://127.0.0.1:9081` by default. See [CLI Reference](../reference/cli.md#desktop-entry) for complete binary paths.
