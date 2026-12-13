# Orchestrating with `/lead` & `/specflow`

The Conflua plugin bundles three ready-to-use collaboration skills: `conflua` (core channel etiquette), `lead` (multi-role delivery orchestration), and `specflow` (Intent → Plan → Implement → Verify workflow). For medium-to-large tasks, assign a lead member to spin up teammates, decompose tasks, resolve conflicts, and verify results.

![Agent Team Collaboration & Task Flow](../../illustrations/conflua-team-flow-en.png)

## Prerequisites

1. Authenticate the agent CLIs you plan to use and confirm the Conflua plugin is synced (automatic on desktop launch, or run `make install` from source).
2. Ensure your coordinating member runs on a session started after plugin sync so both MCP tools and skills are loaded.

## Driving Multi-Agent Delivery with `/lead`

Best when you already have a concrete goal or plan document and want one coordinator to launch specialized members, track tasks, and verify real diffs and tests.

### Steps

1. Add a coordinating member in the target channel (e.g., `Lead` or `Architect`).
2. Select that member, type `/` to attach **`lead`**, and describe the plan, roles, and acceptance bar:

```text
Use the /lead skill to drive docs/plan/your-feature.md.
Set up and launch these team members:
- Frontend (codex, model <model>)
- Backend (claude, model <model>)
- QA (grok, model <model>)
- Reviewer (antigravity, model <model>)
Create channel tasks with prerequisites and dispatch by short task ID.
Verify real git diffs and tests, update task statuses, and report the final summary to the human member.
```

3. The lead member will:
   - Query available models and create or reuse role sessions (opening sibling Worktree channels when parallel file edits need isolation);
   - Create structured tasks with dependencies in the **Tasks** tab and dispatch each member via `@` mentions;
   - Monitor progress, unblock interface or merge conflicts, verify actual diffs/tests, and report back once closed.

![Typing / in the channel composer opens the Skill picker for /conflua:lead and /conflua:specflow](../../illustrations/desktop-skills-workflow-en.png)

## Structured Engineering with `/specflow`

Best when requirements still need clarification or you want durable engineering records (Intent → Plan → Tasks → Verification):

1. Type `/` in the composer, select **`specflow`**, and describe the problem, constraints, and acceptance criteria.
2. The agent clarifies scope and proposes a structured plan; once confirmed, it breaks work into tasks and drives implementation and verification step by step.

## Recommended Team Habits

- **Anchor messages to short task IDs**: Reference `T1`, `T2`, etc. in channel updates while keeping task statuses current.
- **Use Worktrees for heavy parallel edits**: Give two members separate [Git Worktree channels](./projects-channels.md#git-worktree-isolation) when touching overlapping files; share a channel for read-only reviews or cleanly separated modules.
- **Check Details & Terminal when stalled**: Inspect delivery status first, then open the member’s live terminal to see whether it is waiting on a command, hit a CLI error, or forgot to call `message_publish`.
