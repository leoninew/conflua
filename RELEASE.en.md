# Changelog

Organized by Git commit date. Entries focus on product capabilities and behavioral changes, with short commit hashes listed for reference. Implementation details, tests, and release pipelines are not listed separately.

## 2026-12-10

- Refined cross-platform connection management and added standalone mobile client settings: kept a persistent Connections (`/connections`) button in the mobile workspace header (while desktop uses the sidebar footer and Settings) with Gateways on top, Connected Devices filtered by the active gateway below, and scope-aware return to the workspace; preserved stable ordering for both gateway and connected-device lists on switch, kept unnamed LAN gateways labeled as `host:port` decoupled from target hostnames, required reachability preflight before saving newly added gateways or remote devices so unreachable entries are rejected without being persisted, and simplified add-gateway and add-device dialogs to Cancel and Save actions only; switching to a LAN gateway opens the chat room in one step while switching to a public Gate gateway lands back on Connections to choose a device; switching devices or re-entering the workspace now restores each device's last opened project and active channel, and removing a remote device clears its scoped local caches; mobile clients can open standalone Client Settings (`/client-settings`) from the Connections header gear to configure local appearance, language, default device name, GitHub, and About without writing back to the controlled PC, while the gear menu inside a remote-controlled workspace is restricted to local appearance and About with remote system settings blocked.
- Improved mobile cold launch and UI polish: added branded cold-start splash screens on Android and mobile Web that dismiss once the first view is ready, resuming directly into the last workspace instead of forcing a device-picker redirect; creating a channel on mobile opens the Members tab automatically; desktop project tabs support drag reordering; and badges, cards, typography, shadows, and light/dark themes were unified across views.
- Tightened remote pairing security and notifications: enforced a 3-minute (180-second) maximum lifetime for pairing requests across the desktop backend, LAN direct mode, and Go Gate with automatic expiry cleanup; persisted remote devices to Connected Devices only after pairing succeeds; removed confirmation codes from the desktop top pairing banner and added local dismissal without cancelling pending requests; refined pending pairing approval items in Settings into a clean single-row layout with non-wrapping expiry countdowns; and simplified the pairing view with a read-only target device field and device-name submission.
- Added GitHub Releases-based in-app updates for desktop and Android: silently checks GitHub Releases after startup and displays non-intrusive update badges on the app menu, About dialog, Settings → General → App updates, and mobile Client Settings (with manual check, release notes, and GitHub Releases fallback, without interrupting active sessions or modifying controlled PCs); supports user-triggered downloads with live progress and cancellation, verified via SHA-256 checksums and package checks (ZIP structure on desktop, package name and `versionCode` on Android); on writable desktop installs, Restart and update notifies active sessions offline, exits, and swaps the app via an external script with automatic rollback on failure (falling back to opening the download folder on read-only directories, macOS App Translocation, or source runs), while Android prompts for unknown-source install permission and launches the system package installer through `FileProvider`.
- Added client-local auto read aloud for agent messages: added an Enable auto read aloud option in desktop Settings → General and mobile Client Settings (`/client-settings`) (disabled by default, stored locally per client without writing back to controlled PCs); when enabled, new agent messages arriving in the active, visible chat tab are stripped of code blocks, Markdown syntax, and URLs and queued sentence by sentence via the Web Speech API on desktop/mobile Web or native `TextToSpeech` on Android, stopping immediately when disabled or when switching projects, channels, devices, or leaving the room; removed the message bubble info icon and replaced it with a speaker toggle when auto read aloud is enabled to play or stop individual messages.
- Synced the Android shell README, remote access and mobile guide, Settings group overview, release guide, and troubleshooting documentation.

Commits: `5605caa`, `6c7baad`, `0fe7191`, `cafb8fb`, `bd262aa`, `c8ed615`, `35e31f5`, `ec4cce8`, `5c87f28`, `eff638b`.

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
