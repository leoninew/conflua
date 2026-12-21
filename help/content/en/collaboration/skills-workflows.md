# Orchestrating with `/lead` & `/flow`

The Conflua plugin bundles five ready-to-use collaboration and engineering skills: `conflua` (core channel etiquette), `lead` (multi-role delivery orchestration), `flow` (Intent → Plan → Implement → Verify engineering workflow), `check` (multi-language quality gates), and `commit` (staged-diff conventional commits). For medium-to-large tasks, assign a lead member with `/lead` or `/flow` to spin up teammates, decompose tasks, and resolve conflicts, then close out with `/check` and `/commit`.

![Agent Team Collaboration & Task Flow](../../illustrations/conflua-team-flow-en.png)

## Prerequisites

1. Authenticate the agent CLIs you plan to use and confirm the Conflua plugin is synced (automatic on both desktop and source server launch).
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
   - Create structured tasks with dependencies in the **Flow** tab and dispatch each member via `@` mentions;
   - Monitor progress, unblock interface or merge conflicts, verify actual diffs/tests, and report back once closed.

![Typing / in the channel composer opens the Skill picker for /conflua:lead and /conflua:flow](../../illustrations/desktop-skills-workflow-en.png)

## Structured Engineering with `/flow`

Best when requirements still need clarification or you want durable engineering records (Intent → Plan → Tasks → Verification):

1. Type `/` in the composer, select **`flow`**, and describe the problem, constraints, and acceptance criteria.
2. The agent clarifies scope and proposes a structured plan; once confirmed, it breaks work into tasks in the **Flow** tab and drives implementation and verification step by step (paired with `/lead` for multi-role execution).

## Quality Gates & Safe Commits with `/check` & `/commit`

- **`/check` (Quality Gates & Toolchain Checks)**: Follows the repository’s own entrypoints (`Makefile`, `Taskfile`, `package.json`, CI) in read-only mode by default to run format, lint, typecheck, static analysis, and tests, reporting every executed command truthfully. Includes stack references for Python (`uv` / Ruff / Mypy), Web/Frontend (ESLint 9/10 / Prettier / Vue), Go (`golangci-lint v2`), and .NET.
- **`/commit` (Staged-Diff Commits)**: Generates Conventional Commit messages strictly from the final staged diff (`git diff --cached -w`), and runs `git add` / `git commit` only under explicit user authorization without ever pushing or mutating unapproved scope.

## Recommended Team Habits

- **Anchor messages to short task IDs**: Reference `T1`, `T2`, etc. in channel updates while keeping task statuses current.
- **Use Worktrees for heavy parallel edits**: Give two members separate [Git Worktree channels](./projects-channels.md#git-worktree-isolation) when touching overlapping files; share a channel for read-only reviews or cleanly separated modules.
- **Check Details & Activity when stalled**: Inspect delivery status first, then click **View activity** on the member to see whether it is waiting on a command, hit a CLI error, or forgot to call `message_publish`.
