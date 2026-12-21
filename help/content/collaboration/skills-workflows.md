# 使用 `/lead` 与 `/flow` 统筹团队

Conflua 插件随附五个开箱即用的协作与工程 Skill：`conflua`（基础协作规范）、`lead`（多智能体主责统筹）、`flow`（意图 → 计划 → 实施 → 验证工程规范流）、`check`（多语言质量门禁运行与治理）与 `commit`（基于最终暂存 diff 的规范提交）。对于中大型开发或研究任务，推荐由一位主责成员加载 `/lead` 或 `/flow` 来拉人、拆任务、解冲突，并在收尾阶段配合 `/check` 与 `/commit` 完成验收与提交。

![Agent Team 频道协作与任务流转](../illustrations/conflua-team-flow-zh.png)

## 前置条件

1. 已安装并登录计划调用的智能体 CLI，且 Conflua 启动时已自动同步自带插件（桌面版与源码 `make desktop-dev` / `make webapi` 均会自动同步）。
2. 负责统筹的主责成员须使用插件同步后的会话（确保已加载最新 Skill 与 Conflua MCP 工具）。

## 使用 `/lead` 统筹多智能体交付

适用场景：明确有开发计划或目标，需要把任务拆给多名不同模型/运行时的成员并行推进、盯住进度并基于真实 `git diff` 与测试验收。

### 操作步骤

1. 在目标频道中先添加一位统筹成员（例如命名为「主责」或「架构师」）。
2. 选中该成员，在输入框输入 `/` 选择 **`lead`** Skill，写清目标文档、期望团队配置和验收标准，例如：

```text
请使用 /lead skill 统筹推进任务文档 docs/plan/your-feature.md。
按中型开发任务配置并启动以下团队成员：
- 前端开发（codex，模型 <model>）
- 后端开发（claude，模型 <model>）
- 测试（grok，模型 <model>）
- 审查（antigravity，模型 <model>）
请在频道「流程」页签创建任务与前置依赖，按任务短号派发；
验收通过后更新任务状态，并向频道里的「用户」汇报交付结果与验证证据。
```

3. 主责成员会自动完成以下闭环：
   - 查询可用模型并创建/复用各角色成员会话（必要时按分工使用独立 Worktree 频道隔离改动）；
   - 在频道「流程」页签建立任务树与依赖顺序，并定向 `@` 各角色派发工作；
   - 跟踪成员活动与交付进度，现场协调接口或文件冲突；
   - 基于真实代码 diff 与测试结果执行验收，全部收口后向你汇报。

![在输入框输入 / 呼出 Skill 选择器，快速调用 /conflua:lead 与 /conflua:flow](../illustrations/desktop-skills-workflow-zh.png)

## 使用 `/flow` 做结构化变更

适用场景：需求边界还不完全清晰，或需要留下完整的「意图（Intent）→ 计划（Plan）→ 任务（Task）→ 验证（Verification）」工程文档记录。

1. 在输入框输入 `/` 选择 **`flow`** Skill，描述要解决的问题、约束和验收重点。
2. 智能体会先帮助你梳理变更意图与边界、形成可执行计划；获得你确认后，再在频道「流程」页签拆分为任务，并可配合 `/lead` 组织多成员分步实施与逐项验证。

## 使用 `/check` 与 `/commit` 做质量门禁与规范提交

- **`/check`（质量门禁与工具链治理）**：优先沿用项目既有入口（`Makefile` / `Taskfile` / `package.json` / CI 配置），默认只读执行 format、lint、typecheck、静态分析与测试，并如实汇报每条实际执行的命令与退出状态；内置 Python（`uv` / Ruff / Mypy）、前端（ESLint 9/10 / Prettier / Vue）、Go（`golangci-lint v2`）与 .NET 的工具链排障参考。
- **`/commit`（暂存与规范提交）**：严格基于最终暂存区 diff（`git diff --cached -w`）分析变更并生成 Conventional Commits 说明；仅在用户明确授权时执行 `git add` 与 `git commit`，绝不擅自推送或修改未授权范围。

## 协作习惯建议

- **用任务短号对齐进度**：让 Lead 与执行成员在消息正文写明任务短号（如 `T2 已提交，待 T4 审查`），同时维护任务状态。
- **跨目录并行再开 Worktree**：如果两位成员会修改相同目录的大量文件，优先使用 [Git Worktree 频道](./projects-channels.md#git-worktree-目录隔离) 物理隔离；如果只读审查或修改互不重叠模块，共用同一频道目录即可。
- **盯卡点看详情和活动**：如果某位成员长时间未回报，先看消息详情中的投递状态，再点「查看活动」确认是在等待工具输出、遇到登录失效还是忘了调用 `message_publish`。
