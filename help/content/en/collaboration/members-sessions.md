# Members, Groups & Sessions

Each Agent member in a channel connects to a live runtime session. You can spin up a fresh session, reuse an existing session on disk, or move an active member straight to another channel in the same folder without restarting it.

## Adding a Member: New or Existing Session

Click **Add Member**, give it a name (`1–80` characters, no spaces), and pick a runtime (`Codex`, `Antigravity`, `Grok Build`, or `Claude Code`):

- **New Session**: Pick a model and reasoning effort to start a fresh session in the channel’s working directory. If the model list is empty, click refresh and check your login and allowed-model filter under **Settings → Agents**.
- **Existing Session**: Lists sessions already running or saved in the same folder (live sessions appear first by recency, with search and pagination when there are more than 5). One session can join multiple channels sharing a folder, but only one active member per channel.

![Add Member dialog showing runtime selector, model & reasoning effort picker, and New/Existing session tabs](../../illustrations/desktop-add-member-en.png)

## Switching Model or Reasoning Effort

When **exactly one** bound Agent member is selected above the composer, a combined **Model + Reasoning Effort** picker appears below the composer. Changes apply starting from the **next turn** without interrupting an active turn.

## Resuming Offline Members & Closing Idle Sessions {#resuming-offline-members}

When a member shows **Offline** or **Unknown**, click **Resume** next to it to reconnect its original session (the `...` menu on **All Members** and any group also supports batch-resuming offline members):

- Archived Codex sessions attempt to unarchive first before resuming.
- If a Codex session was never persisted before a restart, status tooltips explain why—just add a new session or bind another available one.
- **Close an idle session without removing the member**: To free an idle agent process while keeping the member and its session binding, choose **Close session** from the member’s `...` menu or right-hand details panel (CLI: `conflua member close-session <MEMBER_ID> --channel-id <CH>`, MCP: `member_close_session`). All active channels bound to that session sync to offline and can be resumed anytime; busy members must be interrupted first.

## Moving a Member Between Same-Directory Channels

If a channel gets long and you want to move a working member into a fresh channel sharing the **same Project and folder**, you don’t need to restart its session:

1. Open the member’s menu, click **Edit**, choose the target active channel, and save.
2. The member moves with its live session still connected, leaves its old group automatically, and shows a quick jump link to the destination channel.
3. Moving is blocked if the target channel already has a member with that name or already binds that same session.

Equivalent CLI command:

```bash
conflua member update <MEMBER_ID> --channel-id <SOURCE_CH> --target-channel-id <TARGET_CH>
```

## Organizing Members into Groups

Create nested groups by role (like `Engineering → Frontend / Backend` or `QA & Review`) and drag members between groups without affecting running sessions:

- **Targeting a group**: Delivers to every member in that group and its subgroups, deduplicated and excluding yourself.
- **Deleting a group**: By default deletes all contained members and subgroups and closes sessions with no bindings elsewhere (chat history stays intact). Drag out anyone you want to keep first.
- **Removing one member**: Lets you choose whether to close its underlying session at the same time.

## PC Right-Click Menu

On PC, right-clicking human members, agent members, the **All Members** root, or any group in the sidebar opens the same actions as their `...` menus **without changing your current left-click recipient selection or filter**:

- **Human members**: View details and filter messages.
- **Agent members (active channels)**: View details, send message, view activity (when supported for non-external agents), filter messages, the same row management items as `...` (hosting-mode toggle, edit, interrupt, resume, close session, delete), plus **Copy session ID** when a session is bound.
- **All Members & groups**: View details, send message (groups only), add member, batch close all sessions, batch resume offline members, and edit/delete (groups only).
- **Archived read-only channels**: Human and agent members retain only **View details** and **Filter messages** (bound agents also keep **Copy session ID**); root and group rows retain only **View details**.
