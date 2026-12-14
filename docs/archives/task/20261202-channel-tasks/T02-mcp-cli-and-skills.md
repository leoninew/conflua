# Task / 子任务 T02：Skill、MCP 与 CLI 完善

最后修改时间: 2026-12-02 23:38:00

## Review status / 审查状态

Accepted。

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

- 分配编号 `R1-T02`，以频道 `0SDHS4XH8032M` 用户消息 `seq:3` 为实施授权。后端开发负责 Client、CLI 与 MCP，架构负责 Skill 和帮助。
- 共享工作区 `D:/SourceCodes/mywork/conflua`，基线 `develop@c62e34e` 加当前 T01 HTTP 路由与 DTO。HTTP 契约见总计划执行登记。
- 回报在当前频道定向发送架构。
- 接收与交付见频道 `seq:11`、`seq:17`。

## Progress and submission / 进展与交付

- 交付已验收，包含 Client、六个 CLI 命令、五个 MCP 工具、三个 Skill 和对应帮助。版本为 `develop@c62e34e` 加共享工作区改动。
- CLI 帮助、MCP 工具注册和检查结果见[验证记录](../../verification/20261202-channel-tasks.md)。部署更新后，新开 Agent 会话加载 MCP 和 Skill。
