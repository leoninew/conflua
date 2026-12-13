# Core Concepts & Terminology

Conflua spans two layers: **multi-device connectivity** across PCs and mobile clients, and **in-channel Agent Team collaboration**. Understanding these terms keeps your mental model consistent across Desktop, Android, Web, CLI, and MCP.

## Connectivity Layer

| Term | Identifier | Meaning & Boundary |
| --- | --- | --- |
| **Device** | Device | A concrete PC/Mac running Conflua (remote target) or an external client connecting to it. Split into **Connected Devices** (remote PCs you connect to) and **Authorized Devices** (external clients approved on a host PC). Every PC holds a standalone identity at `~/.conflua/device.json`. |
| **LAN** | `http://` | Direct local-network access to a host PC’s listener (default port `9082`) for lowest latency on trusted Wi-Fi/LAN without an external relay. |
| **GATE** | Gateway (`https://`) | A relay service (default `https://conflua.preflite.cn`, or self-hosted) that host PCs dial outbound over WebSocket (`wss://`). Requires no open firewall ports and stores no project data or client private keys. |
| **Local Settings vs Client Settings** | Local / Client Settings | On Desktop, **Settings** always edits the **local host** (even while controlling a remote PC). On Mobile (Android / Mobile Web), settings are strictly **client-local** (theme, language, auto read aloud, default device label, updates) and never overwrite the controlled PC. |

## Agent Team Layer

| Term | Code / API Term | Meaning & Boundary |
| --- | --- | --- |
| **Project** | `Room` (`roomId`, `workspacePath`) | A collaboration space bound to a host working directory. Displayed as “Project” in the UI to stay distinct from the in-channel Chat / Tasks tabs; CLI, MCP, and API keep `room` identifiers. |
| **Channel** | `Channel` | An isolated collaboration scope inside a Project with its own members, timeline, tasks, and delivery queue. Every Project has a non-archivable default channel. Standard channels share the Project directory; **Git Worktree channels** create a sibling directory `<repo>-<slug>` for parallel code changes. Non-default channels can be archived read-only. |
| **Member** | `Member` | An addressable participant in a channel: either the fixed human member or an Agent member. The UI displays your custom display name (default “You”), while the protocol/MCP canonical name remains `用户`. |
| **Member Group** | `MemberGroup` | Nested groups inside a channel (e.g., Frontend, QA, Review). Targeting a group expands all descendant groups, deduplicates recipients, and excludes the sender. |
| **Session** | `Session` | The underlying runtime conversation context bound to an Agent member. One session can be bound to multiple channels sharing the same working directory, but only to one active member per channel. |
| **Message & Delivery** | `Message` / `Delivery` | Every message must explicitly target members or groups. Only Agent recipients generate deliveries and enter the queue. **`queued` and `received` only confirm input delivery—never task completion.** Wait for the agent to publish a reply message in the channel. |
| **Tasks & DAG** | `Task` | Channel-scoped work items tracking assignee, status (`todo`, `in_progress`, `blocked`, `done`, `cancelled`), subtasks, prerequisites, and source message links (`#12`), viewable as a tree list or read-only dependency graph (DAG). |
| **Plugin & Skills** | `agent.json` / Skills | Distributed to installed agent clients to register Conflua MCP tools and collaboration skills (`conflua`, `/lead`, `/specflow`). Type `/` in the composer to attach a skill. |

## Key Boundaries

- **Adding a member does not require creating a new session**: You can either launch a new session or bind an existing session in the same working directory—or migrate an active member between same-directory channels while keeping its live session intact.
- **Removing a saved device does not revoke host authorization**: Removing a device entry on your phone or controlling PC only deletes local connection state and cache. To revoke access completely, click **Revoke** in the target PC’s **Settings → Connection → Authorization**.
