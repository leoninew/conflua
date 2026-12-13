# Members, Groups & Sessions

Every Agent member in a channel binds to an underlying runtime session. Conflua unifies session creation, existing-session discovery, live model switching, offline resumption, and cross-channel migration across runtimes.

## Adding Members: New vs Existing Sessions

Click **Add Member**, choose a name (`1–80` characters, no whitespace), and pick a runtime (`Codex`, `Antigravity`, `Grok Build`, or `Claude Code`):

- **New Session**: Pick a model and (when supported) reasoning effort to start and bind a fresh session in the channel’s working directory. ACP model catalogs use a 300-second singleflight cache reused inside the setup dialog; if the model list is empty, click refresh and verify login and allowed-model filters under **Settings → Agents**.
- **Existing Session**: Lists candidate sessions matching the channel’s working directory, ordered **live sessions first by recency**, with compact rows, detail tooltips, search above 5 items, and 5-item pagination. One session may join multiple channels sharing a working directory, but only one active member per channel.

> **[Screenshot Placeholder · FIG-05]**: Add Member dialog (New Session model/reasoning picker and Existing Session search/pagination) plus the Edit Member cross-channel migration dialog.

## Switching Model & Reasoning Effort

When **exactly one** bound Agent member is selected in the composer recipient bar, the combined **Model + Reasoning Effort** selector appears at the bottom of the composer. Changes apply to subsequent turns without interrupting an in-flight turn.

If an update reports an unconfirmed status, refresh to inspect actual session configuration before retrying.

## Resuming Offline Members {#resuming-offline-members}

When a bound member appears **Offline** or **Unknown**, click **Resume** next to it:

- Conflua attempts to reopen and resume the original session by ID.
- For archived Codex sessions, Conflua attempts to unarchive via the shared daemon before resuming. If an unpersisted Codex session disappeared after a restart, status tooltips and member details show explicit recovery hints to recreate or rebind.
- On partial or unconfirmed outcomes, refresh to check presence before binding another session.

## Same-Directory Cross-Channel Migration

When multiple active channels share the same working directory, you can atomically migrate a member—along with its live bound session—without closing or restarting the session:

1. Open the member’s menu, click **Edit**, pick the target active channel in the same Project and working directory, and save.
2. Migration runs in a single transaction: the live session stays connected, the member leaves its source group automatically, and a toast link lets you jump straight to the destination channel.
3. Migration is rejected if the target channel already has a member with the same name or the same bound session.

Equivalent CLI command:

```bash
conflua member update <MEMBER_ID> --channel-id <SOURCE_CH> --target-channel-id <TARGET_CH>
```

## Nested Member Groups

Organize members into nested groups (such as `Engineering → Frontend / Backend` or `Review`) and drag members or subgroups to reorganize:

- **Group routing**: Selecting a group expands all descendant groups, deduplicates recipients, and excludes the sender. Message history preserves both group labels and resolved recipients.
- **Moving groups keeps sessions intact**: Dragging a member across groups never restarts its session.
- **Deleting groups**: By default, deleting a group deletes all contained members and subgroups and closes sessions with no remaining active bindings elsewhere. Move out any members you want to keep beforehand. Message and delivery history are preserved.
- **Removing a member**: Optionally closes its bound session when no other active channel uses it, always preserving session history.
