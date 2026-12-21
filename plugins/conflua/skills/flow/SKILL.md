---
name: flow
description: 按 Intent → Plan → Implementation → Verification 四阶段规范推进变更，维护仓库工程文档，并与 Conflua 频道任务和 Lead 协作配合完成拆解、实施与验收。
---

# Flow 工程规范流

按 **Intent → Plan → Implementation → Verification** 四阶段推进中大型、跨模块或需要正式留痕的变更。用户掌控阶段授权；进入下一阶段时将已接受的前置文档状态标为 `Accepted`。用户授权连续推进时沿用授权，并如实记录实际结果、检查证据与剩余风险。

## 与同插件 Skill 的分工

- [Conflua](../conflua/SKILL.md)：频道、成员、会话、消息与任务的 MCP/CLI 原语。
- [Lead](../lead/SKILL.md)：多角色拉人、频道派发、现场解冲突与真实 diff 验收。
- [Check](../check/SKILL.md)：多语言质量门禁运行与排障，用于 Implementation 与 Verification 阶段核验。
- [Commit](../commit/SKILL.md)：获用户明确授权后，基于最终暂存 diff 生成规范 commit message 并提交。
- **Flow（本 Skill）**：四阶段变更文档契约与验收闭环；单人可直接执行，多成员协作时配合 Lead 一起使用。

## 仓库记录与生成脚本

同一变更使用 `<yyyymmdd>-<feature>` 标识（如 `20261221-report-export`），一级标题下写 `最后修改时间: <yyyy-MM-dd HH:mm:ss>`，正文以中文为主。文档审查状态统一使用 `Draft` / `Accepted`。

在对应阶段获授权后运行[文档生成脚本](scripts/create_document.py)（用当前加载的 `flow` skill 实际目录替换 `<skill目录>`；默认以当前目录为项目根，可用 `--project "<项目目录>"` 指定，或用 `--template "<模板路径>"` 指定定制模板）：

```bash
python "<skill目录>/scripts/create_document.py" intent 20261221-report-export
python "<skill目录>/scripts/create_document.py" plan 20261221-report-export
python "<skill目录>/scripts/create_document.py" task 20261221-report-export --task-id T01 --topic export-worker
python "<skill目录>/scripts/create_document.py" verification 20261221-report-export
```

功能名和任务主题使用小写字母、数字和连字符，子任务 ID 使用字母和数字（如 `T01`）。已有文档原样保留，继续工作时直接更新。

| 记录 | 仓库内路径 | 模板 |
| --- | --- | --- |
| 意图 | `docs/intent/<yyyymmdd>-<feature>.md` | [意图](template/intent.md) |
| 计划 | `docs/plan/<yyyymmdd>-<feature>.md` | [计划](template/plan.md) |
| 子任务（需拆分时） | `docs/task/<yyyymmdd>-<feature>/<task-id>-<topic>.md` | [子任务](template/task.md) |
| 验证 | `docs/verification/<yyyymmdd>-<feature>.md` | [验证](template/verification.md) |

- 轻量或单模块变更仅需 `intent`、`plan`、`verification` 三份文档；多模块并行或需独立审查时按需拆分 `docs/task/` 子任务文档。
- 仓库历史遗留的 `docs/spec` 或早期文档保持原样，无需回改。

## 四个阶段

1. **Intent（意图）**：厘清背景、目标、范围边界、可核对的验收标准（`A01`…）以及是否需要拆分。先解决会改变范围或验收口径的未决问题。
2. **Plan（计划）**：写清技术决策、文件范围、实施步骤、依赖顺序、检查入口与风险回退；拆分时在总计划列明子任务文档、直接前置依赖、可写文件边界与集成责任（无自依赖、无环）。总计划获 `Accepted` 时同步接受其覆盖的子任务方案。
3. **Implementation（实施）**：核对已接受方案、当前工作区与代码基线后按范围实施；按 [Check](../check/SKILL.md) 与项目质量门禁检查改动，在对应任务文档或总计划记录实际 diff 范围、检查命令与结果、未运行项及风险。发现范围、接口或依赖变化时及时同步主责或用户，避免带错推进。
4. **Verification（验证）**：对照意图与计划逐条核对真实 diff、子任务集成与验收证据（`A01`…），修正范围内偏差并复验；在验证文档如实记录命令结果、剩余风险与待决策项。Git 提交或发布仅按用户明确授权执行（提交时配合 [Commit](../commit/SKILL.md)）。

## 与 Conflua 频道任务协作

在 Conflua 频道中工作时，保持 **静态文档与动态任务单一真源**，不重复维护两套状态：

- **静态方案与证据留在仓库**：`docs/intent`、`docs/plan`、`docs/task`、`docs/verification` 记录目标、文件边界、前置依赖、检查命令和实测证据。
- **动态指派与实时状态留在频道「流程」页签（Task）**：用 `task_create` / `task_update` 维护负责人、`parent_task_id`、`depends_on_task_ids` 与实时状态（`todo` / `in_progress` / `blocked` / `done` / `cancelled`），在任务描述中直接关联文档路径和子任务号（如 `T01`）。执行者推进自己名下任务状态并在完成后通过 `message_publish` 回报主责，主责审查真实 diff 并验收后置为 `done`。
- **上游变更与改派**：方案修订或上游交付变化时，先更新总计划并暂停受影响的下游派发，同步受影响成员后再继续。多成员编排、Worktree 隔离与 diff 审查细则见 [Lead](../lead/SKILL.md)。
