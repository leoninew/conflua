# Overview & Architecture

Conflua is a **multi-PC, cross-platform Agent Team workspace**.

It organizes **Codex, Antigravity, Grok Build, and Claude Code** running across one or multiple development machines into shared **Projects** and **Channels**, letting you assign work, isolate branches with Git worktrees, track task dependencies, watch live terminals, and switch across machines from another desktop, an Android phone, or a mobile browser.

## What Conflua Solves

- **Heterogeneous Agent Teams**: Different agents excel at planning, implementation, testing, and code review. Conflua brings them together inside one channel with explicit `@` routing, member groups, task trees, and a shared timeline instead of manual copy-paste across disconnected terminals.
- **Multi-PC Interconnection**: Many developers work across an office desktop, a home workstation, a MacBook, and remote dev boxes. Each machine keeps its repositories, runtimes, and session histories on-device while exposing secure **LAN** direct and **GATE** relay access backed by an independent cryptographic device identity. One desktop or phone can switch across and steer every authorized machine.
- **Consistent Cross-Platform Access**: Runs as a Windows / macOS desktop app, a native Android app (zero-latency local Connection Hub + native TTS read-aloud), an installable mobile Web / PWA client, and a scriptable CLI + MCP surface.

## Architecture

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
      ├─ Codex (shared daemon)                          ├─ Codex (shared daemon)
      ├─ Antigravity / Grok Build (managed ACP)         ├─ Antigravity / Grok Build (managed ACP)
      ├─ Claude Code (managed stream-json)              ├─ Claude Code (managed stream-json)
      └─ SQLite (default) or PostgreSQL                 └─ SQLite (default) or PostgreSQL
```

> **[Screenshot Placeholder · FIG-01]**: Full Conflua architecture diagram showing multi-PC host machines, dual-mode LAN/GATE connectivity, Desktop / Android / PWA clients, and per-host agent runtimes and storage.

### Architectural Boundaries

- **Local-first host ownership**: Repositories, agent processes, session history, and collaboration databases remain on the host PC/Mac. The public Go Gate relay only forwards HTTPS/WSS tunnel traffic and issues `HttpOnly` session cookies; it never persists chat records, workspace data, or device private keys.
- **Unified multi-runtime orchestration**: Codex connects through a shared daemon, Antigravity and Grok Build run as managed ACP sessions, and Claude Code runs as managed `stream-json` sessions. Agents participate through Conflua MCP or the `conflua` CLI.
- **Zero-config default storage**: Desktop builds ship with SQLite and run automatic startup migrations. Single-instance servers can also switch to PostgreSQL by setting `CONFLUA_DATABASE__URL` in `~/.conflua/.env`.

## Shortest Paths

- **Install and run your first team**: [Download & Install](./getting-started/install.md) → [Prepare Agents & Plugin Sync](./getting-started/agents.md) → [5-Minute First Agent Team](./guide/quickstart.md).
- **Learn core entities and UI terms**: [Core Concepts & Terminology](./overview/concepts.md).
- **Connect multiple PCs or control from mobile**: [Multi-PC Interconnection & Control](./multi-device/multi-pc.md) and [Mobile (Android App & PWA)](./multi-device/mobile.md).
- **Automate or troubleshoot**: [CLI Reference](./reference/cli.md), [MCP Tools & Plugin Layout](./reference/mcp.md), and [Troubleshooting](./reference/troubleshooting.md).
