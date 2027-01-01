# Projects, Channels & Worktrees

Each **Project** points to one folder on a host computer, and each **Channel** gives you an isolated workspace inside it. Share one folder for discussions and reviews, or turn on Git Worktree channels when multiple agents need to edit code in parallel without colliding.

## Switching & Managing Projects

- **Quick switch**: Click the **All Projects** icon next to `+` in the top bar or press `Cmd/Ctrl + K` to search by name or path, select with `↑ / ↓` and `Enter`, drag to reorder, rename, or delete inline. Use `Cmd/Ctrl + [` / `]` to cycle active channels in the current project, or press `Cmd/Ctrl + /` for the full PC shortcuts guide.
- **Picking folders**: On local desktop, Conflua opens your native OS folder picker. On mobile, Web, or while controlling a remote PC, it opens a built-in folder browser for the remote PC (and auto-fills an empty Project name from the chosen folder).
- **PC right-click menus & local external open**: On PC, project tabs, project overview rows, and sidebar channels (default, custom, and archived; static **Archived** group header, status, and load-more placeholder rows do not open business menus) support right-click menus matching their `...` menus **without switching the active project or channel** (the target item is highlighted only). Projects include **Open in external IDE**, and channels include **Export Markdown**. When running in the local desktop app (not controlling a remote PC, browser, or mobile) with a valid folder path, they also include **Open in file manager**, **Open in terminal**, and **Open in external IDE**.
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

## Read-Only Workspace Workbench & Monaco Right-Click

The workspace workbench is strictly **read-only** (no file creation, edits, or deletion). On PC, right-click menus are available across these areas. **Quote path / location in chat** requires a writable channel, and file explorer, terminal, and external IDE entries appear only on local desktop:

- **Tab bar**: Close, close other tabs, close tabs to the right, close all tabs, refresh, toggle preview/source (or **View source file** on diffs), copy relative path, and **Quote path in chat**; local desktop adds **Open in external IDE** and **Reveal in file explorer** (disabled when a tab errored or shows a deleted diff).
- **Multi-root file tree & cross-root search results**: Roots support refresh root, collapse subdirectories, copy directory path, and local **Open in external IDE**, **Open in file explorer**, and **Open in terminal**. Subdirectories support refresh directory, copy relative path, and local explorer/terminal open. Files and search matches support open (preview/source for previewable files, plus **View diff** when changed), copy relative path, copy file name, **Quote path in chat**, and local **Open in external IDE** and **Reveal in file explorer**.
- **Git changes list**: Change root headers support refresh changes and local external IDE, explorer, and terminal open. Changed files support **View diff**, **View source file**, copy relative path, **Quote path in chat**, and local **Open in external IDE** and **Reveal in file explorer** (deleted files disable **View source file** and local reveal/external open).
- **Markdown preview**: Context-aware actions prioritize copy selection, copy code, or view full image / copy image URL, followed by view source, refresh, and local **Open in external IDE**.
- **Monaco source & diff editors**: Extends Monaco’s native menu with **Copy path and line** (`path:line` for a single line, `path#Lstart-Lend` for multi-line selections), **Quote location in chat**, and local desktop **Open current line in external IDE** (the `Original · HEAD` baseline pane in diffs offers copy/quote only, without opening the current line externally).
