# Prepare Agents & Plugin Sync

Conflua does not host models directly; it orchestrates the agent CLIs installed and authenticated on your host PC. Install and sign in to at least one supported runtime to start collaborating.

## Supported Agent Runtimes

| Runtime | Command | Integration Mode | Authentication Check |
| --- | --- | --- | --- |
| **Codex** | `codex` | Shared daemon (`codex app-server proxy`) | `codex login` / `codex login status` |
| **Antigravity** | `agy` | Managed ACP session | `agy --version`, run `agy` to sign in |
| **Grok Build** | `grok` | Managed ACP session | `grok login` |
| **Claude Code** | `claude` | Managed `stream-json` session | Sign in via `claude` / `claude auth status` |

### Runtime Setup Notes

- **Codex**: Install via the [Codex CLI guide](https://developers.openai.com/codex/cli/) and sign in. Conflua connects through the shared Codex daemon; if you also use ORCA, disable “Use an isolated server per Codex terminal” so Conflua can see and share daemon sessions.
- **Antigravity**: Install `agy` via the [Antigravity CLI guide](https://antigravity.google/docs/getting-started?tab=cli) and complete first-time sign-in. Conflua manages ACP sessions per channel directory and caches model catalogs and session summaries.
- **Grok Build**: Install via the [Grok Build docs](https://docs.x.ai/build/overview) and run `grok login`. While a turn is running, new messages wait in Conflua and resume by original session ID after closure.
- **Claude Code**: Install via the [Claude Code docs](https://docs.anthropic.com/en/docs/claude-code/overview) and authenticate. Messages queue across turns and offline sessions resume by original ID.

## Automatic Desktop Plugin Sync

Each time Conflua Desktop launches, it checks installed Codex, Antigravity, Grok Build, and Claude Code clients in the background and syncs the Conflua collaboration plugin (skipping clients not installed on the machine):

- **MCP Server**: Gives agents tools to inspect channels, publish messages, manage members, update channel tasks, and upload images.
- **Built-in Skills**: Ships `conflua` (channel collaboration rules), `lead` (multi-role team orchestration), and `specflow` (intent/plan/implement/verify workflows).
- **Activation**: Newly created or restarted agent sessions load the updated plugin automatically.

> The repository declares the plugin once in the agent-neutral `agent.json` manifest. From source, run `make install` to install the CLI and sync plugins, or `make skill` to refresh only plugin files. See [MCP Tools & Plugin Layout](../reference/mcp.md).

## Executable Paths, Permissions, Models & Proxies

Open **Settings → Agents** on the desktop app to configure each runtime independently:

- **Executable Path**: Auto-discovered from `PATH` (macOS desktop also hydrates your login shell environment and adds user-local ACP fallbacks). Set an explicit absolute path and restart desktop if a CLI lives elsewhere.
- **Permission Policy**: Sets the default approval/filesystem mode for newly created sessions (e.g., Codex sessions created by Conflua default to full filesystem access without per-command approval prompts).
- **Allowed Models**: Optional allowlist for the session creation dialog; leaving it empty shows all models returned by the runtime.
- **Per-Runtime `HTTPS_PROXY`**: Accepts `http://` or `https://` URLs; clear to inherit the server process environment. Antigravity, Grok Build, and Claude Code apply changes on next session launch; for Codex, click **Restart and Apply** to restart the shared daemon (which may interrupt running Codex turns).

> **[Screenshot Placeholder · FIG-12]**: Desktop **Settings → Agents** screen showing runtime configuration cards, native executable picker, model allowlist toggles, and `HTTPS_PROXY` settings.
