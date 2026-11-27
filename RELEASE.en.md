# Changelog

Organized by Git commit date. Entries focus on product capabilities and behavioral changes, with short commit hashes listed for reference. Implementation details, tests, and release pipelines are not listed separately.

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
- Removed topics, subscriptions, topic templates, topic read positions, and preset roles. Publishing now requires explicit member targets. The upgrade removes this legacy data while retaining message bodies, actual recipients, delivery records, and session bindings. See the [migration guide](migrations/README.md#话题和角色清理迁移).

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
