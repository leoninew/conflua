# Task / 子任务 T02：Skill、MCP 与 CLI 完善

最后修改时间: 2026-12-02 22:57:00

## Review status / 审查状态

Draft；待总计划获用户确认且 T01 HTTP 契约验收后启动。

## Parent and scope / 父任务与范围

- 总意图与权威总计划：[意图](../../intent/20261202-channel-tasks.md)、[总计划](../../plan/20261202-channel-tasks.md)，任务 ID：`T02`，方案修订 `R1`。
- 交付与验收：基于 T01 已接受的 HTTP 契约，完善 `ConfluaClient`、CLI `conflua task` 命令、MCP 收敛的 Task 工具，以及 `conflua` / `lead` / `specflow` 三个 Skill 与帮助文档；对应 A04、A05、A06。
- 工作范围与直接依赖：
  - 直接前置任务：T01 已审查接受的 HTTP 契约与响应结构。
  - 可写范围：
    - `src/conflua/interfaces/client.py`
    - `src/conflua/interfaces/cmds/task.py`、`src/conflua/interfaces/cli.py`
    - `src/conflua/interfaces/mcp.py`
    - `plugins/conflua/skills/conflua/SKILL.md`
    - `plugins/conflua/skills/lead/SKILL.md`、`plugins/conflua/skills/lead/references/dispatch-and-acceptance.md`
    - `plugins/conflua/skills/specflow/SKILL.md`、`plugins/conflua/skills/specflow/references/task-coordination.md`
    - `help/content/reference/cli.md`、`help/content/reference/mcp.md`（同步命令树与工具概览）
    - 相邻现有单元测试（如有）
- 技术方案与检查：
  - `ConfluaClient` 封装 `list_tasks`、`get_task`、`get_task_by_seq`、`create_task`、`update_task`、`delete_task`、`clear_tasks`。
  - CLI 提供 `conflua task list|get|create|update|delete|clear`，沿用 `--channel-id` / `CONFLUA_CHANNEL_ID`、默认可读文本与 `-o json` 规范，支持 `--task-seq` 定位任务、多值 `--depends-on` 指定前置依赖与 `--parent-task-id` 指定父任务。
  - MCP 收敛暴露 **5 个工具**：`task_list`、`task_get`、`task_create`、`task_update`、`task_delete`（支持 `task_id` 或 `task_seq` 定位，`task_update` 统一覆盖状态切换、负责人分配/清空、父任务与依赖更新、备注更新），避免工具目录膨胀。
  - Skill 协作约束落地（替代后端硬编码断言）：
    - `conflua/SKILL.md`：记录 Task 的 MCP/CLI 对照表、父子/DAG 依赖用法、Task 状态独立于消息投递及不随频道清理而清除的特性。
    - `lead/SKILL.md` & `dispatch-and-acceptance.md`：明确由主责统一建任务、设父子/依赖并显式分配 `assignee_member_id`，**严禁成员自行抢占未分配或他人名下任务**；执行者推进自己名下任务状态（`in_progress` / `blocked`），完成后发消息汇报并由主责看真实 diff 核验后标记 `done`；轻量 1–2 文件改动可按需跳过建 Task。
    - `specflow/SKILL.md` & `task-coordination.md`：明确 `docs/plan` 管静态设计契约、Conflua `Task` 管频道动态状态，二者通过任务描述中的文档路径关联，避免双源冲突。
  - 检查入口：`make check`、`make test`，以及 `make skill`（刷新本机已安装插件包用于自检）。

## Handoff and reception / 交接与接收

- 分配与授权：尚未派发，待 T01 契约验收及用户授权后启动。
- 工作区、基线和前置版本：权威工作区 `D:/SourceCodes/mywork/conflua`；派发时登记 T01 验收后的基线。
- 回报位置与渠道：执行记录写在本文件，交付后在频道 `0S9AZTQ7QZX5K` 定向汇报主责。
- 接收记录：待接收。

## Progress and submission / 进展与交付

- 进展与阻塞：待开始（等待 T01）。
- 交付：待交付。
- 版本和证据：待记录。
- 检查和验收：待运行。
- 风险与未完成项：需在最终验证阶段同步提醒用户新开 Agent 会话以加载更新后的 MCP 工具与 Skill。
