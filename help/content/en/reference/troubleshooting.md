# Troubleshooting

When something goes wrong, check your local log first at `~/.conflua/logs/conflua.log` (strip personal paths, message text, and secrets before sharing).

## 1. Launch, Ports & Missing CLIs

### App Won’t Open
- **Windows**: Verify Microsoft Edge WebView2 Runtime is installed and `_internal/` is still next to `conflua.exe`.
- **macOS**: On first launch, allow the app under **System Settings → Privacy & Security → Open Anyway**.
- **Port in use**: Desktop automatically picks another free local port. Check `conflua.log` for the active port, or pin `CONFLUA_SERVER__PORT` in `~/.conflua/.env` and restart.

### macOS Can’t Find an Agent CLI
- Desktop loads `PATH` from your login shell on startup. If a CLI lives in a custom directory, browse to its full path under **Settings → Agents** and restart Conflua Desktop.

## 2. Codex & Shared Daemon {#codex-shared-daemon}

### Can’t Create a Codex Member or See Existing Sessions
1. Run `codex login status` and verify a quick direct prompt works in Codex.
2. Conflua talks to Codex via its shared daemon. Start it with `codex app-server daemon start` and verify with `codex app-server daemon version`.
3. If you also use ORCA, disable “Use an isolated server per Codex terminal”.
4. When binding an existing session, make sure it runs in the same shared daemon and channel folder, then click **Refresh Sessions**.

### Codex Member Shows Offline After Restart
- Click **Resume** next to the member. If an unpersisted Codex session disappeared on restart, status tooltips will tell you—just create a new session or bind another available one.

## 3. Silent Members & Auto Read Aloud

### Sent a Message and Got No Reply
1. Open message **Details** to check delivery status.
2. **Received only means input reached the session, not that the task finished.** Click **View activity** on the member to see if it is still running, stuck on an error, or answered only in its session output—if so, remind it to publish the answer back to the channel.

### Auto Read Aloud Is Silent
- Confirm **Auto Read Aloud** is turned on **on this device** (it is stored per client).
- It only reads new agent replies in the channel you are currently viewing, and stops immediately when a human message arrives, you send a message, or you switch channels.
- Check device volume and your system’s default Text-to-Speech voice.

## 4. Multi-PC, Mobile & Pairing

### LAN or Authorization Cards Don’t Show Up in Settings → Connection
- Desktop shows them automatically. In headless server mode (`make webapi` or `python -m conflua.server`), add `CONFLUA_REMOTE_ACCESS__VISIBLE=true` to `~/.conflua/.env` and restart.

### Adding a Device Says Offline / Unreachable / Denied
- Conflua checks reachability before saving and never stores unreachable targets. Make sure Conflua is running on the target PC and its LAN listener (firewall allowing the port) or GATE connection is active, then retry.

### Pairing Expired, Missing Code, or Asked to Pair Again
- **3-minute timeout**: Requests expire after 3 minutes—click Request Pairing again for a new code.
- **Closed the top banner by mistake**: That does not cancel the request—open **Settings → Connection → Authorization** to approve it.
- **After revoking**: Revoked devices never auto-request pairing; initiate pairing manually again.
- **Asked to pair again when switching LAN / GATE**: Desktop and Android switch automatically as long as `~/.conflua/device.json` on the host PC wasn’t deleted. Pure mobile browsers / PWAs always pair LAN and GATE separately due to browser security boundaries.

### Gateway Tunnel Keeps Dropping or Shows TLS Errors
- Desktop trusts your OS root certificates automatically and falls back to direct connections if a broken proxy env var is set. If a corporate network blocks WebSockets, disable the relay under **Settings → Connection → Gateways → Disable**.

## 5. Updates, Restoring Channels & Upgrades

### In-App Update Fails
- Transient network glitches retry automatically; if GitHub is blocked or verification fails, download the latest package directly from [GitHub Releases](https://github.com/leoninew/conflua/releases/latest).
- Android updates require “Install unknown apps” permission.

### Can’t Restore an Archived Channel
- **Directory missing**: The Git worktree folder was deleted from disk—restore it at the original path first.
- **Name conflict**: Another active channel uses that name—enter a new name in the restore dialog.

### Upgrading & Downgrading
- Upgrades ignore retired config fields so your preferences stay intact.
- Upgrading migrates the remote-access database automatically; **downgrading to an older Conflua build will refuse to open a newer database** to protect your data.
