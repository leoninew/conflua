# Conflua

[简体中文](README.md) | English

[![Desktop](https://github.com/leoninew/conflua/actions/workflows/build-desktop.yml/badge.svg)](https://github.com/leoninew/conflua/actions/workflows/build-desktop.yml)
[![Android](https://github.com/leoninew/conflua/actions/workflows/build-android.yml/badge.svg)](https://github.com/leoninew/conflua/actions/workflows/build-android.yml)

Conflua brings **Codex, Antigravity, Grok Build, and Claude Code** running on one or more computers into a shared workspace. Each PC keeps its own repositories and sessions locally, while you switch across machines from Windows, macOS, Android, or a mobile browser to assign work, watch live terminals, and steer progress.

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

1. Download the Windows / macOS desktop package or Android APK from [GitHub Releases](https://github.com/leoninew/conflua/releases/latest).
2. Install and sign in to the agent CLIs you want to use (Conflua Desktop syncs its plugin and MCP automatically on launch).
3. Follow [5-Minute First Agent Team](https://leoninew.github.io/conflua/en/guide/quickstart.html) to run your first workflow, or see [Multi-PC Control](https://leoninew.github.io/conflua/en/multi-device/multi-pc.html) and [Mobile (Android & PWA)](https://leoninew.github.io/conflua/en/multi-device/mobile.html) to connect multiple machines.

### Coordinate a Team with `/lead`

Select a coordinating member in a channel, type `/lead`, and describe your goal and roles:

```text
Use /lead to drive docs/plan/your-task.md with Frontend (codex), Backend (claude), QA (grok), and Reviewer (antigravity). Create channel tasks with prerequisites, start the team, and report each member's status and scope.
```

See [Orchestrating with `/lead` & `/specflow`](https://leoninew.github.io/conflua/en/collaboration/skills-workflows.html) for details.

## Local Development

Requires Python 3.12+ (uv), Node.js (see `.node-version`, pnpm pinned per workspace), and GNU Make / Bash. Optional: Go 1.24+ for `gate/`, JDK 21 + Android SDK 37 for `mobile/` (see [`mobile/README.md`](mobile/README.md)).

```bash
make deps         # Install locked backend, Web, and help-site dependencies
make web          # Start Vite dev server (http://localhost:9080)
make webapi       # Start FastAPI server (http://127.0.0.1:9081, SQLite default)
make desktop-dev  # Build Web assets and launch the desktop app from source
make doc          # Preview the bilingual help site (http://127.0.0.1:9083/conflua/)
make check        # Run type, lint, and format checks
make test         # Run backend and Web unit tests
```

Packaging & CLI: `make desktop-build` (desktop ZIP), `make desktop-smoke` (desktop CLI/MCP smoke check), `make desktop-restart` (local rebuild and restart), `make gate-build` (Go Gate), `make android-build` (Android APK), `make install` (install editable `conflua` CLI; the bundled plugin syncs automatically on desktop and server startup), and `make uninstall` (uninstall CLI, plugins, and marketplace registrations). See [CONTRIBUTING.md](CONTRIBUTING.md) before opening PRs.

## Docs & License

- **Help Site**: [English](https://leoninew.github.io/conflua/en/) · [简体中文](https://leoninew.github.io/conflua/)
- **Changelog**: [RELEASE.en.md](RELEASE.en.md) · [RELEASE.md](RELEASE.md)
- **License**: Conflua is licensed under [Apache License 2.0](LICENSE); the bundled SpecFlow skill is under the [MIT License](plugins/conflua/skills/specflow/LICENSE).
