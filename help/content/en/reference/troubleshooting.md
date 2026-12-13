# Troubleshooting

Before debugging, locate your local files: `~/.conflua/.env` (config), `~/.conflua/logs/conflua.log` (logs), `~/.conflua/data/` (databases), and `~/.conflua/device.json` (device identity). Strip personal paths, messages, and secrets before sharing logs.

## 1. Launch, Ports & macOS / Windows Environment

### App Fails to Start or Window Does Not Open

- **Windows**: Confirm Microsoft Edge WebView2 Runtime is installed and `conflua.exe` remains next to its `_internal/` folder.
- **macOS**: Packaged builds use ad-hoc signing; if blocked on first launch, open **System Settings → Privacy & Security → Open Anyway**.
- **Port conflict**: Desktop automatically tries another loopback port if its preferred port is busy. Check `conflua.log` for the active port or set `CONFLUA_SERVER__PORT` in `~/.conflua/.env` and restart. Update any explicit `CONFLUA_URL` used by external CLI/MCP calls to match.

### Agent CLI Not Found After Launching on macOS

- Since `v0.170.0`, macOS desktop hydrates `PATH` and user env vars from your login shell on startup and checks user-local fallback locations for ACP runtimes.
- If a CLI installed in a non-standard directory is still not detected, browse to its absolute executable path under **Settings → Agents** and restart the desktop app.

## 2. Codex & Shared Daemon {#codex-shared-daemon}

### Cannot Create or Discover Codex Sessions

1. Run `codex login status` and verify a short turn succeeds directly in Codex (`codex --version` alone does not verify authentication).
2. Conflua connects via `codex app-server proxy`. Start the daemon if needed with `codex app-server daemon start` and verify with `codex app-server daemon version`.
3. If using ORCA, disable “Use an isolated server per Codex terminal”.
4. When binding an existing session, verify it lives in the same shared daemon and channel working directory, then click **Refresh Sessions**.

### Codex Session Disappeared After Restart or Shows Offline

- Unpersisted Codex sessions vanish across restarts; tooltips and member details show explicit recovery hints to recreate or rebind.
- Persisted offline sessions can be restored with **Resume** (archived Codex sessions attempt daemon unarchive first).

## 3. Delivery, Silent Members & Auto Read Aloud

### Sent Message Receives No Reply

1. Open message **Details** to inspect recipients and delivery status.
2. **Received** confirms input reached the session, not that work finished. Open the member’s **Terminal** to inspect active output or errors.
3. If the agent answered only inside its terminal without calling `message_publish`, ask it to publish the result to the human member through Conflua.

### Auto Read Aloud Produces No Sound

- Verify Auto Read Aloud is enabled on **this specific client** (the setting is strictly client-local).
- Playback triggers only for new agent replies in the currently visible channel and stops immediately when human messages arrive, you send a message, or you switch contexts.
- Desktop/Web uses the browser’s Web Speech API; Android uses system TTS voices—check device volume and installed TTS engines.

## 4. Multi-PC, Mobile & Pairing Issues

### LAN or Authorization Cards Missing in Settings → Connection

- Desktop shows them by default. Headless Web server mode (`conflua serve`) hides them until `CONFLUA_REMOTE_ACCESS__VISIBLE=true` is set in `~/.conflua/.env` and the server is restarted.

### Adding a Device Fails with Offline / Unreachable / Denied

- Conflua probes reachability before saving; unreachable or rejected targets stay in the add dialog with inline errors and are never persisted.
- Confirm the target PC is running and its LAN listener (firewall allowing the port) or GATE tunnel is active, then retry.

### Pairing Expired, Code Missing, or Grant Revoked

- **3-minute expiry**: Requests expire after 180 seconds and disappear from pending approvals—start a fresh pairing request on the client.
- **Dismissed banner**: Closing the top alert banner on the host PC does not cancel the request; approve it under **Settings → Connection → Authorization**.
- **Revoked grant**: Clients never auto-resend pairing requests after revocation; initiate pairing manually again.

### Why Does Switching LAN ↔ GATE Ask to Pair Again?

- Desktop and Android native clients support silent cross-channel re-authentication via device keys—ensure `~/.conflua/device.json` on the host PC was not deleted.
- Pure browsers / PWAs cannot share client keys across `http://<LAN>` and `https://<GATE>` due to browser origin security boundaries, so each channel pairs independently.

### Tunnel Disconnects, TLS Failures, or Proxy Conflicts

- Desktop verifies TLS against the native OS trust store (keeping explicit CA env overrides).
- Outbound tunnels fall back to direct connections when an environment proxy fails; if corporate proxies still intercept `wss://`, disable the gateway temporarily via **Settings → Connection → Gateways → Disable**.

## 5. In-App Updates, Archived Worktrees & Migrations

### In-App Update Check or Download Fails

- The desktop updater retries transient SSL EOF errors automatically and enforces `.sha256` verification on download, cache reuse, and install. If GitHub access is restricted, download manually from [GitHub Releases](https://github.com/leoninew/conflua/releases/latest).
- Android updates require “Install unknown apps” permission; signed releases (`cn.preflite.conflua`) update independently of side-by-side debug builds (`cn.preflite.conflua.debug`).

### Archived Channel Cannot Be Restored

- **`channel_directory_missing`**: The underlying Git worktree folder was removed from disk—restore the directory at its original path before unarchiving.
- **`channel_name_conflict`**: Another active channel uses the same name—supply a new name in the restore dialog or via `conflua channel unarchive <ID> --name "New Name"`.

### Cross-Version Upgrades & Database Migrations

- **Legacy `preferences.json`**: Upgrades ignore unknown retired fields on load so existing preferences are preserved.
- **`remote_access.db` migrations**: Upgrades atomically via `PRAGMA user_version` from legacy `instance_id` schemas to `server_device_id`. **Downgrading to an older Conflua binary will refuse to open a newer schema** to prevent corruption.
- **PostgreSQL**: Desktop bundles ship `psycopg` and migrations; from source, run `make migrate` or `uv run python -m conflua.migrate`.
