# Task / 子任务 T01：领域业务与 Web 页面实现

最后修改时间: 2026-12-02 22:57:00

## Review status / 审查状态

Draft；待总计划获用户确认后启动。

## Parent and scope / 父任务与范围

- 总意图与权威总计划：[意图](../../intent/20261202-channel-tasks.md)、[总计划](../../plan/20261202-channel-tasks.md)，任务 ID：`T01`，方案修订 `R1`。
- 交付与验收：完成 Task 领域规则、SQLite/PostgreSQL 双库迁移、仓储与频道事件推送、HTTP API 及 Web 任务面板操作入口；对应 A01、A02、A03、A06。
- 工作范围与直接依赖：
  - 直接前置任务：无。
  - 后端可写范围：
    - `migrations/sqlite/sql/0002_channel_tasks/`、`migrations/sqlite/versions/0002_channel_tasks.py`
    - `migrations/postgresql/sql/0002_channel_tasks/`、`migrations/postgresql/versions/0002_channel_tasks.py`
    - `src/conflua/domain/rooms/models/tasks.py`、`src/conflua/domain/rooms/models/__init__.py`、`src/conflua/domain/rooms/tasks.py`、`src/conflua/domain/rooms/errors.py`
    - `src/conflua/application/dto/tasks.py`、`src/conflua/application/tasks/`、`src/conflua/application/persistence.py`
    - `src/conflua/infrastructure/persistence/migrations.py`、`schema/models.py`、`repositories/tasks.py`、`dependencies.py`
    - `src/conflua/interfaces/http/tasks/`、`src/conflua/interfaces/http/routes.py`、`src/conflua/interfaces/http/exception_handlers.py`、`src/conflua/bootstrap/dependencies.py`
    - 相关后端单元测试与 `tests/integration/test_schema_alignment.py` / `test_repository_sql.py`
  - 前端可写范围：
    - `web/src/services/taskApi.ts`（或并入 `roomApi.ts`）、`web/src/stores/tasks.ts`
    - `web/src/domains/room/` 任务面板组件、弹窗组件、`roomEventUpdates.ts` 及工作台集成入口
    - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
    - `web/tests/` 中对应的任务状态与 API 单测
  - 不修改：`src/conflua/interfaces/cli.py`、`src/conflua/interfaces/cmds/`、`src/conflua/interfaces/mcp.py`、`src/conflua/interfaces/client.py`、`plugins/conflua/skills/`（留给 T02）。
- 技术方案与检查：
  - 领域层实现父子层级无环检测与 `task_dependencies` 有向无环图（DAG）环检测；允许任意合法状态（`todo` / `in_progress` / `blocked` / `done` / `cancelled`）流转及负责人调整，不做抢占锁或角色权限断言。
  - 确保 `channel_clear`、`channel_archive`、`channel_delete`、`room_delete`、`member_remove` 均不删除或修改任务记录；显式删除单任务时清理其关联依赖边并将直接子任务父级提升为被删任务的 `parentTaskId`；提供显式批量清理接口（默认清理 `done` / `cancelled`）。
  - 写入同事务记录 `room_events(kind="task", ...)`，不自动发消息；Web 消费 `kind === "task"` 事件刷新任务列表，展示父子缩进树与依赖标签，提供新建、编辑、改状态、指派负责人、删除与清理确认入口（一期不绘制图形化 DAG）。
  - 检查入口：`make check`、`make test`（遵循 `tests/README.md` 正向测试准入边界）。

## Handoff and reception / 交接与接收

- 分配与授权：尚未派发，待用户确认方案并授权实施。
- 工作区、基线和前置版本：权威工作区 `D:/SourceCodes/mywork/conflua`；派发时登记实际 HEAD 基线。
- 回报位置与渠道：执行记录写在本文件，交付后在频道 `0S9AZTQ7QZX5K` 定向汇报主责并附上冻结的 HTTP 请求/响应契约摘要供 T02 使用。
- 接收记录：待接收。

## Progress and submission / 进展与交付

- 进展与阻塞：待开始。
- 交付：待交付。
- 版本和证据：待记录。
- 检查和验收：待运行。
- 风险与未完成项：DAG 图形绘制明确后置，不在本任务交付。
