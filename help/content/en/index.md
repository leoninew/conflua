# Overview & Architecture

Conflua brings **Codex, Antigravity, Grok Build, and Claude Code** running on one or more computers into a single workspace.

Each PC keeps its own repositories, tools, and agent sessions locally. You organize work into Projects and Channels, split tasks and watch live terminals like leading an engineering team, and switch across machines from another desktop, an Android phone, or a mobile browser whenever you need.

## Why Use Conflua

- **Run different agents in one channel**: Put planning, coding, testing, and code review on the models that do each best. Mention members or groups directly instead of copy-pasting across separate terminals.
- **Control multiple PCs from one screen**: Run Conflua on your office desktop, home PC, or MacBook while keeping every repo on its own machine. Switch across them over local Wi-Fi or a public relay from any desktop or phone.
- **Work from desktop, mobile, or scripts**: Includes Windows / macOS desktop apps, a native Android app (instant local device hub + voice read-aloud), an installable mobile Web / PWA client, plus CLI and MCP tools.

## Architecture

![Conflua Architecture](../illustrations/conflua-architecture-en.png)

### Three Clear Boundaries

- **Your code and history stay on each host PC**: Repositories, agent processes, and databases run locally. The public relay (Go Gate) only forwards connections and keeps browser sessions isolated—it never stores your code, chat history, or device private keys.
- **Four runtimes under one roof**: Codex connects through its shared daemon; Antigravity, Grok Build, and Claude Code run as local managed sessions. Agents read context, publish updates, and manage tasks via Conflua MCP or CLI.
- **SQLite by default, PostgreSQL when needed**: Desktop builds work out of the box with SQLite and automatic upgrades; set `CONFLUA_DATABASE__URL` in `~/.conflua/.env` if you want PostgreSQL.

## Shortest Paths

- **Install and run your first team**: [Download & Install](./getting-started/install.md) → [Prepare Agents & Plugin Sync](./getting-started/agents.md) → [5-Minute First Agent Team](./guide/quickstart.md).
- **Learn core concepts**: [Core Concepts & Terminology](./overview/concepts.md).
- **Connect multiple PCs or mobile**: [Multi-PC Interconnection & Control](./multi-device/multi-pc.md) and [Mobile (Android App & PWA)](./multi-device/mobile.md).
- **Automate or troubleshoot**: [CLI Reference](./reference/cli.md), [MCP Tools & Plugin Layout](./reference/mcp.md), and [Troubleshooting](./reference/troubleshooting.md).
