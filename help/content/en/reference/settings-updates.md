# Settings, Updates & Storage

This page explains the separation between host and client settings, GitHub Releases in-app updates, and local data directory layout and upgrade migrations.

## Local Host Settings vs Client Settings

Conflua keeps **host system settings** strictly separated from **client-local settings**:

| Client & Mode | Entry Point | Scope |
| --- | --- | --- |
| **Desktop (local or controlling a remote PC)** | Top-right menu → **Settings** | **Always targets the local host PC** without changing the remote PC’s settings or disconnecting the active remote session |
| **Android App** | Header gear → local **Client Settings** | **Local to the phone only** (persists across PCs and transports; never written back to a host PC) |
| **Mobile Web / PWA** | Header gear → `/client-settings` | **Local to the browser origin** (blocks remote `/preferences` access) |

### Desktop Settings Sections

1. **General**: Theme (`Light` / `Dark` / `System`), language (`简体中文` / `English`), Auto Read Aloud toggle, custom display name (for the human member in timelines; clear to restore default), and **About & Updates**.
2. **Connection**: Local LAN adapter & listening port selection (clearing the adapter stops LAN listening), GATE relays, connected remote devices, and **Authorization** (approve, inspect, and revoke external devices).
3. **Agents**: Per-runtime executable path, permission policy, allowed model list, and `HTTPS_PROXY` for Codex, Antigravity, Grok Build, and Claude Code.

> **[Screenshot Placeholder · FIG-12]**: Desktop **Settings** navigation showing all three groups alongside the **About / Check for Updates** view.

## In-App Updates & SHA-256 Verification

Both Desktop and Android include built-in updates powered by [GitHub Releases](https://github.com/leoninew/conflua/releases):

- **Silent & manual checks**: Apps check the latest published release silently on startup (automatically skipping `draft` and `prerelease` entries) and surface version notices and release notes in menus and **Settings / About**. You can also trigger checks manually anytime.
- **Desktop in-place updates**: Downloads the platform ZIP, verifies its `.sha256` checksum on download, cache reuse, and before install, stages replacement with rollback safety, and applies on restart. Transient SSL EOF glitches are retried automatically.
- **Android APK updates**: Downloads the signed release APK into private app cache, validates SHA-256, package ID (`cn.preflite.conflua`), and `versionCode`, guides you through “Install unknown apps” permission if needed, and launches the Android installer. Side-by-side developer debug builds (`cn.preflite.conflua.debug`) are not overwritten by signed release updates.
- **OS native TLS trust store**: Desktop update checks, outbound tunnels, peer proxies, and HTTPS requests verify certificates against the Windows / macOS native trust store (while respecting explicit CA env overrides).

## Local Data Directory (`~/.conflua/`)

Desktop and default server files live under `~/.conflua/` (customizable in dev/server mode via `CONFLUA_DATA__DIRECTORY` and `CONFLUA_DATABASE__URL` in `.env`):

| Path | Purpose | Upgrade & Backup Notes |
| --- | --- | --- |
| `~/.conflua/.env` | Server overrides (port, database URL, timeouts, size limits) | See `.env.example` in the repository |
| `~/.conflua/device.json` | Standalone PC device identity (`deviceId`, `deviceSecret`, ECDSA P-256 keypair, POSIX `0600`) | Decoupled from preferences; **do not delete** unless you want to re-pair all clients |
| `~/.conflua/preferences.json` | Local preferences & agent configs (indented JSON) | Unknown legacy fields are ignored on load across upgrades so settings are never reset |
| `~/.conflua/data/conflua.db` | Default SQLite database (Projects, Channels, Members, Messages, Tasks, Deliveries) | Migrated automatically via Alembic on startup |
| `~/.conflua/data/remote_access.db` | Remote pairing, device trust, and grant records | Atomically migrated via `PRAGMA user_version`; older binaries refuse to open newer schemas |
| `~/.conflua/logs/conflua.log` | Application logs | First place to inspect startup, delivery, or tunnel errors; redact paths and secrets before sharing |

## Switching to PostgreSQL (Optional)

Single-instance servers also support PostgreSQL. Desktop bundles ship the PostgreSQL driver (`psycopg`) and migrations out of the box—configure `CONFLUA_DATABASE__URL` in `~/.conflua/.env`:

```bash
CONFLUA_DATABASE__URL=postgresql+psycopg://conflua@localhost/conflua
```

Switching backends does not migrate existing SQLite records automatically. See `migrations/README.md` in the repository for details.
