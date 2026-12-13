# Settings, Updates & Storage

Where settings take effect, how in-app updates work, and where Conflua stores your local config, logs, and data.

## Local Host Settings vs Client Settings

![Settings & Data Isolation Boundaries](../../illustrations/conflua-settings-boundary-en.png)

- **Desktop Settings**: Whether you are working locally or controlling a remote PC, **Settings** always configures the **PC in front of you**—never the remote PC, and without disconnecting your remote session.
- **Mobile Settings**: Tapping the gear icon only edits **phone-local preferences** (theme, language, voice read-aloud, default pairing label, and updates) and never affects any host PC.

Desktop Settings has three sections:
1. **General**: Theme, language, Auto Read Aloud, your display name in channels, and **About & Updates**.
2. **Connection**: LAN adapter & port (clear adapter to stop LAN listening), GATE relays, connected remote PCs, and **Authorization**.
3. **Agents**: Executable path, permission policy, allowed model list, and proxy for Codex, Antigravity, Grok Build, and Claude Code.

![Desktop Settings sidebar sections alongside About and Update available notice](../../illustrations/desktop-settings-general-en.png)

## In-App Updates

Desktop and Android silently check [GitHub Releases](https://github.com/leoninew/conflua/releases) on startup (skipping drafts and prereleases) and notify you in menus and **About** when a new release is ready:

- **Desktop**: Downloads the platform ZIP, verifies its checksum, and updates smoothly on restart (with automatic rollback if anything fails).
- **Android**: Downloads and verifies the signed APK, then opens the system installer. If you also run a developer debug build (`Conflua Debug`), release updates will not overwrite it.

## Where Config, Logs & Data Live

Desktop files live under `~/.conflua/` in your home folder:

| Path | What it stores | Notes |
| --- | --- | --- |
| `~/.conflua/.env` | Optional port, database URL, and size/timeout overrides | See `.env.example` in the repo |
| `~/.conflua/device.json` | This PC’s device identity | **Do not delete casually**—removing it requires re-pairing connected phones and PCs |
| `~/.conflua/preferences.json` | Theme, language, and agent settings | Upgrades preserve existing settings and ignore retired fields |
| `~/.conflua/data/conflua.db` | Default SQLite database (Projects, Channels, Messages, Tasks) | Upgraded automatically on startup |
| `~/.conflua/data/remote_access.db` | Pairing history and authorized devices | Upgraded automatically; **older Conflua versions refuse to open a newer-version database on downgrade** |
| `~/.conflua/logs/conflua.log` | Application log | First place to check on errors; redact paths and secrets before sharing |

## Using PostgreSQL (Optional)

Desktop builds include the PostgreSQL driver and migrations. Add your connection URL in `~/.conflua/.env` and restart:

```bash
CONFLUA_DATABASE__URL=postgresql+psycopg://conflua@localhost/conflua
```

Switching to PostgreSQL does not automatically move existing SQLite data—see `migrations/README.md` in the repo.
