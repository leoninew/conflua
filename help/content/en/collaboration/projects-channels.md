# Projects, Channels & Worktrees

Each **Project** points to one folder on a host computer, and each **Channel** gives you an isolated workspace inside it. Share one folder for discussions and reviews, or turn on Git Worktree channels when multiple agents need to edit code in parallel without colliding.

## Switching & Managing Projects

- **Quick switch**: Click the **All Projects** icon next to `+` in the top bar or press `Cmd/Ctrl + K` to search by name or path, select with `↑ / ↓` and `Enter`, drag to reorder, rename, or delete inline. Use `Cmd/Ctrl + [` / `]` to cycle active channels in the current project, or press `Cmd/Ctrl + /` for the full PC shortcuts guide.
- **Picking folders**: On local desktop, Conflua opens your native OS folder picker. On mobile, Web, or while controlling a remote PC, it opens a built-in folder browser for the remote PC (and auto-fills an empty Project name from the chosen folder).
- **Open in file manager / terminal (local desktop only)**: When running inside the local desktop app (not controlling a remote PC), the `...` menu on project tabs, project overview rows, and sidebar channels (default, custom, and archived) includes **Open in file manager** and **Open in terminal** for that project or worktree folder. These entries are hidden in browsers, on mobile, and during remote control sessions.
- **Remembers where you left off**: Each device remembers its last Project, active channel, and **Chat / Tasks** tab per Project.

![Multi-project top bar, expandable Archived channel list, and New Channel dialog with Git worktree option](../../illustrations/desktop-projects-channels-en.png)

## Standard Channels vs Git Worktree Channels

Every Project comes with a non-archivable default channel. Click **Add Channel** in the sidebar to add more:

- **Standard Channel**: Shares the Project’s folder while keeping members, messages, and tasks separate—great for planning, reviews, or sub-topics.
- **Git Worktree Channel** {#git-worktree-isolation}: Check **Create Git worktree** when you want parallel code edits to stay physically isolated.
  - The Project folder must be a Git repository root; by default it starts from the main repository’s current branch (`HEAD`, without uncommitted edits), and you can pick or enter any valid local/remote **Base Branch** or ref (unknown refs fail explicitly rather than falling back to `HEAD`).
  - Optionally give it a short name (or leave blank to auto-generate). Conflua creates a sibling folder `<repo>-<slug>` next to the main repo on branch `conflua/<slug>`.
  - Worktree channels show a branch icon in the sidebar (hover for full path), and the right-hand Channel Details panel displays both **Branch** and **Base branch**. When binding an existing session here, make sure its folder matches the worktree path.
  - **Safe cleanup on delete**: Deleting a worktree channel runs a read-only preflight check first and leaves **Remove Git worktree directory** unchecked by default. Dirty worktrees (uncommitted or untracked edits) are always blocked from removal; when removing a clean directory, active sessions are closed first, merged or commit-free channel branches default to safe deletion, and unmerged branches are preserved unless you explicitly confirm force-deletion.

![Standard channel vs Git Worktree channel sibling folder isolation layout](../../illustrations/conflua-worktree-isolation-en.png)

To pre-create a matching worktree offline before adding a channel:

```bash
conflua worktree create <slug> --repo . --branch conflua/<slug> --base-branch <ref>
```

If creation status shows unconfirmed, click **Check Creation Result** instead of retrying blindly.

## Ordering, Archiving & Restoring

Drag channel rows in the sidebar to reorder them; hover or tap to open the `...` menu (default channels support **Export Markdown** and **Clear Messages**; custom channels also support Edit, Archive, and Delete, and archived channels can be exported too). Inactive channels and projects with unsent drafts show a subtle pencil indicator.

1. Switch to another channel, then click **Archive** on the channel you want to retire.
2. The dialog checks **Also close sessions not bound to other channels** by default (sessions still used in other active channels stay open). Uncheck if you want to keep them running.
3. Archived channels move into the collapsible **Archived** section at the bottom of the sidebar—searchable and read-only without leaving your active channel.
4. Click **Restore Channel** anytime to bring it back. If an active channel already uses that name, pick a new name; if a worktree folder was deleted from disk, restore the folder first.
