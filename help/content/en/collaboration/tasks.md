# Channel Tasks & Dependency Graph

When several agents work in parallel, switch to the **Flow** tab at the top of the channel to see who owns what, what depends on what, and how long each task took.

## List View & Dependency Graph (DAG)

Filter tasks by status (`All`, `Todo`, `In Progress`, `Blocked`, `Done`, `Cancelled`) and switch views in the top-right corner (your preference is remembered):

- **List View**: Indented task tree showing short IDs (`T1`, `T2`), assignees, inline status controls, elapsed time, and prerequisite tags. Any task with unfinished prerequisites is automatically marked **Blocked**. Click **+ Subtask** inline to break work down further.
- **Dependency Graph (DAG)**: Read-only visual map of tasks and dependency arrows grouped by parent task, supporting pan, zoom (pinch on mobile), fit-to-canvas, layout reset, and dependency-chain highlighting. Click any node to open its details.

![Channel Tasks list view alongside the right-hand Task Details panel](../../illustrations/desktop-tasks-list-en.png)

![Channel Tasks Dependency Graph (DAG) showing task prerequisites and source message link](../../illustrations/desktop-tasks-dag-en.png)

## PC Right-Click Menu

- **Task list rows, DAG nodes & parent group headers** (right-click **does not change** selection): In active channels, offers **View details**, **Change status** (5-state submenu: Todo, In Progress, Blocked, Done, Cancelled, with the current state checked), **New subtask**, **Edit**, **Locate source message `#seq`** (when linked), **Copy task ID** (copies `T#`), and **Delete**.
- **DAG canvas blank area**: In active channels, offers **New task**, **Fit to view**, **Reset layout** (enabled when custom node positions exist), **Zoom in**, and **Zoom out**.
- **Archived read-only channels**: Tasks retain only **View details**, **Locate source message `#seq`** (when linked), and **Copy task ID**; the DAG canvas retains only **Fit to view**, **Zoom in**, and **Zoom out**.

## Creating Tasks, Linking Messages & Dispatching

1. Click **Add Task**, enter a title, optional notes, and an **Assignee**.
2. Optionally choose a **Parent Task** (subtasks) or one or more **Prerequisites** in the same channel (Conflua prevents dependency cycles automatically).
3. Enter a **Source Message Sequence** (for example `12` for `#12`) so you can jump straight back to that discussion from task details.
4. **Important**: Creating or updating a task **does not** message the assignee automatically. Mention them in the channel with the short ID (e.g., `Start T3`) when you want them to begin.

## Elapsed Time & Cleanup

- **Automatic timing**: Completed (`done`) and cancelled (`cancelled`) tasks show total elapsed time from first start to latest close when timestamps exist.
- **Deleting & clearing**: Deleting a parent task promotes its remaining subtasks one level up so nothing is orphaned. Use the clear action (or `conflua task clear`) to bulk-delete all `done` and `cancelled` tasks.

Agents can read and update tasks via MCP or `conflua task`—see [CLI Reference](../reference/cli.md#channel-tasks) and [MCP Tools & Plugin Layout](../reference/mcp.md).
