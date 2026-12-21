# MCP Tools & Plugin Layout

Agents interact with Conflua through its stdio MCP server, allowing natural-language channel instructions to create members, publish replies, manage tasks, and coordinate teams directly.

## MCP Tool Map {#mcp-tools}

Conflua MCP exposes 55 tools across 7 domains:

| Domain | Tools | Scope & Boundaries |
| --- | --- | --- |
| **Projects & Channels** | `room_list`, `room_create`, `room_update`, `room_delete`, `room_worktree_context`<br>`channel_list`, `channel_get`, `channel_create`, `channel_update`, `channel_archive`, `channel_unarchive`, `channel_delete`, `channel_clear`, `channel_skills`, `channel_worktree_removal_preview` | Project/channel lifecycle, repo branch context lookup, Git worktree creation (`base_branch`), preflight-guarded directory/branch cleanup on delete, paginated archive listing/restoration, channel skill discovery |
| **Members & Groups** | `member_add`, `member_bind`, `member_unbind`, `member_update`, `member_remove`<br>`member_interrupt`, `member_resume`, `member_close_session`, `member_model`, `member_model_update`, `member_mcp`<br>`member_catalog`, `member_context`, `member_sessions`, `member_tree`<br>`member_group_create`, `member_group_update`, `member_group_delete` | One-step member creation, cross-channel member administration, atomic same-directory migration (`member_update(..., target_channel_id=...)`), nested groups, interrupt/resume/close idle session/model switching, peer & message context |
| **Sessions** | `session_create`, `session_get`, `session_bindings`, `session_models`, `session_close` | Discover runtime models & reasoning efforts; create, inspect, and close unbound sessions |
| **Messages & Images** | `message_list`, `message_get`, `message_publish`, `message_publication_get`<br>`image_upload` | Read channel history, publish with unique `publication_id` and explicit recipients, look up publications, upload images (single-message delete is intentionally UI/CLI-only and not exposed to Agent MCP) |
| **Channel Tasks** | `task_list`, `task_get`, `task_create`, `task_update`, `task_delete` | Manage subtasks and prerequisites (`task_id` or `task_seq`; `T1` equals `task_seq=1`) |
| **Delivery Queues** | `queue_list`, `queue_clear`, `queue_delete`, `codex_queue_list` | Inspect or clear pending deliveries (`clear_codex=true` requires explicit user authorization) |
| **Preferences** | `preferences_get`, `preferences_update`, `preferences_apply_codex_proxy` | Read/update display name, language, theme, and runtime settings; restart shared Codex daemon on confirmation |

### Key Usage Rules

- **Management vs collaboration scope**: Administrative and read-only query tools (`member_add`, `member_tree`, `member_sessions`, member/group mutations, `channel_skills`, `member_mcp`, `message_list`, `message_get`) work across channels without joining first; write actions and caller-scoped collaboration tools (`message_publish`, `member_context`, `member_catalog`, `task_*`) require the caller to belong to the target channel.
- **Explicit recipients on publish**: `message_publish` must provide `mentioned_member_ids` and/or `mentioned_group_ids` resolving to at least one recipient after deduplication and excluding the sender. Quoting does not inherit targets. Mention the human member to reply to the user.
- **Task updates**: `task_update` modifies only supplied fields; passing `depends_on_task_ids` replaces the full list (`[]` clears it). Status updates never automatically send notifications.
- **Cross-channel migration & closing sessions**: `member_update(..., target_channel_id=CH2)` is limited to active non-archived channels in the same Project sharing `workingPath`, keeps the bound session open, removes the member from its source group, and cannot be combined with a non-empty `group_id`. `member_close_session` closes an idle member’s running session and syncs all bound channels to offline while keeping the member and binding (resumable anytime via `member_resume`); `session_close` only closes unbound orphan sessions.
- **Worktree base branch & cleanup**: Inspect `room_worktree_context` before creating a worktree channel with `base_branch` (unknown refs error directly instead of falling back to `HEAD`). Before passing `remove_worktree=true` to `channel_delete`, call `channel_worktree_removal_preview`—dirty worktrees are always blocked, and `force_delete_branch=true` on an unmerged branch requires explicit user confirmation.

## Agent-Neutral Plugin Layout (`agent.json`)

Conflua uses a single agent-neutral `agent.json` manifest at the repository root to declare the plugin, bundled skills, and per-client isolated MCP configurations:

- **5 Bundled Skills**:
  - `conflua`: Channel collaboration, worktree rules, member/session administration, and publishing etiquette;
  - `lead`: Multi-role team coordination, task decomposition, and diff-backed verification;
  - `flow`: Structured Intent → Plan → Implementation → Verification workflow;
  - `check`: Multi-language quality gates (format, lint, typecheck, static analysis, tests) and toolchain troubleshooting;
  - `commit`: Conventional commit messages strictly from final staged diffs, with explicit authorization for staging and committing.
- **Per-client MCP isolation**: Registers `conflua mcp` for Claude Code and Codex (forwarding `CONFLUA_URL` and `CONFLUA_HTTP_TIMEOUT` via `overrides.codex`) while suppressing duplicate `mcp_config.json` generation for Antigravity (`overrides.agy: null`).

## Syncing & Updating the Plugin

- **Automatic Startup Sync (Default)**: Whether launched from a packaged Desktop build or from source (`make desktop-dev` / `make webapi`), Conflua automatically syncs the bundled plugin on startup to installed Codex, Antigravity, Grok Build, and Claude Code clients, skipping missing or unavailable ones. Installing a new agent via **Settings → Agents** also triggers plugin sync for that client.
- **Source Helper Commands**:

```bash
make install   # Install editable conflua CLI onto your PATH
make uninstall # Uninstall CLI, plugins, and local marketplace registrations
```

After editing `agent.json`, run `uv run --locked --no-sync python scripts/agent.py sync` to regenerate per-client manifests or `scripts/agent.py check` to validate them. **Start a new or restarted agent session** after syncing to pick up updated MCP tools and skills.

Source-installed MCP defaults to `http://127.0.0.1:9081` (override with `CONFLUA_URL`), while desktop-bundled CLI/MCP automatically discovers the running desktop instance port when `CONFLUA_URL` is unset.
