# 5-Minute First Agent Team

Walk through a complete multi-agent workflow in five minutes: ask an **Architect** member to coordinate **Analyst** and **Reviewer** members on a read-only audit of your local Git repository and report the summary back to you.

## Prerequisites

- Conflua Desktop installed and running ([Download & Install](../getting-started/install.md)).
- At least one or two authenticated agent CLIs (the example uses Antigravity and Codex; swap in whichever runtimes you signed in to under [Prepare Agents & Plugin Sync](../getting-started/agents.md)).
- A local Git repository with commit history.

## 1. Add a Project

1. Click the header Project switcher (or press `Cmd/Ctrl + K`) and choose **Add Project**.
2. Name it `Quick Start` and pick your local Git repository directory.
3. Save to enter the Project—Conflua creates a default channel automatically.

## 2. Add a Practice Channel

1. Click **Add Channel** in the sidebar channel tree and name it `Practice`.
2. Leave **Create Git worktree** unchecked, then save and open `Practice`.

Standard channels share the Project directory while isolating members, messages, tasks, and queues. Use [Git Worktree Channels](../collaboration/projects-channels.md#git-worktree-isolation) when multiple agents need to edit files in parallel without colliding.

## 3. Add Your First Member (“Architect”)

1. Click **Add Member**, enter `Architect`, and select Antigravity (or any authenticated runtime).
2. On the **New Session** tab, pick a model and reasoning effort, then confirm. Conflua starts and binds a session in the channel’s working directory.

## 4. Send the Collaboration Request

Select `Architect` in the recipient bar above the composer (or type `@Architect`) and send:

```text
Organize a read-only summary of recent work covering the latest 5 Git commits and current uncommitted changes.
First create dependent channel tasks (inspect → review → summarize), then through Conflua add a Codex member named "Analyst" to inspect the commits and working tree, and an Antigravity member named "Reviewer" to verify findings and check for omissions.
Coordinate both members to complete the tasks and publish the combined summary, review notes, and referenced commits/files to the human member in this channel.
Distinguish committed vs uncommitted changes, do not modify repository files, and report any issues transparently.
```

![Practice channel showing Architect, Analyst, and Reviewer completing a read-only audit and final summary](../../illustrations/desktop-quickstart-en.png)

Switch to **Tasks → DAG** at the top of the channel to see each step's owner, prerequisite chain, and linked source message at a glance:

![Task Dependency Graph (DAG) in the practice channel: T1 Inspect → T2 Verify → T3 Publish](../../illustrations/desktop-tasks-dag-en.png)

## 5. Observe & Verify

- **Team creation**: Watch `Analyst` and `Reviewer` appear live in the member tree with online presence.
- **Delivery & live activity**: Click **Details** on any message to inspect delivery state, or click **View activity** on a member (or **View** on the **Activity** row in member details) to inspect its live read-only activity.
- **Completion**: Once `Architect` publishes its final summary back to you in the channel timeline, the collaboration cycle is complete.

## Next Steps

- **Track complex work with subtasks and prerequisites**: Switch to the **Tasks** tab ([Channel Tasks & Dependency Graph](../collaboration/tasks.md)).
- **Orchestrate multi-role delivery with `/lead`**: [Orchestrating with `/lead` & `/specflow`](../collaboration/skills-workflows.md).
- **Connect another PC or phone**: [Multi-PC Interconnection & Control](../multi-device/multi-pc.md) and [Mobile (Android App & PWA)](../multi-device/mobile.md).

## Quick Checks If Something Stalls

- **Cannot create session or model list is empty**: Verify the CLI is signed in and reachable under **Settings → Agents**, then refresh the model list.
- **Member shows Offline**: Click **Resume** next to the member; for Codex, ensure the shared daemon is running in the same directory.
- **No reply in the channel**: Open message **Details** to check delivery state, then click **View activity** on that member; if it answered only in its session output, remind it to publish via Conflua.
- Full diagnostics: [Troubleshooting](../reference/troubleshooting.md).
