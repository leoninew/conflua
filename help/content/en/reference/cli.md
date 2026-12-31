# CLI Reference

Use the Conflua CLI to manage Projects (named `room` in CLI/API), channels, members, sessions, messages, tasks, and local Git worktrees from the terminal. For agent-callable tools, see [MCP Tools & Plugin Layout](./mcp.md).

## Desktop Binaries {#desktop-entry}

Download the matching package from [GitHub Releases](https://github.com/leoninew/conflua/releases/latest) (Windows offers an NSIS installer and portable `.zip`; macOS uses `.zip` — see [Download & Install](../getting-started/install.md)):

| Platform | Launch Desktop App | CLI Executable |
| --- | --- | --- |
| Windows x64 | Run `conflua.exe` from the install or portable folder (keep `conflua-cli.exe` and `_internal/` alongside it; requires WebView2 Runtime). | `conflua-cli.exe` in the app folder |
| macOS | Choose `macos-arm64` (Apple Silicon) or `macos-amd64` (Intel) and open `Conflua.app`. | `Conflua.app/Contents/Resources/backend/conflua-cli` (use full path) |

> After auto-upgrading from legacy `v0.228.0` / `v0.237.1` PyWebView builds, the Windows CLI changes from `conflua.com` to `conflua-cli.exe`, and the macOS CLI moves from `Contents/MacOS/conflua` to `Contents/Resources/backend/conflua-cli`.

Run `<binary> --help` for full flags; inside a source checkout, use `cargo run --locked -p conflua-cli -- ...` (or run `make install` first to install the local `conflua` binary). Run `conflua --version` to print the installed version.

## Command Tree {#cli-commands}

Explore subcommands by resource and pass `--help` on any command (e.g., `conflua member update --help`):

```text
conflua
├─ room                         # Maps to "Project" in the UI
│  ├─ list          List projects
│  ├─ create        Add a project
│  ├─ update        Update project name or working directory
│  ├─ delete        Delete a project (--close-session by default; pass --no-close-session to keep sessions)
│  └─ worktree-context  Inspect the project's main Git repo status and available base branches
│
├─ channel
│  ├─ list          List channels (--status active|archived|all, --keyword, offset pagination)
│  ├─ create        Add a channel (--worktree / --worktree-name / --base-branch)
│  ├─ get           Get a channel
│  ├─ worktree-preview  Preflight check before removing a worktree directory or branch
│  ├─ update        Update channel name and description
│  ├─ archive       Archive a non-default channel (--close-session by default; --no-close-session keeps sessions)
│  ├─ unarchive     Restore an archived channel (optional --name)
│  ├─ delete        Delete a non-default channel (--close-session/--no-close-session, --remove-worktree, --delete-branch, --force-delete-branch)
│  ├─ snapshot      Read channel snapshot and message page
│  ├─ metadata      Read channel metadata and counts
│  ├─ activity      Read channel activity summary and cursor
│  ├─ events        Fetch incremental channel events
│  ├─ clear         Clear channel messages and dead members
│  └─ skills        List available skills for the channel (--runtime)
│
├─ worktree                     # Offline sibling Git worktree helper (no server required)
│  └─ create        Create sibling <repo>-<name> worktree (--repo / --branch / --base-branch)
│
├─ member
│  ├─ list          List channel members
│  ├─ sessions      List candidate sessions in channel working directory (--runtime)
│  ├─ tree          Read nested member tree
│  ├─ group
│  │  ├─ create    Create a member group (optional parent)
│  │  ├─ update    Rename, move, or promote group to root
│  │  └─ delete    Delete a group (empty only by default; --confirm-contents / --no-close-session)
│  ├─ create        Create an unbound member
│  ├─ update        Rename, move group, or --target-channel-id to migrate within same directory
│  ├─ bind          Bind an existing session (--runtime)
│  ├─ unbind        Unbind an agent session
│  ├─ delete        Delete a member without closing its session
│  ├─ interrupt     Interrupt the member's active turn
│  ├─ resume        Resume a member's bound offline session
│  ├─ close-session Close an idle member's running session while keeping the member and binding
│  ├─ model         Inspect available models, current model, and reasoning effort
│  ├─ model-update  Change model / --reasoning-effort for future turns
│  ├─ mcp           List MCP servers available to a member's session
│  ├─ catalog       Inspect project context and channel peers
│  └─ context       Read visible channel messages
│
├─ session
│  ├─ models        List selectable models and reasoning efforts for a runtime
│  ├─ create        Create a server-side session (--cwd/-m/--runtime/--reasoning-effort)
│  ├─ get           Inspect session state, runtime, model, and reasoning effort
│  ├─ bindings      List active bindings of a session across channels
│  ├─ rename        Rename a Codex session
│  └─ close         Close an unbound session while preserving history
│
├─ preferences
│  ├─ get           Read local preferences and runtime configs
│  ├─ update        Update language, theme, display name, or runtime path/permission/models/proxy
│  └─ apply-codex-proxy  Restart shared Codex daemon to apply proxy changes
│
├─ codex                        # Local shared Codex daemon diagnostics (offline)
│  ├─ models        List local Codex models and reasoning efforts
│  ├─ session
│  │  ├─ list       List unarchived Codex sessions for a directory
│  │  └─ get        Inspect a local Codex session and status source
│  └─ queue
│     └─ list       List pending Codex session queue items
│
├─ agy                          # Local Antigravity CLI/ACP diagnostics (offline)
│  ├─ models        List local Antigravity models and reasoning efforts
│  └─ session
│     ├─ list       List local Antigravity sessions for a directory
│     └─ get        Inspect a local Antigravity session
│
├─ message
│  ├─ list          Fetch message pages
│  ├─ get           Fetch a single message (MESSAGE_ID or --message-seq)
│  ├─ updates       Batch fetch message updates by ID
│  ├─ publish       Publish to explicit members/groups with optional --skill/--mcp-server
│  ├─ publication   Look up a message by publication ID
│  └─ delete        Soft-delete one message (MESSAGE_ID or --message-seq; removes Conflua record and pending deliveries only)
│
├─ task
│  ├─ list          List channel tasks (filter by status, assignee, parent)
│  ├─ get           Inspect a task (TASK_ID or --task-seq)
│  ├─ create        Create a task (assignee, parent, prerequisites, source message)
│  ├─ update        Update a task (TASK_ID or --task-seq)
│  ├─ delete        Delete a task (TASK_ID or --task-seq)
│  └─ clear         Bulk delete tasks by status (defaults to done + cancelled)
│
├─ queue
│  ├─ list          List undelivered messages in Conflua
│  ├─ clear         Clear queue (optional --clear-codex for Codex queue entries)
│  └─ delete        Clear pending deliveries for one message (--message-seq)
│
├─ delivery
│  ├─ list          List historical deliveries for a message (--message-seq)
│  └─ get           Inspect one delivery (--message-seq)
│
├─ image
│  ├─ upload        Upload a local image
│  └─ read          Get image read URL
│
├─ migrate          Run database schema migrations offline (no server required)
└─ mcp              Start the stdio MCP server connected to the same Conflua HTTP API
```

## Common Examples

### Same-Directory Cross-Channel Member Migration

```bash
conflua member update "$MEMBER_ID" \
  --channel-id "$SOURCE_CHANNEL" \
  --target-channel-id "$TARGET_CHANNEL"
```

Works across active non-archived channels sharing the same Project and working directory; preserves the bound session atomically and removes the member from its source group.

### Channel Tasks {#channel-tasks}

Specify the channel with `--channel-id` or `CONFLUA_CHANNEL_ID`. `task get` / `update` / `delete` accept either a full task ID or `--task-seq` (`T1` equals `--task-seq 1`):

```bash
conflua task create --channel-id "$CHANNEL" --title 'Verify release diff' --assignee-member-id "$MEMBER_ID"
conflua task update --channel-id "$CHANNEL" --task-seq 1 --status in_progress
```

Updates only modify provided fields; clear individual fields with `--clear-parent`, `--clear-assignee`, `--clear-description`, `--clear-note`, `--clear-source-message-seq`, or `--clear-dependencies`. Repeating `--depends-on <TASK_ID>` replaces the entire prerequisite list.

### Archived Channels, Worktree Base Branches & Offline Helpers

```bash
conflua room worktree-context "$ROOM_ID"
conflua channel create "$ROOM_ID" --name 'AI MCP' --worktree --worktree-name ai-mcp --base-branch develop
conflua channel worktree-preview "$CHANNEL_ID"
conflua channel delete "$CHANNEL_ID" --remove-worktree --delete-branch
conflua channel list "$ROOM_ID" --status archived
conflua channel unarchive "$CHANNEL_ID" --name 'Renamed Channel'
conflua message delete --channel-id "$CHANNEL" --message-seq 12
conflua worktree create ai-mcp --repo . --branch conflua/ai-mcp --base-branch develop
conflua migrate
```

`channel list` returns paginated response bodies with offset pagination (no `X-Conflua-Total-Count` header). Before passing `--remove-worktree` to `channel delete`, run `channel worktree-preview` to inspect dirty-state and merge checks (dirty worktrees are always blocked, and unmerged branches require explicit `--force-delete-branch`). Both `worktree create` and `migrate` run offline without a running Conflua server.

## Global Options

Place global options before the command path (`-o json` may also appear at the end, and `--channel-id` is accepted after channel subcommands):

| Option | Purpose & Default |
| --- | --- |
| `--version` | Print installed Conflua version and exit. |
| `--channel-id ID` | Target channel ID (required even for default channels); env `CONFLUA_CHANNEL_ID`. |
| `--session-id UUID` | Caller session ID; falls back to `CONFLUA_SESSION_ID`, `CODEX_THREAD_ID`, `ANTIGRAVITY_CONVERSATION_ID`. |
| `--base-url URL` | Server URL (env `CONFLUA_URL`); desktop CLI auto-discovers a running desktop instance, falling back to `http://127.0.0.1:9081`. |
| `--timeout SECONDS` | Override per-request HTTP timeout (default tiered 15s / 60s / 120s); env `CONFLUA_HTTP_TIMEOUT`. |
| `-o, --output text\|json` | Default human-readable `text`; pass `-o json` for `{requestId, data\|error}`. |
| `-h, --help` | Show command help. |

Pass `--runtime` (`codex`, `antigravity`, `grok`, or `claude`) on session commands; `session create --cwd` expects an absolute host path (from `channel list` `workingPath`).
