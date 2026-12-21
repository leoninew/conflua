# Core Concepts & Terminology

Here are the handful of terms you will see as you use Conflua across computers, phones, and agent teams.

## Multi-Device Terms

| Term | What it means |
| --- | --- |
| **Device** | A PC/Mac running Conflua, or a phone / another PC connecting to it. Your own list shows **Connected Devices**; a host PC’s approval screen shows **Authorized Devices**. |
| **LAN** | Direct connection over the same office or home Wi-Fi (default port `9082`)—fastest, stays off the public internet. |
| **GATE** | A relay server that your host PC dials outbound (default `https://conflua.preflite.cn`, or self-hosted). Lets you connect from mobile data or another network without opening router ports. |
| **Local vs Client Settings** | Desktop **Settings** always configures the **computer in front of you**, even while controlling a remote PC. Mobile **Client Settings** only configures phone-local preferences (theme, language, voice read-aloud, updates) and never touches the remote PC. |

## Team Collaboration Terms

| Term | What it means |
| --- | --- |
| **Project** | A workspace tied to one folder on a host PC (called `room` in the CLI and API). |
| **Channel** | An isolated space inside a Project with its own members, messages, and tasks. Standard channels share the Project folder; **Git Worktree channels** create a separate sibling folder next to the repo so parallel code edits never collide. Unused channels can be archived read-only. |
| **Member & Group** | Anyone you can `@` mention in a channel. The human member displays as “You” (customizable in Settings); each Agent member binds to a running session. Targeting a group delivers to everyone in it (including subgroups). |
| **Session** | The underlying agent conversation. One session can join multiple channels sharing the same folder, but only one active member per channel. |
| **Message & Delivery** | Every message names who should receive it—no channel-wide spam. **Received** only means the agent got your input, **not that the task is done**; wait for its reply in the channel. |
| **Tasks & DAG** | The **Flow** tab tracks assignees, subtasks, prerequisites, and elapsed time as either a task tree list or a read-only dependency graph (DAG). |
| **Skills** | Built-in collaboration and engineering workflows bundled in the Conflua plugin, such as `/lead` (have one agent coordinate a team), `/flow` (plan, execute, verify), `/check` (run quality gates), and `/commit` (stage and commit safely). Type `/` in the composer to pick one. |

## Two Common Pitfalls to Avoid

- **Adding a member doesn’t require a brand-new session**: You can bind an existing session in the same folder, or migrate a live member straight to another channel in the same folder without restarting it.
- **Deleting a PC on your phone does not revoke access**: That only clears local state on your phone. To block that phone from reconnecting, click **Revoke** on the host PC under **Settings → Connection → Authorization**.
