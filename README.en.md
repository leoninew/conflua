# Conflua

[简体中文](README.md) | English

[![Desktop](https://github.com/leoninew/conflua/actions/workflows/build-desktop.yml/badge.svg)](https://github.com/leoninew/conflua/actions/workflows/build-desktop.yml)
[![Android](https://github.com/leoninew/conflua/actions/workflows/build-android.yml/badge.svg)](https://github.com/leoninew/conflua/actions/workflows/build-android.yml)

**A multi-PC, cross-platform Agent Team workspace.**

Conflua organizes **Codex, Antigravity, Grok Build, and Claude Code** running across one or multiple development machines into a coordinated team whose work is assignable, observable, and reachable from anywhere. Each PC or Mac keeps its own code, local runtimes, and session history on-device, while you switch across machines and steer collaboration from the desktop app, Android app, mobile Web / PWA, CLI, or MCP.

```text
  [Windows / macOS Desktop]   [Android App (Local Hub)]   [Mobile Web / PWA]
             \                          |                         /
              +------ LAN Direct (http://) / GATE Relay (https://) ------+
                                        |
               +------------------------+------------------------+
               |                                                 |
      [Host PC A · Conflua]                             [Host PC B · Conflua]
      ├─ Device Identity (~/.conflua/device.json)       ├─ Device Identity (~/.conflua/device.json)
      ├─ Projects / Channels / Git Worktrees            ├─ Projects / Channels / Git Worktrees
      ├─ Task Tree & DAG / Delivery Queue               ├─ Task Tree & DAG / Delivery Queue
      ├─ Codex / Antigravity / Grok / Claude            ├─ Codex / Antigravity / Grok / Claude
      └─ SQLite / PostgreSQL                            └─ SQLite / PostgreSQL
```

> **[Screenshot Placeholder · FIG-01]**: Full Conflua architecture diagram showing multi-PC interconnection, dual-mode LAN direct & Go Gate relay transport, Desktop / Android / PWA clients, and per-host local agent runtimes + storage.

## Core Capabilities

- **Heterogeneous Agent Team**: Coordinate Codex, Antigravity, Grok Build, and Claude Code members inside shared Projects and Channels with optional Git worktree isolation (`<repo>-<slug>`), nested member groups, atomic same-directory cross-channel member migration, live terminal inspection and turn interruption, image lightbox, and channel task trees with a read-only dependency graph (DAG).
- **Multi-PC Interconnection & Device Trust**: Every PC/Mac holds an independent persistent device identity (`~/.conflua/device.json`, ECDSA P-256) so code and sessions stay local. Control multiple remote machines from one desktop app (including remote host directory browsing while keeping your local appearance and language). Conflua selects LAN direct or GATE relay automatically, silently re-authenticates across LAN ↔ GATE on PC and Android after a single 6-digit pairing, and supports unified per-device authorization revocation.
- **Cross-Platform Access**: Runs on Windows x64, macOS (Apple Silicon & Intel), Android (native shell with zero-latency local Connection Hub, Keystore identity, native TTS auto read-aloud, and smooth transitions), and installable mobile Web / PWA. Desktop and Android include SHA-256 verified in-app updates via GitHub Releases.
- **CLI, MCP & Built-in Skills**: Agents collaborate through standard MCP tools or the `conflua` CLI with bundled `conflua`, `/lead` (team orchestration), and `/specflow` (intent/plan/verify) skills. The desktop app syncs plugins automatically on startup, backed by the agent-neutral `agent.json` manifest layout.

## Download & Quick Start

Download platform packages (with `.sha256` checksums) from [GitHub Releases](https://github.com/leoninew/conflua/releases/latest):

| Client | Package | Notes |
| --- | --- | --- |
| Windows x64 | `conflua-<version>-windows-x64.zip` | Extract and run `conflua.exe` (requires WebView2 Runtime) |
| macOS (Apple Silicon / Intel) | `conflua-<version>-macos-arm64.zip` / `macos-amd64.zip` | Extract and open `Conflua.app` |
| Android | `conflua-<version>-android.apk` | Native app connecting to multiple PCs over LAN or GATE |
| Mobile Web / PWA | Served by host PC or Gate | Open in mobile browser and add to Home Screen |

Fastest paths to get started:

1. **Run your first Agent Team**: Install and sign in to your agent CLIs (Codex, Antigravity, Grok Build, or Claude Code), launch Conflua Desktop (which syncs the plugin automatically), and follow the [5-Minute First Agent Team](https://leoninew.github.io/conflua/en/guide/quickstart.html) guide.
2. **Connect multiple PCs and mobile devices**: Copy the LAN or GATE address from **Settings → Connection** on a host PC, paste it into another PC’s device switcher or the Android app, and approve the 6-digit pairing code. See [Multi-PC Interconnection](https://leoninew.github.io/conflua/en/multi-device/multi-pc.html) and [Mobile (Android & PWA)](https://leoninew.github.io/conflua/en/multi-device/mobile.html).

### Orchestrating a Team with `/lead`

Select a coordinating member in a channel, trigger `/lead`, and specify the plan and roles:

```text
Use the /lead skill to drive docs/plan/your-task.md. Set up and launch these team members: Frontend A (codex, model <model>), Backend (claude, model <model>), QA (grok, model <model>), and Reviewer (antigravity, model <model>). Create channel tasks with prerequisites, then report each member's status and scope.
```

See [Orchestrating Teams with `/lead` & `/specflow`](https://leoninew.github.io/conflua/en/collaboration/skills-workflows.html) for full details.

> **[Screenshot Placeholder · FIG-02]**: Desktop workbench overview showing the header device and project switcher, channel tree and member groups, `/lead` collaboration timeline, and the right-hand details/task view.

## Local Development & Building

### Prerequisites

- Python 3.12+ and [uv](https://docs.astral.sh/uv/)
- Node.js (version in `.node-version`) and Corepack (pnpm version pinned in each workspace `package.json`)
- GNU Make and Bash (Git Bash works on Windows)
- Go 1.24+ (optional, for building or testing `gate/`)
- JDK 21 and Android SDK 37 (optional, for building `mobile/` APKs; see [`mobile/README.md`](mobile/README.md))
- Authenticated agent CLIs (`codex`, `agy`, `grok`, `claude`)

### Common Commands

```bash
make deps         # Install locked backend, Web, and help-site dependencies
make web          # Start Vite dev server (http://localhost:9080)
make webapi       # Start FastAPI server (http://127.0.0.1:9081)
make desktop      # Build Web assets and launch the local desktop shell
make doc          # Preview the bilingual help site (http://127.0.0.1:9083/conflua/)
make migrate      # Run database schema migrations (SQLite default; PostgreSQL in .env.example)
```

> The backend defaults to SQLite with automatic startup migrations and disables auto-reload by default (`CONFLUA_SERVER__RELOAD=true` or `--reload` enables it). In headless Web server mode (`conflua serve`), set `CONFLUA_REMOTE_ACCESS__VISIBLE=true` to expose remote-access cards in Settings.

### Packaging, Gate, Android & Plugin Distribution

```bash
make binary           # Build native desktop app & ZIP for current platform
make gate-build       # Build the standalone Go Gate binary into build/
make android-build    # Build Android APK (variant=debug|release)
make install          # Install CLI and sync the plugin via agent.json to installed clients
make skill            # Refresh only skills and files in installed plugin packages
```

### Verification & Tests

```bash
make check            # Type-check, lint, and format checks (pass fix=1 to auto-fix)
make test             # Backend, agent sync script, and Web unit tests
make gate-test        # Go Gate race tests and go vet
make android-test     # Android unit tests
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for commit and contribution guidelines.

## Documentation & Releases

- **Help Site**: [English](https://leoninew.github.io/conflua/en/) · [简体中文](https://leoninew.github.io/conflua/)
- **Changelog**: [RELEASE.en.md](RELEASE.en.md) · [RELEASE.md](RELEASE.md)
- **Guides**: [Release Guide](docs/guide/releases.md) · [Android Shell README](mobile/README.md) · [Database Migrations](migrations/README.md)

## License

- Conflua is licensed under the Apache License 2.0. See [LICENSE](LICENSE).
- The bundled SpecFlow skill is licensed under the MIT License. See [plugins/conflua/skills/specflow/LICENSE](plugins/conflua/skills/specflow/LICENSE).
