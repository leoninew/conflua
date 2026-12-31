# Conflua

[简体中文](README.md) | English

[![Desktop](https://github.com/leoninew/conflua/actions/workflows/build-desktop.yml/badge.svg)](https://github.com/leoninew/conflua/actions/workflows/build-desktop.yml)
[![Android](https://github.com/leoninew/conflua/actions/workflows/build-android.yml/badge.svg)](https://github.com/leoninew/conflua/actions/workflows/build-android.yml)

Conflua brings **Codex, Antigravity, Grok Build, and Claude Code** running on one or more computers into a shared workspace. Each PC keeps its own repositories and sessions locally, while you switch across machines from Windows, macOS, Android, or a mobile browser to assign work, watch live activity, and steer progress.

<table>
  <tr>
    <td width="50%" align="center">
      <img src="portal/src/images/portal-hero-en.png" alt="Conflua Agent Team Channel and Multi-Device Collaboration" />
      <br />
      <sub><b>Agent Team Channel</b>: Shared channel, delivery receipts, multi-PC switcher, and Android sync</sub>
    </td>
    <td width="50%" align="center">
      <img src="portal/src/images/portal-dag-en.png" alt="Conflua Task List and Dependency Graph" />
      <br />
      <sub><b>Task DAG</b>: Task list, grouped dependency graph, and live task details</sub>
    </td>
  </tr>
</table>

## Architecture & How It Works

Conflua uses a **local-host + multi-client access** architecture:

- **Code and sessions stay on each PC**: Each machine manages its own repositories, Git worktrees, and agent sessions locally, with messages queued and delivered per member.
- **Direct LAN or outbound GATE relay**: Connect directly over **LAN** on the same network, or dial outbound through **Conflua Gate** (hosted or self-hosted) for remote access without router port forwarding.
- **6-digit pairing with host-side authorization**: Once approved with a 6-digit code, a device switches seamlessly between LAN and GATE; grants stay on the host PC and can be revoked anytime.

![Conflua Architecture](help/content/illustrations/conflua-architecture-en.png)

## Quick Start

1. Download the Windows NSIS installer (`-setup.exe`) or portable archive (`windows-x64.zip`), macOS app archive (`macos-{arm64,amd64}.zip`), or Android APK from [GitHub Releases](https://github.com/leoninew/conflua/releases/latest).
2. Install and sign in to the agent CLIs you want to use (Conflua Desktop syncs its plugin and MCP automatically on launch).
3. Follow [5-Minute First Agent Team](https://leoninew.github.io/conflua/en/guide/quickstart.html) to run your first workflow, or see [Multi-PC Control](https://leoninew.github.io/conflua/en/multi-device/multi-pc.html) and [Mobile (Android & PWA)](https://leoninew.github.io/conflua/en/multi-device/mobile.html) to connect multiple machines.

### Coordinate a Team with `/lead`

Select a coordinating member in a channel, type `/lead`, and describe your goal and roles:

```text
Use /lead to drive docs/plan/your-task.md with Frontend (codex), Backend (claude), QA (grok), and Reviewer (antigravity). Create channel tasks with prerequisites, start the team, and report each member's status and scope.
```

See [Orchestrating with `/lead` & `/flow`](https://leoninew.github.io/conflua/en/collaboration/skills-workflows.html) for details (the plugin also bundles `/check` for quality gates and `/commit` for staged-diff commits).

## Local Development

Requires Python 3.12+ (uv), Node.js (see `.node-version`, pnpm pinned per workspace), Rust 1.90+ (with `rustfmt` and `clippy`, for the `desktop/` Tauri 2 shell and `make check` / `make test`), and GNU Make / Bash. Optional: Go 1.24+ for `gate/`, JDK 21 + Android SDK 37 for `mobile/` (see [`mobile/README.md`](mobile/README.md)).

```bash
make deps               # Install locked backend, Web, and help-site dependencies
make web                # Start Vite dev server (http://localhost:9080)
make webapi             # Start Rust conflua-server (http://127.0.0.1:9081, SQLite default)
make desktop            # Build Web assets and launch desktop app from source (Tauri 2)
make doc                # Preview the bilingual help site (http://127.0.0.1:9083/conflua/)
make check              # Run Python, Web, and Rust type, lint, and format checks
make test               # Run backend, Web, and Rust unit tests
```

### Packaging & Distribution

```bash
make desktop-build      # Build desktop app (Windows / macOS, Rust sidecar default; pass sidecar=python to fall back)
make gate-build         # Build the Go Gate proxy binary
make android-build      # Build the Android APK
```

Desktop bundles and headless container images (`Dockerfile` / `Dockerfile.cn`) default to the Rust backend (`conflua-cli` sidecar / `conflua-server`) while preserving the `_internal/resources/` layout for seamless in-place upgrades from legacy desktop builds; pass `sidecar=python` (`CONFLUA_DESKTOP_SIDECAR=python`) to fall back to the Python sidecar. Run `make help` or see [`docs/guide/releases.md`](docs/guide/releases.md) and [CONTRIBUTING.md](CONTRIBUTING.md) for packaging, signing, and contribution details.

## Docs & License

- **Help Site**: [English](https://leoninew.github.io/conflua/en/) · [简体中文](https://leoninew.github.io/conflua/)
- **Changelog**: [RELEASE.en.md](RELEASE.en.md) · [RELEASE.md](RELEASE.md)
- **License**: [Apache License 2.0](LICENSE).
