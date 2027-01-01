# Settings, Updates & Storage

Where settings take effect, how in-app updates work, and where Conflua stores your local config, logs, and data.

## Local Host Settings vs Client Settings

![Settings & Data Isolation Boundaries](../../illustrations/conflua-settings-boundary-en.png)

- **Desktop Settings**: Whether you are working locally or controlling a remote PC, **Settings** always configures the **PC in front of you**—never the remote PC, and without disconnecting your remote session.
- **Mobile Settings**: Tapping the gear icon only edits **phone-local preferences** (theme, language, voice read-aloud, message alerts, Android’s **Keep connection in background** toggle, default pairing label, and updates) and never affects any host PC.

Desktop Settings is organized into four sidebar sections (mobile viewports hide **Keyboard Shortcuts**):
1. **General**: Theme (including desktop UI zoom), language, Auto Read Aloud, Message Alerts, your display name in channels, Desktop shell close behavior, and **About & Updates**.
2. **Keyboard Shortcuts** (PC only, placed above **Connection**): Customize, disable, or reset desktop and PC browser shortcuts.
3. **Connection**: Per-adapter LAN listening (lists available adapters with physical adapters first and disabled virtual adapters expandable on demand; shares one listening port defaulting to `9082` with individual toggles; binds only explicitly enabled adapter IPs for network isolation rather than exposing `0.0.0.0`, supports multiple adapters simultaneously, and stops LAN listening when all are disabled; persists by adapter name, re-binds via **Refresh adapters** after DHCP IP changes, and provides a hover QR code icon plus one-click copy button on each listening adapter row), GATE relays (per-gateway toggles supporting concurrent enabled gateways with isolated row errors and shared host device credentials; enabled rows show inline QR hover/dialog and copy buttons, with refresh, rename, and delete in `...`), Connections (flat list of remote PC connections with refresh, **Copy address**, rename, and remove in the `...` menu), and **Authorization**.
4. **Agents**: CLI install detection and one-click install, executable path, permission policy, allowed model list, and proxy for Codex, Antigravity, Grok Build, and Claude Code.

![Desktop Settings sidebar sections alongside About and Update available notice](../../illustrations/desktop-settings-general-en.png)

## PC Keyboard Shortcuts

Desktop and PC browsers include default shortcuts for frequent navigation and workspace actions (in the composer, `Enter` sends and `Shift + Enter` inserts a newline while `Ctrl/Cmd` combinations stay active; mobile viewports and Android shell do not activate PC shortcuts):

| Action | Windows / Linux | macOS | Notes |
| --- | --- | --- | --- |
| Switch project | `Ctrl + K` | `⌘ + K` | Opens project overview with search and `↑ / ↓`, `Enter` selection |
| Switch device (global) | `Ctrl + J` | `⌘ + J` | Opens the bottom-left device menu in place with `↑ / ↓`, `Enter` selection |
| Shuttle project across devices | `Ctrl + Shift + K` | `⌘ + ⇧ + K` | Opens the same-repository shuttle menu when another device is available |
| Previous / next channel | `Ctrl + [` / `Ctrl + ]` | `⌘ + [` / `⌘ + ]` | Cycles through active channels in the current project |
| Focus message input | `Ctrl + I` | `⌘ + I` | Switches back from Flow to Room before focusing |
| Search messages | `Ctrl + F` | `⌘ + F` | Opens and selects the search input; `Enter` / `Shift + Enter` steps matches when unchanged |
| Switch Room / Flow tab | `Alt + 1` / `Alt + 2` | `⌥ + 1` / `⌥ + 2` | Switches between Room and Flow |
| Toggle left sidebar | `Ctrl + B` | `⌘ + B` | Collapses or expands the left navigation panel |
| Toggle right details panel | `Ctrl + \` | `⌘ + \` | Collapses or expands the right panel (or compact drawer) |
| Open / leave Settings | `Ctrl + ,` | `⌘ + ,` | Toggles between the workspace and Settings |
| Keyboard shortcuts help | `Ctrl + /` | `⌘ + /` | Opens the live reference dialog (also available in the top-right menu) |

- **Customize or disable**: Open **Settings → Keyboard Shortcuts** (or Client Settings in a remote PC browser) to record a new combo (with inline conflict replacement), press `Backspace / Delete` or click **Disable** to unset a binding, reset a single item, or restore all defaults.
- **Storage scope**: Custom shortcut bindings are stored locally on the current PC client and never overwrite remote hosts.

## PC Right-Click Menus & Blank-Area Policy

- **Settings entity card right-click**: On PC, right-clicking cards in **Connections** (local host card: **Refresh device status** only; remote device cards: **Refresh device status**, **Copy address**, **Rename**, and **Remove device**), **GATE relays** (enabled relays add **Refresh device status** and disable **Delete**; all relays support **Rename**; disabled relays allow **Delete**), and **Authorization** (active grants offer **Revoke**; revoked grant cards open no write menu) matches each card’s `...` menu.
- **Desktop Release blank-area policy**: Desktop Release builds block the default browser context menu on blank areas while always allowing native menus for:
  - Inputs (`input`, `textarea`) and the TipTap rich-text editor (`.ProseMirror`, `[contenteditable]`);
  - `.monaco-editor` (preserving Monaco’s native menu plus Conflua collaboration actions);
  - Non-empty text selections intersecting the clicked target;
  - Holding **`Shift + Right-Click`** opens the native menu as a debug escape hatch (development builds also leave native menus unblocked).
- **Browser & mobile boundaries**: Standard PC browsers never hijack the native blank-area context menu (Conflua menus open only on supported targets). Mobile viewports (`<= 720px`), coarse-pointer touch devices (`pointer: coarse`), and the Android shell have zero intervention.

## Message Alerts (Client-Local Preferences)

Configure incoming reply alerts under **Settings → General → Alerts** (or Client Settings). Alert preferences stay local to the current browser/client and never overwrite other devices:

- **Desktop notifications**: Sends a system notification when Conflua is unfocused, in the background, or viewing a different channel (clicking the notification focuses the app and opens that message). Turning it on requests browser permission when needed and surfaces status hints if blocked or unsupported. In the **Android App**, matching background replies post native system notifications that open the target device’s channel and message directly (Android 13+ requests runtime permission on demand, and declining never blocks other features).
- **Android background keep-alive (off by default)**: Android local settings include an opt-in **Keep connection in background** toggle (off by default). When enabled, Conflua maintains its connection with a low-priority ongoing notification that can be stopped anytime from Settings or the notification’s **Stop** action—with zero third-party cloud push, preserving your private self-hosted architecture.
- **Arrival chime**: Plays a subtle two-tone Web Audio chime when matching agent replies arrive, with a **Preview** button to test playback right away.
- **Trigger scope**: Whenever notifications or chime are enabled, choose between **Only on @mentions** (default) and **All new agent replies**.

## Desktop UI Zoom, Window Memory & System Tray

- **UI Zoom (85%–130%)**: Adjust scale in **Settings → General → Theme** or press `Ctrl/Cmd + +`, `-`, or `0` to zoom in, zoom out, or reset to `100%` (saved locally on the desktop client).
- **Window Geometry & Single Instance**: Desktop automatically remembers window size, position, and maximized state (and safely recenters onto the primary display if an external monitor was unplugged). Launching a second desktop instance brings the existing window to the front.
- **System Tray & Close Behavior**: Keep Conflua in the system tray with an unread dot indicator and tray menu (**Open Conflua** / **Quit Conflua**). Configure what clicking the close button does under **Settings → General → Desktop shell**: **Ask every time** (default), **Minimize to tray**, or **Exit application**. When set to **Ask every time**, closing opens the exit confirmation dialog (with an optional close-sessions checkbox if active managed sessions exist, following the saved shell setting without extra minimize/remember toggles).

## In-App Updates

Desktop and Android silently check [GitHub Releases](https://github.com/leoninew/conflua/releases) on startup (skipping drafts and prereleases) and notify you in menus and **About** when a new release is ready:

- **Desktop**: Downloads updates, verifies checksums or signatures automatically, and applies them cleanly on restart (keeping your previous version usable or rolling back automatically if anything fails). Official releases ship 13 required assets (PyWebView packages are retired): Windows x64 offers both a signed per-user NSIS installer (no administrator privileges required, verified via `tauri-plugin-updater` + minisign against `latest.json`) and a portable ZIP (downloads `.zip` + `.sha256` and replaces the portable folder in place), and macOS (`amd64`/`arm64`) downloads `.zip` + `.sha256` to replace `Conflua.app` in place.
  - **Upgrading from legacy `v0.228.0` / `v0.237.1`**: `v0.239.2` and newer auto-upgrade seamlessly to the current non-suffixed releases; legacy `v0.228.0` / `v0.237.1` installs should upgrade via `v0.239.2` first or download the latest package manually. On Windows, the old portable folder is preserved untouched with a first-launch cleanup notice (never deleted automatically) and `conflua.com` becomes `conflua-cli.exe` (managed MCP re-syncs automatically; update manual CLI scripts). On macOS, `~/.conflua/` core data stays intact while lightweight WKWebView `localStorage` state (UI zoom, alert toggles, unsent drafts) resets once, and the CLI moves to `Conflua.app/Contents/Resources/backend/conflua-cli`.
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

When multiple devices share one PostgreSQL database, assign each device its own schema and TSID node (`0..1023`) for schema-per-tenant isolation (defaults are `public` and `0`):

```bash
CONFLUA_DATABASE__POSTGRESQL_SCHEMA=device_a
CONFLUA_DATABASE__TSID_NODE=1
```

To customize the local image storage directory (leave unset to fall back to `<data.directory>/rooms`):

```bash
CONFLUA_IMAGES__BACKEND=local
CONFLUA_IMAGES__LOCAL__DIRECTORY=./data/rooms
```

Switching to PostgreSQL does not automatically move existing SQLite data—see `migrations/README.md` in the repo.
