# Prepare Agents & Plugin Sync

Conflua coordinates the agent CLIs already installed and signed in on your computer. Set up any one or more of them to begin—even without Node.js or npm preinstalled, you can view OS-matched official native install commands and run a confirmed one-click install directly in **Settings → Agents** on Desktop.

## Install & Sign In

| Agent | Command | Check readiness |
| --- | --- | --- |
| **Codex** | `codex` | Sign in with `codex login`, verify with `codex login status` ([Install guide](https://developers.openai.com/codex/cli/)) |
| **Antigravity** | `agy` | Check `agy --version`, then run `agy` to sign in ([Install guide](https://antigravity.google/docs/getting-started?tab=cli)) |
| **Grok Build** | `grok` | Sign in with `grok login` ([Install guide](https://docs.x.ai/build/overview)) |
| **Claude Code** | `claude` | Sign in via `claude`, verify with `claude auth status` ([Install guide](https://docs.anthropic.com/en/docs/claude-code/overview)) |

- **If you also use ORCA with Codex**: Turn off “Use an isolated server per Codex terminal” so Conflua can see sessions running in the shared daemon.
- **Queuing & resuming**: If a member is busy, new messages wait in Conflua until the current turn finishes. If a member goes offline, click **Resume** to reconnect its original session.

## Plugins Sync Automatically

Every time Conflua starts—whether from a packaged Desktop build or from source (`make desktop` / `make webapi`)—it automatically syncs the bundled Conflua plugin (MCP tools plus the `conflua`, `/lead`, and `/specflow` skills) to whichever supported clients are installed on your machine, skipping any that aren’t.

- **Newly started sessions** pick up the synced plugin automatically.
- From a source checkout, run `make install` if you want the editable `conflua` CLI on your `PATH`, or `make skill` to overwrite skill files in already-installed plugin packages.

## Paths, Models & Proxies

Open **Settings → Agents** on Desktop to configure each runtime individually:

- **Install Detection & One-Click Install**: Each agent card detects whether the CLI is available and shows its version and resolved path. When missing, the card expands OS-specific official native install commands (no Node.js / npm required) that you can copy or run locally after explicit confirmation—automatically inheriting any saved `HTTPS_PROXY`, refreshing detection and plugin sync on completion, and offering an **Open terminal to sign in** shortcut.
- **Executable Path**: Resolved automatically from `PATH` and official default install locations. If a custom path is invalid while a default install exists, you can apply the detected path in one click or browse manually.
- **Permission Policy**: Sets the default approval mode for newly created sessions (for example, Codex sessions created by Conflua allow direct workspace file access without per-step prompts).
- **Allowed Models**: Optional filter for the Add Member model list; leave unchecked to show every model the runtime offers.
- **Per-Runtime `HTTPS_PROXY`**: Enter an `http://` or `https://` proxy URL, or leave blank to inherit your system environment. Changes take effect on the next session for Antigravity, Grok Build, and Claude Code; for Codex, click **Restart and Apply** (which restarts the shared daemon and may interrupt active Codex turns).

![Desktop Settings → Agents showing CLI path, permission policy, proxy, and model allowlist cards](../../illustrations/desktop-settings-agents-en.png)
