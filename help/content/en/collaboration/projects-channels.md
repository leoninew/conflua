# Projects, Channels & Worktrees

A **Project** maps to a working directory on a host PC, while **Channels** provide isolated collaboration spaces inside that Project. Combine standard channels and Git Worktree channels to run multiple parallel efforts on one repository without file collisions.

## Managing Projects

- **Fast switching**: Click the header Project switcher or press `Cmd/Ctrl + K` to open the overview popover with live name/path search, drag reordering, and inline edit/delete.
- **Picking a working directory**:
  - On local desktop, adding or editing a Project opens the native OS directory picker (reopening starts at the current path or nearest existing parent).
  - When controlling a remote PC, using mobile, or working in the browser, Conflua opens an **embedded host directory picker** that displays and emits native raw host paths (including Windows paths) and auto-fills an empty Project name from the selected folder.
- **Persistent workspace context**: Conflua remembers each device’s last opened Project and active channel, as well as the last selected main view tab (**Chat** vs **Tasks**) per Project.

> **[Screenshot Placeholder · FIG-04]**: Desktop `Cmd/Ctrl+K` Project overview popover, Add Git Worktree Channel modal, and expandable Archived channels search in the sidebar.

## Standard Channels vs Git Worktree Channels

Every Project includes a non-archivable default channel. Click **Add Channel** in the sidebar tree to add more:

### Standard Channels

- Share the Project’s working directory while isolating members, messages, tasks, and queues.
- Ideal for architecture discussions, code reviews, or sequential handoffs within the same working tree.

### Git Worktree Isolation {#git-worktree-isolation}

When multiple agents need to modify code concurrently without colliding, enable **Create Git worktree**:

1. The Project directory must be a Git repository root.
2. Optionally specify a readable **Worktree name** (`1–48` letters, digits, hyphens, or underscores; auto-generated if left blank).
3. Conflua branches from current `HEAD` (excluding uncommitted changes) and creates a **sibling directory** `<repo>-<slug>` with branch `conflua/<slug>` next to the main repository.
4. Worktree channels display a branch icon with a full-path tooltip in the sidebar and channel details. Before binding an existing session, verify its working directory matches the worktree path.

To pre-create a worktree offline using the exact same layout convention:

```bash
conflua worktree create <slug> --repo . --branch conflua/<slug>
```

If creation status is unconfirmed, click **Check Creation Result** rather than blindly retrying.

## Ordering, Actions & Archiving

Drag channel rows in the sidebar to reorder them. Hover, focus, or tap a channel row to open its `...` menu:

- **Default channel**: Supports **Clear Messages**.
- **Non-default channels**: Support **Edit**, **Archive**, **Clear Messages**, and **Delete**.

### Archiving & Restoring

1. Switch to another channel in the Project, then choose **Archive** from the target channel’s menu.
2. The confirmation dialog checks **Also close sessions not bound to other channels** by default; sessions still bound elsewhere remain open. Uncheck if you want to keep unbound sessions alive.
3. Archived channels move into the collapsible **Archived** section at the bottom of the sidebar, supporting search and paginated browsing without leaving your active channel. Archived history and tasks remain read-only.
4. Click **Restore Channel** to re-activate an archived channel. If an active channel already uses that name, rename it during restoration; if the underlying worktree folder was deleted from disk, restore the directory first.
