# Changelog

Organized by Git commit date. Entries focus on product capabilities and behavioral changes, with short commit hashes listed for reference. Implementation details, tests, and release pipelines are not listed separately.

## 2027-01-01

- Refined agent model cards and default model fallback behavior: updated the Settings model list to a two-column card grid with regular font weight, single-line model names and identifiers, hover-only "Set as default" actions, and clean text-only default and effort indicators; automatically fell back to the first enabled or selectable model across the backend, Web, CLI, MCP, and bundled skills when no default is configured, pinning the first enabled model as default immediately upon selection; displayed upstream reasoning effort labels verbatim across all views without translating effort levels.

Commits: `5b50799d`.

## 2026-12-31

- Added persistent per-agent default models and per-model reasoning efforts: users can choose a default model for each agent and configure default reasoning efforts per supported model in Settings (defaulting to high when unset, with single selectable models acting as implicit defaults); new-member setup, HTTP APIs, CLI, and MCP apply these configured defaults automatically while temporary in-composer switches remain scoped to the current member; session reasoning efforts are persisted and automatically restored on manual resume, automatic message wake-up, and cold model lookups.
- Merged the pure-Rust backend into `develop` and switched it to the default runtime: delivered behavioral parity across the server, CLI, and MCP while remaining directly compatible with existing SQLite/PostgreSQL databases, config directories, and startup plugin sync across all four agent runtimes (including multimodal image attachments), remote access, and cross-version upgrades; switched default desktop builds and headless container images to Rust while keeping a Python backend fallback option, and fixed local image path mismatches on Windows short paths.
- Added external unmanaged sessions and pull-based inbox delivery: existing agent sessions running outside Conflua can join channels without being managed as child processes; mentions to external members queue in a dedicated inbox and push channel events instead of spawning duplicate processes, paired with CLI and MCP inbox pull, acknowledgment, and event-waiting support; Web shows external session badges and last-active times, allows switching hosting modes, and protects external sessions during channel clear, archive, and delete; bundled plugins add a Claude Code session-start hook and updated collaboration skills.
- Delivered full-stack latency, real-time sync, and memory optimizations: backend writes now wake channel event streams immediately without polling lag, pairing SQLite read/write separation, database indexes, batched queries, and response compression with faster desktop startup and exit; Web adds instant optimistic message rendering, smooth room and channel switches without full reloads, and lower memory and rendering overhead across long timelines, the activity drawer, Flow views, and the code editor; Android speeds up LAN and gateway reachability probing, trims cold-start waits, uses lightweight read-only code highlighting, supports smooth active-device refreshes, and reclaims idle background memory.
- Aligned PC and mobile project switchers and scoped the member activity drawer per project: desktop project overview now shares mobile's sorting menu and unread-first ordering, hides collapsed projects by default with a temporary reveal toggle, search penetration, and card rows; the member activity drawer now docks cleanly per project without blocking the header or sidebar, staying open across channel switches and restoring per project, alongside clearer turn prompt headers and cleaned-up mobile header spacing.
- Refined Flow task selection, desktop drag-and-drop, and visual polish: entering the Flow view no longer auto-selects a default task until a card is clicked; synced offline device badges and refresh controls into cross-device project shuttle menus; fixed desktop project overview drag reordering and composer file drag-and-drop, and trimmed redundant borders and duplicate mobile safe-area padding across workspace tags, document links, and activity panels.

Commits: `9b41b181`, `5bf6c936`, `cc09ea2a`, `4ae056d2`, `55e26fcb`, `3800abb1`, `7f7a2d90`, `aa3ced9c`, `a367b692`, `87e35c85`, `442f1a51`, `55bfb821`, `c9a1351f`, `0dcfe70f`, `274b8182`, `5b7e5ffc`, `0e134e14`, `8c2e6db4`, `bf5a95e9`, `12f288c9`, `d6686792`, `48842427`, `93e56e70`, `f0ea4a70`, `f97055d1`, `e27a90df`, `7ed3e65d`, `f7a2299e`, `85139473`, `c44941a0`, `a5ad7a7a`.

## 2026-12-30

- Refined right details panel collapsing and defaulted it to collapsed: fresh sessions and newly switched remote instances now start with the right panel collapsed (preserving existing saved preferences), removed the right-panel bottom footer and collapsed rail, and hid/disabled the right resize handle while collapsed and idle to eliminate leftover whitespace without resetting left-sidebar widths; unified the top `×` button across details, queue, archived readonly, and task panels to collapse with desktop `Ctrl+\` / `⌘\` tooltips; added an info (ⓘ) expand button after search and device shuttle in the room header whenever collapsed, and prevented passive drawer requests from auto-expanding desktop panels.
- Added leading "View details" actions across channel, member, and message menus and reordered member actions: placed "View details" first in default/custom/archived channel `...` menus, sidebar human and agent member `...` menus, message-bubble member menus, and a new message action-bar `...` menu (which also surfaces "Export Markdown" and active-channel "Delete") to select the target and reopen the right details panel on demand; desktop sidebar member clicks now select and sync composer recipients without auto-expanding the panel, and "Filter messages" moved below "View activity" across member menus.
- Improved channel-switch stability, unified message and mobile menus, and deduplicated skill-picker status hints: switching channels no longer triggers full-page reloads, keeping mobile tab switches immediate and free of top-bar jitter; moved "Copy link" into the message overflow menu and aligned mobile sidebar menu and details flows across people, groups, and channels; merged composer skill-picker loading, error, and empty notices; auto-detected the running local server address for the development proxy when not manually configured.
- Resolved desktop and mobile interaction and accessibility issues: restored the mobile send button and task creation toggle while keeping headers compact with larger touch targets; kept bottom-anchored timelines pinned after asynchronous images load so the latest message is not clipped; fixed task table action clipping, mobile task card alignment, duplicate archived-channel headings, wrapped task titles with clickable prerequisites, desktop connection-page theme and language inheritance, live select label updates on language switches, and contrast and accessibility polish.

Commits: `20aae11d`, `226ff78c`, `31d8b3e7`, `1adb77ae`, `d183bd2a`, `0f8f9006`, `7c93f1f1`.

## 2026-12-29

- Added server-backed read cursor sync and mark-as-read actions: persists per-channel human read cursors in `read-cursors.json` beside server preferences and UI order without changing database schemas, extends `GET /api/channel/message-heads` with `seenSeq` (creating an automatic first-time baseline), and adds transaction-exempt monotonic `PATCH /api/channel/read-cursors` updates; Web syncs unread state across devices with debounced optimistic clearing, falls back gracefully with `serverDeviceId`-scoped local keys for legacy hosts, and adds mark-as-read actions across channel navigation, room overview, and mobile room picker.
- Added mobile project collapsing: shares the server `ui-order.json` collapsed state, hides collapsed projects by default while always keeping at least one project visible, adds Collapse / Uncollapse actions to row menus (protecting the last visible item, switching to an adjacent visible project when collapsing the active one, and uncollapsing on selection), and adds a non-persisted "Show collapsed projects (N)" toggle with unread indicators, accessible announcements, and search penetration in the mobile sort menu.
- Isolated host Orca terminal environment variables from hosted agents and desktop child processes: strips `ORCA_*` and Orca `TERM_PROGRAM` / `TERM_PROGRAM_VERSION` values across Python agent runtimes, plugin sync, setup/update/shell actions, the Rust Tauri sidecar, and `scripts/desktop_restart.py` (preserving `PATH`, proxy settings, and non-Orca terminal metadata) so cross-project status hooks do not hijack host Orca terminal tabs.
- Hardened Markdown and workspace file-link resolution: requires explicit path separators for inline code file links and decodes percent-encoded Markdown link paths; verifies targets across workspace roots before switching views (showing search matches or not-found notices instead of broken tabs); distinguishes missing-file errors, supports line anchors across desktop and mobile viewers, and cleans up extra status-bar separators.
- Merged local desktop rebuild and restart into a single workflow: consolidated the standalone restart command into the desktop build entry; macOS now builds and verifies the new bundle before stopping the running app and atomically replacing the installation with automatic rollback on failure, while Windows preserves in-place rebuild and restart.

Commits: `6e6b53a6`, `e73dda0b`, `353e3ac8`, `3e169e55`, `131eb49d`.

## 2026-12-28

- Smoothed active-device in-place refreshes and initial launch transitions across clients: Android LocalHub stays visible with an inline refreshing state during active-device cache-clearing reloads and dismisses only after the main frame paints, while relaxed transition curtain timeouts prevent premature reveals of stale pages or blank shells; Web renders the room loading skeleton immediately with a theme-aware boot placeholder and aligns app-ready signaling with rendered workspace frames; unified H5 and PC active-device in-place refresh feedback, static asset fingerprint checks, workspace return, and automatic activity resubscription.
- Tightened spacing and endpoint indentation in the PC bottom-left device switcher: trimmed card and row vertical gaps and narrowed endpoint left indentation for a denser yet clear device-to-endpoint hierarchy.
- Refactored PostgreSQL locking to channel-scoped row locks and a short-transaction dispatch lease table: removed the runtime schema-wide `pg_advisory_xact_lock` (retained only for DDL migrations) and enforced ordered `FOR NO KEY UPDATE` row locks across workspace, room, and channel rows so concurrent channels do not serialize; replaced the long-lived session advisory dispatch lock with a `dispatch_leases` table (paired SQLite/PostgreSQL `0005_dispatch_leases` migrations) plus read-first idle polling and atomic activation-attempt updates to prevent zombie locks after sleep or network drops; removed server-side `tcp_keepalives_*` GUC injection for better managed PostgreSQL and PgBouncer compatibility (retaining client libpq keepalives and existing timeout settings), and slimmed the default `config/conflua.yaml` database section.
- Improved desktop remote failure recovery and device switcher clarity: hid offline non-active endpoints and fully offline device groups from the desktop peer switcher (keeping previously offline endpoints hidden during re-probing until confirmed online); added a secondary Back button alongside Reload when a connected desktop remote peer fails to load a room so users can return to the local device.
- Fixed the desktop exit confirmation dialog stacking below other modals: added `overlayClass` support to `AppDialog` and placed the exit dialog and backdrop above regular modals, menus, tooltips, and lightbox layers so later-mounted dialogs such as About cannot obscure it.

Commits: `9bb7e8c8`, `3cd5e727`, `dbcd7e66`, `701a726d`, `a0c5a037`, `909aa4b7`, `cbf5189e`.

## 2026-12-27

- Expanded the desktop file workbench and added a mobile read-only file viewer: automatically discovers existing Git linked worktrees outside database transactions and supports launching external IDEs on worktree roots, shows dotfiles by default in workspace trees while always excluding `.git` metadata, and streamlines desktop workbench sidebar headers, actions, and status bars; added a mobile read-only Files tab and full-screen viewer (single-row browsing, search, flat Git changes, lazy Monaco source and inline diff, chat file-link navigation, and viewport/KeepAlive lifecycle gating), refined mobile single-workspace selection (defaulting to main with deduplicated loading states and hidden root breadcrumbs), and isolated desktop sidebar channel/file view persistence per room and device.
- Unified relative workspace images and third-party HTTPS images in chat: added a read-only workspace raw image endpoint with path sandboxing, size/MIME limits, and SVG CSP safeguards (forwarding security headers through remote peer proxies), automatically attached local raster workspace images during agent delivery without mutating stored message text, and rendered relative workspace images across Markdown, file previews, and desktop/mobile chat messages; allowed `https:` image sources in Go Gate CSP while keeping strict `Referrer-Policy`, applied `no-referrer` to external Markdown and lightbox images, and hid same-origin-only save, share, and download actions for cross-origin lightbox images.
- Upgraded room message search filters and member-filtered timelines: extended channel message queries with structured filter operators (`from`/`sender`, `to`/`mention`, `after`/`before`/`on`, `seq`, `has`, and negations across SQLite and PostgreSQL) with whitelist fallback, and improved snippet, Markdown, code-block highlighting, and collapse behavior for multi-term and pure-filter searches; added a "Filter messages" action to member menus in the sidebar, details panel, and timeline, switching the main timeline to paginated filtered results that scroll cleanly to the latest match and restore immediately when cleared.
- Redesigned the PC bottom-left device switcher into uniform device cards: removed the divider below the local host, framed local and every remote host in consistent lightweight cards with selectable indented connection endpoints (LAN first) under each device header, and aligned remote icons, row heights, padding, radii, hover backgrounds, and active highlights.
- Fixed cross-platform UI polish and build reliability: resolved `conflua-macos.png` preferentially for packaged macOS tray icons; prioritized `-apple-system` and `BlinkMacSystemFont` ahead of `Segoe UI` and `PingFang SC` in the Web sans font stack so Latin letters, digits, and hyphens render cleanly on macOS; configured `AppTooltip` to ignore non-keyboard focus so programmatic focus restoration does not trigger stray tooltips; raised the Vite production build Node heap limit to `4096 MB` to prevent OOM failures on 8 GB hosts.

Commits: `3e4682ab`, `3bf1c09d`, `cf82e41d`, `35ae9902`, `1696c389`, `614b67d9`, `9b1b5b28`, `1c72b444`, `2f63f1a6`, `f447a823`, `6b17b684`, `3528487f`, `a83720b2`, `ca250444`, `b70d8357`, `7165dca3`.

## 2026-12-26

- Added the desktop read-only file workbench and external IDE launch: introduced room-scoped multi-root read-only workspace browsing, search, and Git diff APIs with path sandboxing and database transaction isolation, plus local desktop external IDE launching for workspace roots and file line targets; integrated an offline lazy-loaded Monaco workbench with multi-root sidebar switching alongside channels, standalone Markdown preview tabs, diff views, clickable chat file links, shortcut isolation, and bilingual UI support.

Commits: `a072f739`.

## 2026-12-25

- Restored Windows x64 portable ZIP packages with in-place auto-updates and dual-name matching: brought back `conflua-<ver>-windows-x64-tauri.zip` and `.sha256` packaging and release publishing (expanding required release assets to 13 while preserving `-tauri` names for `v0.237.1` compatibility); enabled in-place Windows portable ZIP upgrades reusing resumable downloads, strict `.sha256` and pure-Tauri layout validation, and NSIS `uninstall.exe` isolation, and replaced PowerShell `Move-Item` with atomic Win32 `Directory.Move` (cleaning staged directories on failure) so locked files never leave installations partially moved; enabled plain-`.zip`-first with `-tauri.zip` fallback matching on both Windows and macOS updaters without downgrading on untrusted URLs.
- Added PostgreSQL keepalives and background dispatch recovery: enabled libpq TCP keepalives plus idle-in-transaction and statement timeouts by default to recover from half-open connections after sleep or network drops; added periodic dispatch-lock verification with automatic reacquire/recovery, bounded runner shutdown waits, and slow-poll warnings to prevent silent dispatch stalls.
- Dropped the transitional `-tauri` suffix from desktop release artifacts: standardized Windows installer, Windows portable ZIP, and macOS ZIP filenames without `-tauri`, switched desktop updater canonical matching to plain `.zip` while retaining `-tauri.zip` fallback for earlier releases, and updated bilingual install and release guides.
- Hardened Windows portable ZIP in-place updates against directory locks and silent failures: detached packaged Tauri shell, frozen sidecar, and updater relaunches from the install directory CWD so child processes do not self-lock upgrades; added retry logic around staged and rollback directory moves to survive transient antivirus locks, and persisted external updater apply failures so `install_dir_locked` / `install_failed` feedback stays visible in the About dialog after rollback without being overwritten by silent startup checks.

Commits: `10cbae9b`, `4d644518`, `36a38844`, `1f6d2edc`, `f2addcd0`, `41de43a3`.

## 2026-12-24

- Retired PyWebView and switched to a pure Tauri 2 desktop edition: removed the PyWebView backend, legacy GUI entry point, web adapter, `pywebview` optional dependency, and legacy packaging specs; reclaimed `make desktop-dev`, `desktop-build`, `desktop-bundle`, `desktop-smoke`, and `desktop-restart` directly for Tauri 2, switched the initial-theme script to `window.__confluaDesktopShell`, and aligned all bilingual guides, help pages, and migration docs to pure Tauri.
- Switched Windows releases to signed per-user NSIS installers with the native Tauri updater: enabled production minisign verification with `latest.json`, dropped PyWebView and Windows portable ZIPs, and converged official releases to 11 required assets (Windows NSIS installer + `.sha256` + `.sig` + `latest.json` + `.sha256`, macOS `amd64`/`arm64` `-tauri.zip` + `.sha256`, and Android `.apk` + `.sha256`); retained `-tauri` asset names and `.sha256` checksums so existing `v0.228.0` / `v0.237.1` users upgrade seamlessly, while preserving Windows `portable-migration.json` cleanup notices and macOS `.app` in-place replacement.
- Hardened in-app update download resilience and error reporting: the desktop updater now detects premature stream EOF and automatically retries via bounded HTTP `Range` resume or full-download fallback while logging failures at the boundary; desktop, Tauri updater, Web About panel, Android, and Mobile Hub now separate transfer interruptions and network errors from package integrity verification failures and expose direct Retry download actions whenever a target release is known.
- Unified `debug`/`release` profiles and cross-platform signing policy, and simplified `make desktop`: converged runtime and build profile primitives to `debug` and `release` (matching `.env.debug` and `.env.release` while keeping frozen `app` and custom profiles), removed Android `variant` indirection, enforced explicit signing paths across Windows, macOS, and Android (removing implicit file scans, keeping local fallback while enforcing strict CI secrets), rotated the Windows Tauri updater public key, and renamed `make desktop-dev` to `make desktop`.
- Fixed external `target="_blank"` links in the desktop shell: disabled `tauri-plugin-opener` JS click interception so external new-window links flow through `on_new_window` and open in the system browser while keeping minimal dynamic capability grants without exposing opener IPC commands, and added failure logging.

Commits: `a2ba5412`, `11fe53ca`, `a1ea9bfe`, `f6f61f5b`, `d160d4b5`.

## 2026-12-23

- Added Tauri 2 desktop shells for Windows x64 and macOS (`amd64` / `arm64`): separated the shell-agnostic desktop host from PyWebView with a headless `conflua-cli` sidecar, `/local/desktop/*` HTTP/SSE bridging, and dynamic exact-loopback-origin capability grants; implemented system tray, debounced window geometry persistence, single-instance activation, active-session exit confirmation, macOS native `osascript` alerts and live localized app menus, macOS `Cmd+Q` exit and HIG Dock icon sizing, external HTTP(S) link routing to the system browser, and Tauri update download URL fallbacks while sharing `~/.conflua/` data and single-instance locking with PyWebView.
- Enabled two-hop PyWebView → Tauri cross-edition upgrades and Tauri updater support: this transition release ships both PyWebView and Tauri 2 desktop packages; the PyWebView updater now falls back one-way to matching Tauri assets when a future pure-Tauri release drops PyWebView zips (Windows prefers `-tauri-setup.exe` with post-install relaunch fallback before `-tauri.zip`; macOS replaces `Conflua.app` from `-tauri.zip`), preserving `~/.conflua/` data (lightweight browser `localStorage` resets across macOS WebView engines, and Windows CLI/MCP moves to `conflua-cli.exe`); Windows Tauri also supports NSIS installers and Tauri native updates.
- Added macOS `.p12` ephemeral-keychain signing and Tauri release synchronization: both PyWebView and Tauri 2 bundles share inside-out code signing and strict Designated Requirement verification via temporary keychains (`data/` → `~/.conflua/data/` lookup with canonical `ad-hoc` fallback, preserving TCC permissions across updates once the public `.cer` is trusted on personal Macs); synced `desktop/{tauri.conf.json,Cargo.toml,Cargo.lock}` version bumps, 14-asset release verification, `make desktop-restart edition=tauri`, and bilingual desktop/signing/help guides.
- Isolated runtime Git probe environments and fixed LAN endpoint drift handling.

Commits: `945fe47`, `272dfff`, `a6c3f2b`, `f478de8`, `be367ef`, `ead4d31`, `40a7a4d`, `ee3f6c8`, `7798ec8`, `b0d392e`, `2e7bdc0`, `6078288`, `dfc811e`, `592ad93`, `27c9851`.

## 2026-12-22

- Added release management CLI and aligned `corepack pnpm` invocations: introduced `scripts/release.py` (`github draft`, `github release`, and `gitee` sync) and standardized desktop/mobile build scripts on `corepack pnpm`.

Commits: `0d3f571`, `1baca12`.

## 2026-12-21

- Added PostgreSQL schema-per-tenant isolation, configurable TSID node IDs, and explicit local image storage settings: added `database.postgresql_schema` (`CONFLUA_DATABASE__POSTGRESQL_SCHEMA`, default `public`, lowercase identifier up to 63 chars starting with a letter or underscore and excluding the `pg_` prefix); non-`public` schemas are auto-created when auto-migration is enabled (split-role deployments must pre-create and grant the schema), and both write-transaction and background dispatch advisory locks are isolated per schema to prevent accidental concurrent dispatch on the same schema while allowing distinct schemas to run concurrently. Added `database.tsid_node` (`CONFLUA_DATABASE__TSID_NODE`, range `0..1023`, default `0`) to prevent primary-key collisions across instances sharing a database. Added `images.backend` (`CONFLUA_IMAGES__BACKEND`, currently `local` only) and `images.local.directory` (`CONFLUA_IMAGES__LOCAL__DIRECTORY`, falling back to `<data.directory>/rooms` when blank) with startup writability checks.
- Renamed the bundled `specflow` skill to `flow`, renamed the top-level channel Tasks tab to Flow, and added content-digest checks to startup plugin sync: removed legacy external handoff and dual-track state boilerplate while aligning `conflua`, `lead`, and `flow` skills and derived plugin manifests; startup plugin sync now includes bundled plugin content digests in its staging fingerprint and automatically refreshes same-version host installs when installed `skills/` content differs; renamed the top-level channel "Tasks" tab and shortcut label to "Flow" while keeping internal task UI, APIs, CLI, and MCP unchanged.
- Bundled `check` and `commit` engineering skills in the Conflua plugin: added `check` (multi-language quality-gate runner and toolchain references covering Python, frontend ESLint 9/10, Go, and .NET) and `commit` (staged-diff analysis and Conventional Commits workflow gated on explicit authorization), cross-linked alongside `conflua`, `lead`, and `flow` and enforced in desktop package validation and bilingual help docs.
- Standardized canonical inline skill syntax to `/` with per-runtime delivery rendering: switched editor plain text, canonical inline skill text, and clipboard serialization from `$skill` to `/skill`; ACP and Claude Code deliveries keep inline `/skill` references without duplicating out-of-band skill headers, while Codex continues to receive native `$skill` mentions alongside structured `skill` inputs.
- Renamed member "Terminal" labels and live-output drawer copy to "Activity": updated Chinese and English UI labels (such as "View terminal" → "View activity"), drawer status/error copy, and the member row menu icon while preserving OS "Open in terminal" actions, and synced bilingual READMEs, portal copy, and help guides.
- Reorganized `Makefile` targets and build scripts by subsystem: renamed `make desktop` to `make desktop-dev` and `make binary` to `make desktop-build`, added `make desktop-smoke` (packaged CLI/MCP smoke check), `make desktop-restart` (local rebuild and restart), and `make version` (version preview/apply); removed obsolete `make skill` and `scripts/refresh_plugin.py` (replaced by startup auto-sync) and standardized maintained scripts to `snake_case` (including `scripts/desktop_build.py` and `scripts/version_calc.py`).

Commits: `0b5d40b`, `4d38e30`, `5e27deb`, `c52910d`, `3cf8f5e`, `27673b8`.

## 2026-12-20

- Fixed duplicate, missing, and cross-workspace `/` skills on ACP runtimes: collapsed bare live ACP command aliases that already match an installed plugin skill on disk (when no standalone skill shares that name); classified live ACP built-in commands as `system` entries, discovered Antigravity built-in skills (`antigravity-cli/builtin/skills`), and skipped skills with `disable-slash-command: true` in frontmatter; scoped live ACP skill discovery to alive workers matching the requested workspace path.
- Deduplicated the Windows desktop `PYZ` archive and excluded leaked dev dependencies: Windows GUI (`conflua.exe`) and CLI (`_internal/conflua-cli.exe`) executables now share a single external `_internal/conflua.pyz` archive (preserving existing entry points and PE subsystems), and leaked dev/build-time packages (`mypy`, `ast_serialize`, `librt`, `pygments`, `setuptools`, `packaging`, `_pytest`, etc.) are excluded, cutting the measured Windows ZIP from `60.87 MiB` to `40.04 MiB` (`-34.2%`, unpacked `103.60 MiB` → `80.79 MiB`); added package layout and `PYZ` hygiene checks to prevent regressions.

Commits: `6321a40`, `b0d3757`.

## 2026-12-19

- Synced the bundled Conflua plugin on startup and scoped `/` skill discovery by target runtime: both development and packaged desktop/server startups now sync the bundled plugin with mode-specific MCP command arguments while decoupling `make install` to editable CLI setup only; `/` skill discovery scopes results to the resolved target agent runtimes (repo-first ordering, multi-runtime intersection, semver-or-mtime freshness deduplication, and per-runtime cache isolation), tolerates missing or broken agent CLIs, and falls back to workspace and bundled skills when no agent members exist across Web, CLI, HTTP, and MCP.
- Switched batch member session resume and close to bounded concurrency: folder and group "Resume offline members" and "Close all sessions" actions now run up to 3 concurrent requests with immediate slot refill instead of strict sequential loops, reducing wait time while preserving overlapping-batch guards, mid-run channel-switch cancellation of queued items, and summary feedback.
- Refined long-message collapse controls, added single-message Markdown export, and relocated channel actions into Channel details: removed the top-right collapse/expand icon from message headers and placed a bottom-right overlay "Show less / Show more" button directly on long message bubbles without line counts or extra vertical rows; added "Export Markdown" to the right-panel Message details `...` menu so individual messages can be saved as standalone `.md` files in both active and archived channels; moved "Export Markdown", "Open in file manager", and "Open in terminal" out of sidebar channel menus into the Channel details `...` menu across default, custom, and archived channels while keeping local desktop and mobile visibility guards.
- Simplified Settings action links and compacted the skill autocomplete popup: replaced boxed action buttons with lightweight aligned text links across Settings (Agents config and lifecycle panels, Keyboard Shortcuts, Authorization) and code-block copy controls; reorganized the composer `/` skill autocomplete popup into a compact two-column layout with hover tooltips and responsive single-column stacking.

Commits: `13152e8`, `ca6e48f`, `0750672`, `dce603a`, `a541a7e`, `d5661ce`.

## 2026-12-18

- Added per-adapter LAN listening and concurrent multi-gateway access: LAN access now binds only to individually enabled network adapters with per-host listening status and error reporting; public gateways support multiple concurrent outbound tunnels sharing host identity (with backward-compatible config migration), independent per-gateway toggles and status/error reporting, and strict routing of pairing approvals and rejections back to their originating gateway.
- Unified connection cards, switchers, and the Android LocalHub layout: aligned Settings → Connection cards (Local Network, Gateways, Connected Devices, and Authorization) onto flat two-line entity rows with per-adapter/per-gateway toggles, virtual adapter disclosure, hover QR previews, and one-click address copying; flattened the desktop peer switcher, local connection address modal, cross-device project shuttle, and Android LocalHub onto consistent cards without normal online dots, adding address copying, action icons, toast feedback, and upward menu flipping on Android.
- Persisted drag sort order on the server, added mobile created-time sorting, and expanded session-closing actions: project, active channel, and member-tree (groups and members) drag and keyboard ordering now persists to a standalone `ui-order.json` file in the server data directory (`GET/PATCH /api/ui-order`, without database schema changes or legacy `localStorage` auto-migration) so desktop GUI, local/remote browsers, and remote peers share the same order while tolerating missing/corrupt files or mismatched entities by ignoring stale IDs and appending unmatched items in default order; added ascending/descending created-time sorting to the mobile project picker; added folder/group "Close all sessions" batch actions with summary feedback in the sidebar and details panel, and exposed `member_close_session` across the Python client, CLI, MCP server, and activity-stream summaries.
- Refined Settings layout, desktop exit dialog, and Web remote recovery: promoted Keyboard Shortcuts out of General into a standalone section above Connection; upgraded interface zoom to a numeric input supporting stepping and direct percent entry and styled the alert chime preview as an inline text link; simplified the desktop exit dialog by removing minimize-to-tray and remember-choice controls (keeping close behavior configured exclusively under Desktop shell settings); persisted the active desktop peer across Web reloads in `sessionStorage` and added automatic fallback to an available room or channel when a cached target is missing.
- Synced bilingual user guides and CLI/MCP references: aligned Chinese and English references across all 76 CLI commands and 55 MCP tools, documenting per-adapter LAN listening, multi-gateway access, unified connection cards, standalone shortcuts navigation, worktree base branches and cleanup, single-message deletion, structured activity streams, idle session closing, and headless server workflows.
- Added desktop project tab collapsing: added a Collapse action to desktop project tab menus and persisted collapsed project IDs in server `ui-order.json` alongside tab order; collapsing the active project switches to an adjacent visible tab while disabling collapse on the last visible project; collapsed projects remain accessible in the project overview dialog with a collapsed badge and unread indicator on the overview trigger, automatically uncollapse when selected or navigated to, and preserve their ordering during visible tab drag or keyboard reordering.
- Scoped LAN endpoint merging to the same subnet and aligned the macOS app icon with HIG margins: desktop and Android now merge same-device IPv4 LAN endpoints in place only when scheme, port, and the first three octets match (handling same-subnet DHCP drift) while keeping distinct subnets, schemes, ports, or non-IPv4 hosts separate with active endpoint references intact; added a dedicated macOS app icon with Apple HIG transparent padding and subtle shadow so Dock sizing matches native apps.

Commits: `4c04b7a`, `73b682d`, `f32ab91`, `da4d24f`, `97ac43a`, `5d190c0`, `4a6d80b`, `a869ef4`, `dd4ea56`, `32d79f6`, `bee6d56`, `32d7162`, `08cce31`, `3923674`, `1fb4fda`, `2f39283`.

## 2026-12-17

- Upgraded timeline reading, message actions, and composer interactions: fenced code blocks now support light/dark syntax highlighting, language labels, and one-click copying; long messages stay expanded by default and can be collapsed or expanded individually via the header action bar and the collapsed fade overlay without adding an extra bottom row; hid completed received delivery badges, placed Quote Reply before Copy link in message actions, added `/channel/:channelId?seq=N` deep-link copying with scroll-and-highlight navigation, a floating Jump to latest / unread-count pill when scrolled up, and one-click Markdown export from any channel's `...` menu (including default and archived channels); the composer supports `Esc` to cancel an active quote, subtle pencil draft badges on inactive channels and projects, inline idempotent retry after failed sends, and exclusive single-select recipient chips on plain click (re-clicking the sole selection clears it, while `Ctrl/Cmd`+click adds or removes individual recipients); unified hover description tooltips across regular, worktree, and archived sidebar channels.
- Added reconnect recovery, unread page titles, and client-local message alerts: displays a compact offline/reconnecting status banner with manual Reconnect/Retry actions and automatically resyncs the active channel and unread summary once connectivity returns; prepends a `(•) ` unread indicator to the application/page title when unread activity exists; added device-local preferences under Settings → General → Alerts (or Client Settings) for unfocused system notifications (clicking returns to the channel and message), a previewable arrival chime, and @mentions-only vs. all agent replies scope.
- Added customizable PC keyboard shortcuts and a live help dialog: desktop and PC browsers include default shortcuts for switching projects (`Ctrl/Cmd+K`), switching devices (`Ctrl/Cmd+J`), cross-device project shuttle (`Ctrl/Cmd+Shift+K`), cycling channels (`Ctrl/Cmd+[` / `]`), focusing the composer (`Ctrl/Cmd+I`), searching messages (`Ctrl/Cmd+F`), switching Chat/Tasks (`Alt+1/2`), toggling left/right panels (`Ctrl/Cmd+B` / `\`), toggling Settings (`Ctrl/Cmd+,`), and opening the shortcuts guide (`Ctrl/Cmd+/`) (not activated on mobile viewports or the Android shell); the shortcuts dialog lists composer `Enter` send and `Shift+Enter` newline keycaps under Chat, and Settings → General → Keyboard Shortcuts (or remote PC Client Settings) supports local recording, conflict replacement, disabling, and resetting.
- Upgraded desktop UI zoom, window persistence, system tray, and local folder actions: desktop adds `85%–130%` interface zoom (via Settings → General → Theme or `Ctrl/Cmd + + / - / 0`, persisted locally), remembered window size/coordinates/maximized state with primary-display fallback when external monitors disconnect, and loopback-token single-instance window activation on relaunch; added a system tray icon with unread dot indicator and close-behavior controls under Settings → General → Desktop shell (Ask every time, Minimize to tray, or Exit application, with a remember-choice option in the exit dialog); local desktop sessions (when not controlling a remote PC) add allowlisted "Open in file manager" and "Open in terminal" actions on project tabs, project overview rows, and sidebar channel `...` menus.
- Added cross-device project shuttle and refined switcher menus: matches repositories across devices by normalized Git remote URLs (agnostic to SSH vs. HTTPS, requiring no database migration); when a project exists on two or more devices, a compact shuttle entry appears beside chat search on desktop/Web and left of the top-bar device icon on mobile (with a 15-second freshness cache, manual refresh, and stable ordering) to jump directly to the same project on another device and restore its last active channel (the Android shell persists per-device project indexes for same-origin and cross-origin direct routing); added dashed primary focus outlines shown only during keyboard arrow navigation across project overview, cross-device shuttle, and desktop device switcher menus; refined the bottom-left device switcher trigger (leading swap icon and reactive shortcut keycaps on the right) and hid revoked endpoints and fully revoked device groups from the switcher while skipping probes (still manageable under Settings → Connection → Authorization).
- Redesigned Settings → Agents into in-page tabs with a CLI install assistant: added icons across General and Connection navigation items, switched Agents to a focused single-runtime view with subtle sidebar status hints (`Not installed`, `Invalid path`, `Installing`), and unified Codex, Antigravity, Grok Build, and Claude Code management into in-page Config, Install, Update, and Sign in tabs; automatically detects CLI readiness, version, and default/fallback paths (with one-click adoption of detected defaults when a custom path is invalid), lets local desktop users run confirmed Node.js-free official native install/update scripts (inheriting saved `HTTPS_PROXY`, with live logs, cancellation, automatic re-check, and plugin sync) and launch a login terminal, while remote sessions provide copyable commands.
- Consolidated local connection addresses into an offline QR card and expanded Android/mobile UX: simplified the desktop Local connection addresses modal into a single offline QR card with LAN/GATE switching, live status, and copy controls (zero-dependency offline QR generation encoding only standard connection URLs without credentials or bypassing 6-digit first-time approval); the Android app adds offline Camera2/ZXing QR scanning (on-demand camera permission, URL policy validation, and an inline scan button beside the address input), native background notifications with deep-link routing, an opt-in background keep-alive toggle (off by default, stoppable anytime, zero third-party cloud push), gallery save (`Pictures/Conflua`) and system share in the image lightbox (with direct download on Web/Desktop), system share intake into the active writable channel's draft only (never auto-sent), system speech-to-text input on supported devices, and mobile pull-to-refresh across Chat, Channels, and Tasks.
- Improved mobile project sorting, cache-miss channel navigation, and guides: added default, localized A-Z / Z-A, and toggleable unread-first sorting to the mobile project picker (persisted per device without overwriting custom tab order); cleared both selected-channel and main-tab caches when a cached channel is deleted, archived, or missing on reload so mobile project entry lands on the Channels tab on cache miss without silently caching the fallback default channel, and guarded room-entry route replacement against races; loaded Android build and signing variables from `.env.<profile>` with profile-based signing (`profile=dev` prefers repo `data/` debug keystores with user-directory and AGP default fallback, while `profile=prod` loads `.env.prod` and defaults to `release` signing), reorganized Android build/signing/ADB guides, and updated bilingual user help docs for all new cross-platform capabilities.
- Fixed auto-mode agent CLI detection in `make install` and `make uninstall`: missing or unrunnable agent CLIs (execution errors or exit codes `126`/`127`) or hosts with no available clients are now skipped cleanly with a single warning instead of blocking install or uninstall, while explicit client flags and `--strict` still fail early.

Commits: `bd888e4`, `0820b86`, `bbc2784`, `04e575c`, `597bda1`, `d6a62d6`, `f32c2b8`, `7aad09b`, `c3ff802`, `db4ee9b`, `26b5670`, `eed446a`, `031b4f7`, `e1be04f`, `f77718d`, `959d559`, `e4ee4c1`, `0db1c00`, `b557f7a`, `3b31b2f`, `d819f89`, `330fd14`, `24f6bbb`, `99e9a7d`, `bfec925`, `b8419af`, `231dea1`, `eb3a6b6`, `dd88666`, `fd0941e`, `5872848`, `92a68ad`.

## 2026-12-16

- Added single-message soft deletion and decoupled message read-aloud controls: users can soft-delete individual messages by message ID or `--message-seq` via the right-panel Message details menu (with confirmation dialog), HTTP API, realtime event sync, and `conflua message delete` CLI (removing only Conflua records and pending deliveries without retracting agent session context; agent MCP tools intentionally omit message deletion); per-message read-aloud and stop buttons on chat bubbles no longer depend on the Auto Read Aloud toggle and work whenever speech synthesis is supported.
- Sped up offline member removal and added a `make uninstall` workflow: removing offline members skips unnecessary ACP subprocess launches, Claude disk scans, and full Codex history verification, while the delete dialog defaults "Also close session" off for offline members and defers binding lookups until checked; added `make uninstall` to remove the editable `uv` CLI tool, registered plugins, and local marketplaces (preserving shared marketplaces used by other plugins and cleaning stale Codex registrations), documented across README and install guides.
- Added startup database auto-migration and the `conflua migrate` CLI command: `database.auto_migrate` is enabled by default for both SQLite and PostgreSQL (set `database.auto_migrate: false` or `CONFLUA_DATABASE__AUTO_MIGRATE=false` to skip automatic upgrades and enforce revision checks only), applying pending migrations before revision verification with PostgreSQL lock-timeout propagation and credential-free output; added `conflua migrate` sharing the migration kernel with `python -m conflua.migrate` for packaged desktop builds and split runtime/migration setups.
- Fixed stale SPA caching and Windows desktop console window flashes: served HTML entrypoints, SPA fallbacks, `sw.js`, and `manifest.webmanifest` with `Cache-Control: no-cache` and marked hashed static build assets as immutable across `200` and `304` responses so desktop WebViews and browsers refresh cleanly after upgrades; suppressed Windows console windows for Git worktree commands invoked from GUI processes and disabled background auto-updates across hosted Antigravity CLI calls to prevent detached updater flashes.
- Fixed archived channel member status handling, refined member node click interactions, and stabilized vertical caret navigation in the composer: closing unreferenced sessions during channel archiving now persists offline observations for the closed members and sessions (leaving shared or failed sessions unchanged), while archived readonly views hide live member status labels and hints in the sidebar, hover tooltips, and Member details; clicking a desktop sidebar member node now opens member details without auto-popping the row action menu, while mobile active channels retain tap-to-open action menus with a "View details" menu item (archived readonly taps still open member details directly); simplified member folder and group detail menu labels ("Add member" no longer repeats the folder name, and batch resume drops the parenthesized count suffix); fixed ArrowUp/ArrowDown caret snap-back across inline hard breaks in the message composer.
- Hardened startup plugin synchronization and recovery in packaged desktop builds: Windows Antigravity (`agy`) plugin upgrades now retry transient directory locks and safely fall back to in-place file sync while surfacing bounded CLI error summaries in logs; same-version package moves whose recorded MCP executable path no longer exists automatically self-heal for Codex, Claude Code, and Grok Build while preserving enabled/disabled state, alongside automatic recovery for deleted Codex local marketplace directories and disabled-state preservation for Grok Build.
- Added member action menus to chat bubbles and polished the activity drawer and composer: clicking active agent names (authors and mentions) inside chat bubbles now opens the sidebar-equivalent member action menu instead of directly mutating the composer; assistant blocks in the member activity drawer display each member's runtime brand icon and unified full name (`Codex`, `Antigravity`, `Grok Build`, `Claude Code`, falling back when unknown), with the thick colored left border removed from reasoning rows; aligned the composer routing strip and right collapse button vertically with symmetric top and bottom spacing on desktop and mobile.

Commits: `00f0309`, `ba2042f`, `444f420`, `20b6a46`, `06e6ccc`, `e3df955`, `595c477`, `cb1089e`, `c605409`, `6ae00c2`, `f370f8b`, `ac95ef2`.

## 2026-12-15

- Upgraded the member terminal drawer to a structured activity stream: replaced raw ANSI-only streaming with a unified structured activity buffer and WebSocket events protocol (preserving legacy xterm/ANSI fallback), normalizing Codex, Antigravity, Grok Build, and Claude Code output into turns, reasoning, steps, diffs, plans, and replies; Conflua MCP tool calls render localized human-readable summaries with collapsible formatted JSON details alongside a live status timer, concise/all filters, raw log toggle, and Markdown rendering.
- Added base branch selection and safe cleanup for worktree channels: creating a worktree channel now supports selecting a repository base branch across HTTP API, Web, CLI, and MCP with persisted metadata (adding SQLite and PostgreSQL migrations and widening the PostgreSQL Alembic version column for reliable upgrades); deleting a worktree channel provides a read-only removal preview and tiered safeguards for directory and branch cleanup.
- Improved archived channel editing and visual alignment: archived non-default channels can now update their name and description (limiting duplicate-name checks to active channels); sidebar archived channels reuse workspace-kind icons with worktree path tooltips while keeping unread badges suppressed, and the archived footer notice matches the composer container alignment across desktop and narrow viewports.
- Refined sidebar clicks, dialogs, and task DAG styling and updated guides: clicking a sidebar agent node now opens member details and syncs composer targeting while limiting row menu toggles to non-compact viewports (removing the redundant view-details item and hiding menus in readonly mode); removed modal/sheet footer top dividers with unified spacing, kept top project tab overflow triggers hidden after pointer clicks, reflected task status colors on DAG node and parent-group borders, trimmed redundant worktree creation hints, and added wireless ADB troubleshooting and design-system guide docs.
- Restored default LAN listening with priority adapter selection and added a local Connection addresses modal: newly unconfigured hosts now enable LAN access by default and auto-select the highest-priority active network adapter (remembering manual adapter selections, falling back automatically when an adapter goes offline, and restoring the remembered adapter once back online while keeping explicitly disabled configs off); the bottom-left peer switcher adds a quick link trigger beside the local device to open a modal rendering local LAN and GATE addresses in a device-tree layout with live status, one-click copy, and a shortcut to Connection settings.
- Added member "Close session" and folder batch "Resume offline members": idle members' active sessions can now be closed directly from the member `...` menu or right-side Member details (preserving the member and its bindings, syncing offline status across linked channels, and allowing later resume); the root member folder and group folders' `...` menus support sequentially resuming offline members in tree order with a summary toast.
- Unified `...` overflow menus across the workspace and Settings and aligned detail panel actions: consolidated sidebar member nodes, project overview rows, right-side detail panel headers, and Settings → Connection → Authorization into `...` menus (with single/multi-channel confirmation dialogs before revoking authorization), aligning member, channel, group, root-folder, and task detail menus with the sidebar and main lists; clicking a sidebar member node on desktop now toggles its action menu directly and highlights the open row without member tooltips (matching mobile behavior); fixed unresponsive "Send message" actions and focus snap-back on desktop member/group menus, and made the "New task" trigger lighter in the Tasks tab.
- Made desktop status and channel labels explicit and fixed workspace layout issues: PC views in Settings → Connection, Authorization, and pending requests now display explicit online/offline labels alongside LAN/GATE tags (using spinners for probing states while keeping compact dots/icons on mobile), and replaced the About update dot with an "Update available" badge; fixed project tab focus outlines clipping text and prevented the task DAG canvas from collapsing and drifting when returning across projects during transient narrow widths.
- Added Cloudflare Web Analytics to the bilingual product portal and scoped Go Gate static-page CSP rules to allow the analytics script only on pages that include it.

Commits: `bd72cc9`, `8cef40e`, `cee9200`, `80726d8`, `d659f53`, `8bc829d`, `aae3fff`, `557f795`, `a2ae42d`, `3fcb21f`, `8b5c02f`, `b1ac5cc`, `f61a579`, `1ff2d28`, `8d5fd97`, `97cf39d`, `8ee747f`, `9f05360`, `cf03c54`.

## 2026-12-14

- Supported closing unreferenced sessions when deleting active channels: the Web delete-channel dialog now includes an option to close sessions not bound to other active channels (hidden for archived channels) with a review notice on partial failures, synced with `close_session` support across the HTTP API, Python client, CLI, and MCP.
- Added compact search results, highlighting, and context jumps in rooms: searching messages now opens a compact floating results panel with highlighted snippets, pagination, and previous/next stepping instead of replacing the main timeline; clicking "View context" jumps to the message with surrounding conversation, highlights matching keywords, and lets users load newer/older messages or return to the latest messages, with centered context jumps also applied to message references and task source links.
- Added Joined channels to member details and fixed directory displays: Member details now lists active joined channels for agent members with bound sessions (labeling the current channel, supporting click-to-switch navigation to other channels, and syncing live across channels); Edit member and project create/edit dialogs now preserve the host's original project directory display.
- Improved LAN peer IP drift handling and connection safety: devices that change or swap LAN IPs now update their saved address by device identity and automatically clean up stale LAN endpoints for peers that still have another route (such as GATE) while keeping LAN-only devices for reconnection; probes verify peer identity before sending stored credentials, and clicking a stale LAN endpoint shows a clear device-changed prompt while keeping GATE connections usable.
- Unified runtime model caching and streamlined Settings loading: member setup and Settings → Agents now share cached runtime model lists with a manual "Refresh models" button; toggling allowed models no longer re-fetches the list, and Settings loads runtime model catalogs on demand when switching to Agents and scrolling cards into view.
- Fixed Windows desktop in-app updates: resolved issues where clicking "Restart and update" closed the app without applying the update or failed when replacing installations across drives, with automatic rollback and relaunch of the previous version on failure.

Commits: `15d0abd`, `2145ef3`, `04a902b`, `07a0ff3`, `a8b90ee`, `ae281c6`, `d487859`, `3f0b47c`, `96f55ee`, `af9bc02`, `344dc9f`.

## 2026-12-13

- Added bilingual portal, same-origin documentation hosting, and a higher instance cap in Go Gate: Go Gate can now serve the bilingual product portal and help site on the same origin while keeping device pairing, remote access, and tunnel routes intact; raised the default registered-instance limit from 16 to 128 and made it configurable.
- Added in-app changelog modals and Draft release gating: Web About dialogs and the Android local Hub now render release notes in a dedicated modal instead of an inline version link; desktop and Android release workflows keep GitHub Releases in Draft mode until all platform packages and checksums are ready, preventing partial builds from triggering update prompts.
- Enabled cross-channel read-only message inspection: sessions can inspect messages in other channels via MCP and CLI without joining first, while message publishing and collaboration writes still require channel membership.
- Rewrote bilingual README and reorganized the help site into five sections: streamlined `README.md` and `README.en.md` with updated architecture diagrams, rewrote the English and Chinese VitePress guides around multi-PC interconnection and Agent Team workflows, and added bilingual diagrams, desktop/Android captures, and image preview guidance.
- Unified grouped device cards, authorization management, and mobile transitions: the desktop peer switcher, Settings → Connection, standalone Connections page, and Android local Hub now group LAN and GATE channels per device with live status probing; Authorization uses device cards with a collapsible Revoked section; desktop remote sessions preserve local appearance and language preferences and add a Return menu action; the Android shell adds transition curtains, a dark cold-launch splash screen, and co-installable debug builds.
- Improved upgrade compatibility and session selection: ignored legacy fields when loading preferences, added lossless automatic migration for remote-access pairing data (while blocking downgrades against newer schemas), and improved session discovery, sorting, search, and pagination in member setup.
- Hardened desktop updates, remote tunnels, and plugin packaging: fixed desktop updater lock deadlocks with checksum verification, enforced atomic pairing persistence and Gate rate limits, and adopted an agent-neutral plugin layout across supported clients.

Commits: `e45dcb1`, `2f61200`, `bd2265a`, `b613496`, `ee9b416`, `4dfa44b`, `1562729`, `d21157b`, `7af1f11`, `f621673`, `13f6725`, `6749279`, `b9308c1`, `1cd58df`, `255fe3a`, `390f5f1`, `161beac`, `d255960`, `3491069`, `7b9dbd1`, `922279a`, `6d64c57`, `23f5ed0`, `6ef0894`.

## 2026-12-12

- Introduced standalone device identities, device-level trust, and silent cross-channel authentication: PC hosts persist their device identity separately from user preferences, and the Android shell persists an origin-independent Keystore signing identity; once a device pairs via either LAN or GATE with a 6-digit code, switching to the other channel re-authenticates silently via challenge-response (Gate only relays exchanges and issues `HttpOnly` grant cookies without persisting keys or tokens); PC Settings → Connection → Authorization aggregates multi-channel grants per device with unified revocation across all channels; aligned routing parameters, headers, and error codes across all platforms around device identifiers, simplified the Android About update row, and updated the remote access guide.
- Unified add-device preflight probing, post-pairing persistence, and entry-aware navigation across PC, Web H5, and Android: adding a device now probes reachability before saving so offline, missing, or permission-denied targets stay in the add dialog with inline errors and never pollute the device list; new targets are persisted only after authorization, silent re-authentication, or completed pairing, cleaning up in-memory drafts and provisional state on cancel; adding from the PC chat switcher navigates directly to the device while adding from Settings → Connection stays on Settings and refreshes the list, and cancelling pairing for a new device no longer kicks the user back to the local host.
- Refined directory picking, remote menu entries, and workspace panel interactions: the host directory picker now displays and emits native raw host paths (including Windows paths) while keeping normalized browsing; remote-controlled clients now show both Help and About in the app menu; remembered the last selected room main tab per project, fixed camelCase event bindings on the member panel so add-member and related actions work reliably, suppressed Settings card focus rings on side-navigation clicks, kept agent model lists expanded while toggling selections until manually collapsed, fixed hover-then-click app menu dismissal, and synced saved peer targets with the desktop switcher.
- Fixed desktop bundle TLS verification, PostgreSQL packaging, and macOS CLI discovery: verified outbound relay, peer proxy, updater, and HTTPS client connections against the native OS trust store on macOS and Windows while bundling the PostgreSQL driver and migrations in desktop builds so PostgreSQL URLs work out of the box; hydrated `PATH` and user environment variables from the login shell on macOS desktop startup and added user-local executable fallbacks for ACP runtimes across Codex, Claude Code, Antigravity, and Grok Build; formatted persisted local preferences and runtime JSON files consistently.
- Unified remote access terminology across Web, mobile, and documentation around “GATE” and “LAN”.

Commits: `b00a2dd`, `95fa77e`, `4d264c4`, `e00b185`, `378521e`, `eb46daf`, `7e5e67b`, `e2fd690`, `b7725ac`, `7a21c8b`, `233ac22`, `a1387df`, `9372f22`, `7415582`, `3dbcb17`, `c53ecbb`, `0a1ba47`, `6d1bfac`, `70c27ba`, `33a5cdd`, `17d32e0`, `b798820`, `70b6b1a`.

## 2026-12-11

- Unified cross-platform device connections and local Hub: flattened devices and network paths into clean rows per device and network type with search and async reachability probing while keeping the same pairing flow across LAN and relay; zero-device or unreachable mobile launches land directly in Connections with concise offline notices, and desktop connection management returns to Settings → Connection with the default relay enabled.
- Added remote host directory browsing and same-directory member migration: mobile, Web, and remote-control views can browse host directories when creating or editing projects; active channels sharing a working directory support atomic member migration while preserving bound sessions across the API, CLI, MCP, and Web, alongside live channel directory broadcasts.
- Isolated mobile client settings and unified About views: mobile settings persist local preferences across gateways without affecting controlled hosts; unified About views across desktop and mobile with updater network retry tolerance, alongside desktop navigation, settings controls, and documentation updates.
- Kept desktop settings scoped to the local host while controlling a remote peer without disconnecting the active remote workspace; unified the mobile project menu and expanded a collapsed composer when selecting a member in the timeline.

Commits: `62c56cf`, `93df62b`, `0bba743`, `cc4bc1a`, `311fa2b`, `0a3e73d`, `827d705`, `341e611`, `a18dae0`, `877e4cb`, `396d078`, `ebabf75`, `aa4c69d`, `31ad7a0`, `f47bde4`, `d32ea13`, `8693898`, `227c010`, `f0d2e22`, `83cee73`, `9d204a5`.

## 2026-12-10

- Unified cross-platform connection management and client isolation: consolidated gateway and connected-device management under Connections with reachability preflight before saving new entries; switching devices or re-entering a workspace restores each device's last opened project and active channel, and removing a device clears its local caches; added standalone mobile client settings while isolating controlled PCs from local client changes; refined desktop local/remote instance state badges and active-connection address copying.
- Tightened remote pairing security and refined mobile startup: enforced a 3-minute (180-second) pairing request expiration across all transports and persisted devices only after authorization succeeds; added cold-start splash screens on Android and mobile Web that resume directly into the last workspace, alongside drag reordering for desktop project tabs.
- Added GitHub Releases-based update checks and package verification: silently checks GitHub Releases on desktop and Android and surfaces update links in menus and settings, while emitting SHA-256 checksums and supporting desktop/Android updater verification.
- Added client-local auto read aloud: desktop, mobile Web, and Android can independently enable automatic sentence-by-sentence playback of incoming agent replies in the active chat view (using Web Speech API or Android `TextToSpeech`), stopping immediately when human messages arrive, messages are sent, or context switches, with per-message replay controls.
- Synced the Android shell README, remote access and mobile guide, Settings overview, release guide, and troubleshooting documentation.

Commits: `5605caa`, `6c7baad`, `0fe7191`, `cafb8fb`, `bd262aa`, `c8ed615`, `35e31f5`, `ec4cce8`, `5c87f28`, `eff638b`, `e01cdb3`, `4cf99f6`, `68c2141`.

## 2026-12-09

- Separated remote access into Gateway and Device layers with a dedicated Connections page: desktop supports saving, switching, enabling, and disabling multiple public Gate servers with Local Network and Gateways split into separate settings cards; the Android shell manages gateway origins only with manual reload support, and both Android and Web preflight gateway reachability before switching so unreachable targets stay on the current page with inline errors; the standalone Connections page remains reachable when unpaired or revoked to switch, rename, remove, or re-pair saved devices, overflow menus replace scattered action controls, and direct access-address copying replaces QR code previews.
- Refined the mobile workspace and cross-platform controls: converted mobile channels and members into workspace tabs with a collapsible composer, touch-friendly member/group menus, safe-area padding, and an Android ADB setup guide; moved device switching to the header, displayed the active device in the settings header while disabling local settings under remote control, and stripped internal command tags from generated Claude session titles.
- Switched archived channel listing across the backend, CLI, and Web to paginated response bodies with offset pagination instead of the `X-Conflua-Total-Count` header.

Commits: `80d5e6d`, `fee14d5`, `3f45991`, `30a118c`, `31e935d`, `fa13811`, `d55791d`.

## 2026-12-08

- Redesigned cross-platform navigation, project switching, and Settings layout: unified UI terminology around “Project” and “Host” (while keeping `Room` routes and APIs compatible); replaced desktop horizontal project tabs with a single-button header switcher and overview popover supporting live name/path search, path summaries, reordering, inline edit/delete, and `Cmd/Ctrl+K`; consolidated mobile navigation into a single-row header with safe-area support and a shared bottom sheet; reorganized Settings with a back header and single-level side navigation, compact appearance/language controls, Connection sections ordered as Local Access → Remote Hosts → Authorization, and an agent model filter input that only appears when unselected models are expanded.
- Unified host switching and management across desktop, Web, and mobile: simplified the sidebar footer switcher into a clean four-column switching menu (moving rename and confirmed removal to Settings → Connection → Remote Hosts), kept a host trigger in the collapsed rail, and added a subtle remote-host indicator in the header; added persistent footer host status cards for LAN and Android sessions and direct pairing-link pasting in the Gate picker; displayed the local hostname in the peer list, defaulted unnamed Gate hosts to their instance ID, auto-filled unnamed LAN host labels on connect, and cached LAN adapter enumeration with on-demand refresh and conditional `304` polling.
- Upgraded the Android native shell for unified host management: moved to a single-layer host bookmark model with inline Gate origin configuration and host add/switch/rename/remove inside Settings → Connection (supporting LAN URLs, full Gate pairing links, or bare instance IDs); switched instances on the same Gate without recreating the Activity while preserving per-origin cookie isolation and private-LAN/HTTPS URL policies; aligned native switcher and offline pages with Web themes and English/Chinese localization; and resolved the Android device name to report pairing requests as `Conflua Android from <device>`.
- Unified the channel sidebar with the member tree layout and added an inline message image lightbox: aligned channels with the member tree baseline, full-row drag reordering, and an expandable Archived folder with guide lines; clicking loaded message images opens a centered lightbox supporting zoom, pan, double-click/pinch gestures, multi-image navigation, and mobile back-button dismissal without triggering message selection.

Commits: `dac027f`, `6334e2e`, `3b70fb2`, `454cc77`, `06ce8da`.

## 2026-12-07

- Added paired LAN direct access and desktop multi-host switching: LAN access can be enabled per network adapter and port under Connection in Settings with copyable URLs and QR codes; the desktop sidebar footer adds a host switcher menu to add hosts by selecting the connection type and pasting either a LAN URL or a Gate pairing link, remove hosts on hover, and return to the local PC with isolated caches and sessions. Revoked pairings do not automatically resend requests and must be initiated manually in the pairing modal.
- Android supports switching between Gate and LAN server addresses with per-origin WebView isolation and switching actions on the pairing and instance-picker views.
- Settings are organized into System, Connection, and Agents tabs with scroll-tracked section navigation; Connection cards provide copyable URLs and QR codes for both LAN and Gate, identify desktop pairing requests by hostname, and disable LAN access when the adapter selection is cleared.
- Improved runtime session reconciliation and diagnostics: unpersisted Codex sessions that vanish after restart show explicit recovery hints in status tooltips and member details, and model discovery failures explain CLI troubleshooting steps across runtimes; reduced polling of offline managed sessions and restored Codex subscriptions after reconnects; routed packaged Windows CLI/MCP invocations through an internal console executable and removed duplicate Antigravity MCP registration.
- Channel menus appear on hover, keyboard focus, or touch; archived channel loading/search, direct channel opens, inline task status updates, message queue operations, and menu theme saves surface failures via toast notifications.

Commits: `12b87e4`, `0b95dc4`, `5d21287`, `4a84237`, `dfe22d1`, `715d8de`, `71b5a70`, `e84c56b`, `d302bbe`, `5245af5`, `7f6d951`, `9b1ce3d`, `80b5a87`.

## 2026-12-06

- Added standalone PWA support and an Android app: Web provides a standalone manifest, app icons, and top safe-area layout; the Android app supports persistent authorization cookies, layered back-button handling for dialogs/drawers/search/terminal, and offline fallback notices; mobile adds pinch-to-zoom on the task dependency graph, an in-workspace remote instance switcher dialog, and iOS-scoped input zoom guards.
- Refined workspace loading and layout: archived channels, tasks, message queues, and skill catalogs load on demand with throttled navigation wakes and direct initial WebSocket event subscriptions; reorganized chat/task tabs, parent-grouped dependency graphs, single-row task filter bars, message search, and auto-selecting a message's sender when composer recipients are empty, while reconnecting event streams on foreground resume and locking the mobile viewport against keyboard overflow.
- Gate accepts forwarded `HTTPS`/`WSS` protocols from trusted proxies, and desktop outbound tunnels fall back to direct connections when an environment proxy fails.
- Updated application logo and site icons, and refreshed the user guide for remote access, mobile, and current workspace workflows.

Commits: `87eba9d`, `e228952`, `450ae14`, `2e49a35`, `45b9d7c`, `a9f1725`, `0f5d640`, `f70533d`, `7cbecc7`, `dec41cd`, `79a9f14`, `6094de1`, `6837f99`, `01885ba`, `9839ad1`, `bb84b65`, `5abe1c7`, `1e0effc`, `78f4847`.

## 2026-12-05

- Added remote mobile access: a desktop instance connects outbound to a standalone Go Gate proxy, and a phone browser can access it after pairing. Pairing is confirmed on the desktop, and authorized devices can be reviewed and revoked under Connection in Settings. The Gate URL can be set in Settings or through environment variables, and an instance registers automatically on its first Gate connection. The Web interface adds a remote instance switcher, pairing pages, and a mobile photo picker, with caches and drafts isolated per instance. The feature is hidden by default and must be enabled through the development configuration.
- Worktree channels are now created as readable sibling directories next to the source repository, with an optional worktree name. A new offline CLI command creates worktrees.
- Channel member management and capability discovery no longer require the caller to be a member of that channel, so they work across channels. Membership checks for session binding and collaboration routes are unchanged.
- The composer opens the `/` skill picker and `@` mentions right after Chinese punctuation, inline tags, and uploaded images, and no longer triggers inside multi-segment paths.
- Settings uses two-level navigation with agents grouped under Agents, and the display name saves automatically.
- Fixed competing ACP session launches and slow presence refresh after disconnects, and let task and group writes queue through database transactions.
- Container images now build the Web assets.

Commits: `53f1cc3`, `1e8d14e`, `1374825`, `3d8ab5d`, `1a1d405`, `6674c12`, `3d7eaf1`, `4802d26`, `fffc3e9`, `0722597`, `ce6ae2e`, `adaa4f0`, `6c4360c`, `5c6cc45`.

## 2026-12-04

- The task panel adds a read-only dependency graph view that toggles with the list view and remembers the preference. It supports pan, zoom, dependency-chain highlighting, and per-channel card dragging.
- Archived channels can be searched and browsed without changing the active channel. Archived history is read-only and can be restored or soft-deleted. The API, CLI, and MCP support archive filters and restoration.
- The composer's `/` skill suggestions trigger only at text boundaries to avoid path and template matches, hide when nothing matches, and keep editing keys available.
- When a room fails to load, only one retry prompt remains, without a duplicate error or a false empty state.

Commits: `0fd25d5`, `4d529db`, `51cf6ff`, `048e468`.

## 2026-12-03

- Web, CLI, and MCP users can create and assign channel tasks, update their status, and organize subtasks and prerequisites. The Web task view links to prerequisites and source messages. For completed or cancelled tasks with timing data, it shows the elapsed time from the first start to the latest closure.
- In the desktop app, users can browse for a workspace directory when creating or editing a room and select an agent executable in Settings. When changing a path, the system dialog opens in the directory for the current path or its nearest existing parent. The Windows desktop app also supports right-click context menus.
- Users can set their own display name in Settings and clear it to restore the default. On mobile, the menu provides access to room switching and management.
- The Web interface refreshes less often when channels are idle. Session status changes reach every channel in the room where that session is bound.
- SQLite and PostgreSQL now use a single connection URL. Deployments using custom database settings from a previous version need to update their connection configuration when upgrading. For steps, see the [migration guide](migrations/README.md).
- Server operators can adjust message and image size limits and other runtime settings in one place.
- Run `conflua --version` to check the installed CLI version.

Commits: `8ce8b7d`, `7575cf7`, `3d1e45f`, `b2d6367`, `8fce31d`, `e371f26`, `23d5b1b`, `2812782`, `0cbcf39`, `1338840`, `f556f3a`.

## 2026-12-02

- Claude Code can run as a channel member. Conflua can create, bind, and resume its sessions, deliver messages, change models, and interrupt turns.
- Resume can unarchive and load the original Codex session when the shared daemon supports unarchiving. For partial or unconfirmed results, the Web interface prompts users to refresh and check session status.
- The Conflua plugin adds the Lead skill for coordinating tasks. From the source repository, `make skill` refreshes installed plugin packages separately.
- Adopted Apache License 2.0 and bundled `LICENSE` in distributions; switched Web focus outlines to solid borders and refreshed the architecture diagram, help site, and Lead collaboration examples.

Commits: `c1d0a06`, `fc2c973`, `d858e6f`, `1eac729`, `0f0fdc2`, `45dc1e2`.

## 2026-12-01

- Added support for managed Grok Build sessions. Messages wait in Conflua while a turn is running. Existing sessions can be resumed by their original ID.
- Single-instance servers can use PostgreSQL. SQLite remains the default, and switching backends leaves existing data in the original database. See the [migration guide](migrations/README.md#postgresql-服务端).
- The Conflua plugin bundles the SpecFlow skill. Type `/` in the Web composer to open the skill picker. The send button is disabled until the message has content and recipients.
- The desktop exit dialog defaults to keeping sessions open and offers an option to close active sessions. After the app exits, CLI and MCP clients report that they should wait for it to reopen.
- Worktree channels show a branch icon with a full-path tooltip in the sidebar and channel details along with the working directory field; rendered message content restores ordered, unordered, and nested list markers.

Commits: `914e741`, `263fd6d`, `07dc33a`, `c77f326`, `fd0df82`, `dd0d8a9`, `4c68ade`.

## 2026-11-30

- The desktop app syncs the Conflua plugin to installed clients in the background and tries other loopback ports if its preferred port is unavailable. The CLI can discover a running desktop instance when no server address is configured.
- HTTPS proxy settings can be configured per runtime. Use Restart and Apply to apply changes to the shared Codex daemon.
- Exiting the desktop app or deleting a room in Web can close sessions that have no other active bindings.

Commits: `485d125`, `fa7d9aa`, `3afa057`, `6af78f0`.

## 2026-11-29

- Users can resume offline members' original sessions, rename Codex sessions, configure allowed models per runtime, and inspect read-only terminal output from member details.
- Archiving a channel can close sessions with no other channel bindings while keeping message history.

Commits: `e061807`, `5c9a939`, `2575119`, `874d2b9`, `ecd0040`.

## 2026-11-28

- Added the Antigravity ACP runtime. Codex and Antigravity members can work in the same channel, and the runtime can be selected when creating or binding a session.
- Settings use a side navigation and save changes automatically. New sessions can use a reasoning effort supported by their model.
- SQLite migrations were consolidated into a multi-runtime baseline. For databases on earlier revisions, follow the current upgrade guidance in the [migration guide](migrations/README.md#sqlite-当前基线与历史数据).

Commits: `f42187a`, `55d1a1f`, `325d2cb`, `65e6c9f`.

## 2026-11-27

- Codex sessions created by Conflua now default to full filesystem access without approval prompts. Sessions that have not been persisted and cannot be archived are recognized as not needing to be closed.
- Message sequence numbers are now assigned per channel. Upgrading does not renumber existing messages. Codex delivery headers use the channel ID and channel-local message sequence; the sequence can also be used to look up message context or reference a message in a reply.
- The Web interface consistently labels the fixed human member as “User” and shows bound Codex session names without a prefix. The new-session model picker supports keyword filtering. Selecting a group in the sidebar no longer highlights a member or “All members” at the same time. The composer can send to the selected group, while inline @ mentions list only members.
- The Web group deletion dialog uses one confirmation checkbox. Web, MCP, and the collaboration skill delete all members and subgroups by default and close their Codex sessions only if no active bindings remain. Shared sessions and message history are kept.

Commits: `c53023f`, `2e7a458`, `a392f43`.

## 2026-11-26

- The CLI keeps session creation, member creation, binding, unbinding, member deletion, and session closure separate. Web and MCP can add a member with a new or existing session in one step. Removal closes the session by default, with an option to keep it. Closing preserves session history and is blocked while the session is still bound in another channel. If an add or removal only partly succeeds, the original session can be looked up to finish the remaining operation.
- Channels support nested member groups. Members and groups can be moved by dragging in Web, and group management and tree queries are also available in CLI and MCP. A message can target both members and groups. Groups expand through all subgroups, recipients are deduplicated, and the sender is excluded. Message history retains the group names and actual recipients from the time of publication.

Commits: `67a1515`, `d6ace63`, `e747fde`.

## 2026-11-25

- A session can be created with a chosen model in the shared Codex daemon and added to the target channel as a member.
- CLI and MCP now cover more room and channel management operations, member turn interruption and model switching, batch retrieval of message updates, clearing pending deliveries for a single message, and uploading images or retrieving their URLs.
- Removed topics, subscriptions, topic templates, topic read positions, and preset roles. Publishing now requires explicit member targets. The migration at the time removed this legacy data while retaining message bodies, actual recipients, delivery records, and session bindings. For upgrades to the current version, see the [migration guide](migrations/README.md#sqlite-当前基线与历史数据).

Commits: `d71ce80`, `72404c6`, `6b96615`.

## 2026-11-24

- Preset roles and topics can be enabled or disabled separately in Settings. Disabled roles cannot be selected when adding members; disabled topics are hidden from channel navigation and new-message topic choices while their history and subscriptions are retained. New databases no longer seed roles or topics; existing settings are enabled when upgraded.
- CLI results and errors default to human-readable text. Scripts that need JSON with `requestId` and either `data` or `error` must pass `-o json`, before or after the command path.

Commits: `d50aff6`, `592efc3`.

## 2026-11-23

- Site-wide topic presets can be managed in Settings. Creating a room or channel copies only topics enabled at that time; later template edits or deletion do not change topics in existing channels.

Commit: `d7cbd5b`.

## 2026-11-20

- Added a GitHub Pages help site with onboarding, collaboration, troubleshooting, and Windows/macOS guides. The Web and desktop interfaces can open the help site.

Commits: `d6f84ba`, `f9f0b74`, `c6e4205`.

## 2026-11-19

- When adding a member, an optional role sends its prompt as a regular direct message to the new member, using the existing message and delivery flow.
- New SQLite databases use TSID resource identifiers and consistent audit timestamps stored in UTC. Older databases are not rewritten automatically. Databases at `member_roles_20261118` require a stopped-service backup of the database and image directory, followed by the offline conversion in the [migration guide](migrations/README.md); earlier versions must first be upgraded to that baseline with a compatible release.

Commits: `613f6a5`, `30d3e33`.

## 2026-11-18

- The message editor supports @ mentions alongside skill references, and a selected member can be addressed directly from the composer.
- Room and channel navigation indicate other users' new messages; member presence refreshes after a delivery receipt.
- The CLI can inspect local Codex session details, runtime status, and the daemon queue. Channels can be archived while retaining their history.

Commits: `069be46`, `3ad2fd5`, `11671dc`, `c1ebc2a`, `70383b7`, `7fc3b7a`.

## 2026-11-17

- Added desktop packages for Intel and Apple Silicon Macs.
- Room project paths preserve and allow editing the original input while runtime and channel working directories use normalized paths. The add-member picker shows active channels already joined by each candidate session, and member details show the bound Codex session name.
- Channels can be archived; candidate sessions are filtered by the channel working directory.

Commits: `bcd21e5`, `154678c`, `e8440c9`, `1e01946`, `75fa7a7`, `3441d4c`.

## 2026-11-16

- Renamed the project from Agent Relay to Conflua, including its commands, plugins, and configuration names. The default database is now `data/conflua.db`.
- When a single agent member is selected, the message composer can display and switch the model used by its Codex session.
- Messages are now delivered in the background. Transient failures are persisted and retried with backoff; delivery order is preserved for each session while other targets can continue. Uncertain results are reconciled against receipts to avoid blind resends. Delivered prompts also identify the receiving member.
- The member sidebar offers an interrupt action for busy sessions and a delete action for offline members or members whose status is unknown.
- Entering a channel shows the latest message details by default; channel details appear only when the channel is explicitly selected. Skeletons appear while rooms and messages load, and the reading position is preserved on refresh.
- Channel, member, and other dialogs automatically focus their primary input when opened.
- Database migrations were consolidated into a channel baseline, with fields added for delivery recovery. Earlier databases require the steps in the [migration guide](migrations/README.md); databases already at the channel baseline can upgrade incrementally.

Commits: `29d8b40`, `24f4c38`, `6ea5732`, `ef855a1`, `396f703`, `c5ab143`, `4564339`, `3c2772e`, `e1e8462`.

## 2026-11-15

- On narrow screens, navigation and details use drawers, the editor supports a split-pane layout for routing, and touch targets are easier to use.
- Channel "archive" was renamed to "delete": after confirmation, the channel is removed from selection while its history is retained. The default channel cannot be deleted.
- An active Codex turn can be interrupted for a member, with session status refreshed afterward.
- The last selected channel is remembered per room and restored after switching rooms or refreshing. Deleting a channel returns to the default channel.

Commits: `a49d588`, `c8bc6ba`, `d9fb388`, `9bb93db`.

## 2026-11-14

- Chat rooms now support channels: members, topics, messages, drafts, and queues are isolated by channel. A new channel can optionally create a separate Git worktree from the current commit; by default it uses the room directory.
- Existing rooms are automatically placed in the default channel after upgrading; existing services and Codex sessions are unaffected.

Commit: `ff4c31d` (migrations: `0005_channels`, `0006_channel_description`).

## 2026-11-13

- The interface supports Chinese and English, with system language, Simplified Chinese, or English configurable as the default. The About dialog displays the running version.
- System, light, and dark themes are supported; the system theme follows changes in system appearance.
- Messages support inline Skill / MCP references and images. Images can be pasted or dragged in and are visible to members in their sessions; references retain their positions and readable text when sent.
- Message drafts are saved and restored per room, including text, recipients, references, and reply context. Selecting a room restores its last unsent draft.
- Panel collapse state persists across refreshes. Sending is disabled with an explanation when content or recipients are missing, and Codex session IDs are available in details.

Commits: `b4fbc85`, `c957ac1`, `8c6445f`, `73e0033`, `6cda219`, `db039b7`, `5632ee8`, `d814c88`, `859954e`.

## 2026-11-12

- Added a Windows desktop application using WebView, sharing the same Relay service as the Web and CLI interfaces. Releases are available through GitHub Release and GitLab Release.
- Delivery is faster and more reliable: messages can be injected into an active turn, and receipts are checked again when a session is busy or input history is unavailable, without resending merely because of the wait.
- Queue entries can be removed individually by message while preserving chat messages and delivery history.
- Added a Clear button beside the chat search field. After confirmation, it soft-deletes current messages, delivery records, and unreachable members, and refreshes other clients. This requires migration to `message_deleted_20261112`.
- Consolidated SQLite schema SQL and Alembic revisions while retaining `queue_deleted_20261110`. Direct upgrades from the old `baseline_20261110` are no longer provided; see the [migration guide](migrations/README.md).

Commits: `62b7b8e`, `fb1bc75`, `3f8097a`, `b52090d`, `319337e`, `ffbd8cd`, `0e12906`, `29e5e8b`, `67599cb`, `1d09814`, `a5c0609`, `6253a4a`.

## 2026-11-11

- CLI/MCP now supports querying queues and clearing them by scope. By default, only pending Relay work is cleared; explicitly enabling `--clear-codex` / `clear_codex` also removes waiting Codex items using saved receipts and separately reports deleted, not found, rejected, unknown, and no-receipt results.
- Message queries support keyword filtering. Delivery headers include a stable message ID, sequence number, and publication time; the collaboration Skill also explains delayed messages and communication conditions.

Commit: `be8accd`.

## 2026-11-10

- Room, topic, and member details include queues scoped to each context, with refresh, pagination, clearing, and navigation to the original message. Clearing preserves messages and delivery history.
- Added message-body search and improved send shortcuts, message actions, and delivery summaries. Member aliases are preserved when session names are synchronized.
- SQLite persistence now uses explicit fields and relationship tables, resetting the schema baseline. Old databases containing whole-model JSON require the migration guide's handling steps.
- Removed the notification demo page. Development checks support `fix=1`, and `make test` runs both frontend and backend unit tests.

Commits: `ec70b12`, `3df5949`, `b24fb5a`, `f7e29d4`, `5c4037b`, `2d5d631`.

## 2026-11-09

- New rooms create product, architecture, development, and testing topics by default. Topic creation times, sidebar topic and member ordering, and room deletion with confirmation are supported.
- Added the fixed human member "You". Messages to human members appear in the room and do not enter the Codex delivery queue.
- Improved available-session selection and explanations for unavailable sessions, with continuous member status refresh. Details panels and message author names are consistent, and reference and draft routing context is preserved.
- Separated backend business rules, application services, adapters, and startup configuration, with explicit transaction boundaries for persistent events. The frontend toolchain moved to a pinned pnpm version.

Commit range: `79cca7e` to `320e437`.

## 2026-11-08

- Messages can be delivered to bound Codex sessions, with enqueue and receipt acknowledgments saved. Members can publish messages and query visible context, with history pagination and event synchronization.
- Added CLI/MCP collaboration tools sharing an HTTP client, with member identity resolved automatically from the current session. `make install` installs the CLI and Codex plugin.
- Members can choose not to subscribe to topics. Write transactions and delivery failure isolation were improved; uncertain submissions retain known facts and are not automatically resent.

Commits: `a71d186`, `e40d313`, `68d601d`.

## 2026-11-07

- Created chat rooms with topic, member, message, and routing management.
- Room and routing records are persisted in SQLite, and existing Codex sessions can be discovered and bound.
- Documented the collaboration architecture and subsequent delivery implementation plan.

Commits: `2cc4933`, `355bb46`, `cae9d90`.

## 2026-11-06

- Initialized the Agent Relay project skeleton.

Commit: `8870f57`.
