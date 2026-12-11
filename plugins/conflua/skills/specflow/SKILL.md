---
name: specflow
description: 使用 SpecFlow 梳理变更意图、制定计划、实施和验证，按需拆分子任务，并在 Conflua 频道内派发任务、交接和审查交付。
---

# SpecFlow

按 Intent → Plan → Implementation → Verification 推进变更。用户决定阶段授权，主会话维护计划并审查交付，执行者按授权范围实施。进入后一阶段时将已获接受的前置文档标为 `Accepted`。用户要求连续推进时沿用授权，并记录实际结果和需复核的风险。

## 仓库记录

同一变更使用 `<yyyymmdd>-<feature>` 标识，例如 `20261201-report-export`。写入或更新文档时，在一级标题下记录 `最后修改时间: <yyyy-MM-dd HH:mm:ss>`，正文以中文为主。

添加文档时，在对应阶段获授权后运行[文档生成脚本](scripts/create_document.py)。用当前加载的 SpecFlow skill 的实际路径替换 `<skill目录>`。脚本默认使用当前工作目录作为项目根，可用 `--project "<项目目录>"` 指定已有目录。项目有符合契约且使用相同占位符的定制模板时，可加 `--template "<模板路径>"`。

```bash
python "<skill目录>/scripts/create_document.py" intent 20261201-report-export
python "<skill目录>/scripts/create_document.py" task 20261201-report-export --task-id T01 --topic export-worker
```

`plan` 和 `verification` 与 `intent` 用法相同。功能名和任务主题使用小写字母、数字和连字符，任务 ID 使用字母和数字。脚本默认读取插件内对应模板，按下表创建一份 UTF-8 Markdown 草稿，填入标题字段和当前本地时间，保留正文填写提示。已有文档会原样保留，继续工作时直接更新该文档。执行失败时报告原因，并检查目标路径。

| 记录 | 仓库内路径 | 模板 |
| --- | --- | --- |
| 意图 | `docs/intent/<yyyymmdd>-<feature>.md` | [意图](template/intent.md) |
| 计划 | `docs/plan/<yyyymmdd>-<feature>.md` | [计划](template/plan.md) |
| 验证 | `docs/verification/<yyyymmdd>-<feature>.md` | [验证](template/verification.md) |
| 子任务（需要拆分时） | `docs/task/<yyyymmdd>-<feature>/<task-id>-<topic>.md` | [子任务](template/task.md) |

文档与子任务方案的审查状态使用 `Draft` / `Accepted`。`docs/plan` 记录静态技术方案、任务定义、范围与验收依据。启用 Conflua 频道任务时，动态负责人和状态维护在频道 `Task`，在任务描述中引用对应方案或子任务路径。没有频道任务时可在总计划记录执行进度。小变更用意图、计划和验证三类记录。拆分后保留同一组总记录，每个子任务补一份局部方案与交付证据。历史 `docs/spec` 作为历史资料保留。

## 四个阶段

1. **Intent** 明确目标、场景、边界和可核对的验收标准。按独立交付、依赖、审查成本和共享修改风险决定是否拆分。先解决会改变范围的未决问题。
2. **Plan** 写清技术决策、文件范围、实施顺序、检查与恢复。拆分时先读[协作契约](references/task-coordination.md)，在总计划定义任务、直接依赖、集成责任及可写范围。总计划获接受时同步接受其覆盖的子任务方案，派发仍以用户授权和前置交付为准。
3. **Implementation** 核对已接受的方案、当前授权、工作区与基线。按项目现有入口检查改动，记录实际版本或 diff、运行结果、未运行项和风险。涉及范围或依赖变化时，把受影响部分交回主会话协调。
4. **Verification** 在整体验证授权范围内，对照意图和计划核对实际差异、验收证据及子任务集成。修正并复验范围内的偏差，涉及需求或方案变化时回到对应阶段。逐项记录命令和结果、风险与未完成项。交付验证结果时可附建议提交信息，Git 提交或发布按用户授权执行。

## 在 Conflua 频道协作

收到频道元数据或明确指定频道时，读同一插件内的 [Conflua 协作 skill](../conflua/SKILL.md) 核对工具和发布规则。通过 `member_catalog` 核对频道、成员身份及 `workingPath`，按需用 `member_tree` 查分配或回报对象。`workingPath` 是频道执行目录，权威计划和回报文件的位置以交接记录中可访问的实际路径为准。

- **主会话分配**：先按协作契约核对授权、依赖和写入范围，在总计划登记，再用[交接模板](template/handoff.md)组织消息。用户要求在频道派发时，定向发给已核对的执行成员，并在可用时引用原授权消息。仅要求交接稿或没有频道上下文时，交付可复制文本。
- **执行者接收与回报**：对照权威登记确认当前分配、工作区和基线，先写接收、阻塞或交付记录，再定向回报主责并引用任务派发消息。摘要包含任务 ID、分配编号、记录位置、证据和需主责处理的事项。没有频道上下文时，提供可复制回报供用户转交。
- **主会话审查**：读实际记录与可访问的差异后更新总计划。用 Conflua 投递回执核对通知是否到达会话，用接收记录和审查证据判断任务进度。发布结果未知时用原 `publication_id` 查回执。
