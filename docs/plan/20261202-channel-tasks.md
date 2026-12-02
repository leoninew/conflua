# Plan / 计划：频道任务管理（Task）

最后修改时间: 2026-12-02 23:38:00

## Review status / 审查状态

Accepted。实施授权来自频道 `0SDHS4XH8032M` 用户消息 `seq:3`。

## Intent basis / 意图依据

- [意图](../intent/20261202-channel-tasks.md) A01–A06；频道 `0S9AZTQ7QZX5K` 用户消息 `seq:374`、`seq:376`。

## Technical decisions / 技术设计与决策

1. **领域模型与不变量（`src/conflua/domain/rooms/models/tasks.py`、`tasks.py`）**：
   - 状态枚举 `TaskStatus = Literal["todo", "in_progress", "blocked", "done", "cancelled"]`，默认 `"todo"`。
   - 领域实体 `Task`：`id`（TSID）、`roomId`、`channelId`、`seq`（频道内从 1 递增）、`parentTaskId`（可空）、`dependsOnTaskIds`（有序去重 ID 列表，表示前置依赖）、`title`（去首尾空白后 1–200 字符，禁止 `NUL`）、`description`（可选，上限 4000 字符，禁止 `NUL`）、`status`、`assigneeMemberId`（可空）、`createdByMemberId`（可空）、`note`（可选，上限 2000 字符，用于阻塞原因/交付备注，禁止 `NUL`）、`sourceMessageSeq`（可空正整数）、`createdAt`、`updatedAt`。
   - **仅校验图结构与数据完整性，不做抢占/角色断言**：
     - 父子关系：`parentTaskId` 须为同频道未删除任务，禁止自指及祖先链成环（沿 `parentTaskId` 回溯检测）。
     - DAG 前置依赖：`dependsOnTaskIds` 均须为同频道未删除任务，去重、禁止自依赖，并在完整依赖边集合上运行有向图环检测（DFS/Kahn 拓扑），成环返回明确领域冲突错误。
     - 负责人与创建人：传非空 `assigneeMemberId` 时校验其属于当前频道活跃成员（允许传 `null` 取消指派）；成员被后续移除时，已保存任务保留原 `assigneeMemberId` 记录。
     - 状态流转：允许任意合法 `TaskStatus` 间直接切换，不限制状态机跳转路径，也不拦截跨成员编辑/指派。
2. **数据表与 SQLite / PostgreSQL 双迁移链**：
   - 新增两张表，沿用 `(room_id, channel_id, ...)` 复合键与审计字段约定：
     - `tasks`：主键 `(room_id, id, channel_id)`，唯一约束 `(room_id, channel_id, seq)`，外键指向 `channels(room_id, id)`、`tasks(room_id, channel_id, parent_task_id)`、`members(room_id, channel_id, assignee_member_id)`、`members(room_id, channel_id, created_by_member_id)`；含软删除字段 `is_deleted` / `deleted_at`。
     - `task_dependencies`：主键 `(room_id, channel_id, task_id, depends_on_task_id)`，检查约束 `task_id <> depends_on_task_id`，外键分别指向 `tasks(room_id, channel_id, task_id)` 与 `tasks(room_id, channel_id, depends_on_task_id)`。
   - **迁移策略**：
     - 在 `migrations/sqlite/sql/0002_channel_tasks/01_tasks.up.sql` 与 `migrations/sqlite/versions/0002_channel_tasks.py` 新增增量 revision（`down_revision = "relax_session_runtime_20261129"`），同步更新 `MIGRATION_HEAD`。
     - 在 `migrations/postgresql/sql/0002_channel_tasks/01_tasks.up.sql` 与 `migrations/postgresql/versions/0002_channel_tasks.py` 新增增量 revision（`down_revision = "postgresql_baseline_20261201"`），同步更新 `POSTGRESQL_MIGRATION_HEAD`。
     - 同步更新 `src/conflua/infrastructure/persistence/schema/models.py`、`repositories/tasks.py` 与 `tests/integration/test_schema_alignment.py`。
3. **生命周期与删除语义**：
   - `channel_clear`、`channel_archive`、`channel_delete`、`room_delete`、`member_remove`、`member_group_delete` 均**不删除也不修改** `tasks` 表的记录与状态。
   - 显式删除单个任务（`DELETE /api/channel/{channel_id}/task/{task_id}`）：软删除目标任务（`is_deleted = 1, deleted_at = now`），物理清理 `task_dependencies` 中引用该任务的入边/出边，并将其直接子任务的 `parent_task_id` 提升为被删任务的 `parent_task_id`（避免子任务孤立或误删）。
   - 显式批量清理入口（`POST /api/channel/{channel_id}/task/clear`）：支持按状态过滤（默认仅清理 `done` 与 `cancelled`，也可显式传目标状态）批量软删除并清理其关联依赖边，供 Web 面板在用户确认后调用。
4. **事件同步与消息解耦**：
   - 任务创建、更新、删除、批量清理在同写事务中追加 `room_events(kind="task", entity_id=task_id_or_channel_id)`；**不自动创建聊天消息或触发 Agent 投递**。
   - Web 前端在 `roomEventUpdates.ts` 识别 `kind === "task"` 事件并增量/按需刷新当前频道任务列表。
5. **HTTP API 契约（T01 交付，T02 消费）**：
   - 统一挂载在 `/api/channel/{channel_id}` 前缀下：
     - `GET /api/channel/{channel_id}/task`：查询频道任务列表（支持 `status`、`assignee_member_id`、`parent_task_id`、`include_closed` 等可选过滤），返回 `{tasks: Task[]}`（按 `seq` 升序，包含每条任务的 `dependsOnTaskIds`）。
     - `GET /api/channel/{channel_id}/task/{task_id}` 与 `GET /api/channel/{channel_id}/task/by-seq/{seq}`：查询单条任务详情。
     - `POST /api/channel/{channel_id}/task`（201）：创建任务（`title`、`description?`、`parentTaskId?`、`dependsOnTaskIds?`、`status?`、`assigneeMemberId?`、`note?`、`sourceMessageSeq?`）。
     - `PATCH /api/channel/{channel_id}/task/{task_id}`：局部更新（支持修改 `title`、`description`、`status`、`assigneeMemberId` / `clearAssignee`、`parentTaskId` / `clearParent`、`dependsOnTaskIds`、`note`、`sourceMessageSeq`）。
     - `DELETE /api/channel/{channel_id}/task/{task_id}`：显式软删除单个任务并调整直接子任务父引用及依赖边。
     - `POST /api/channel/{channel_id}/task/clear`：显式批量清理指定状态任务（默认 `["done", "cancelled"]`），返回清理数量。
6. **Web 界面设计（T01，不含 DAG 图形绘制）**：
   - 在频道工作台右侧/顶栏增加轻量「任务」面板切换入口（与消息详情/队列并行，不破坏消息主时间线布局），支持：
     - 父子缩进树列表展示（含短号 `T#seq`、状态徽标、负责人名称、前置依赖标签如 `依赖 T#1` 及未完成前置提示）；
     - 顶部快捷筛选（全部 / 进行中 / 待办 / 阻塞 / 已完成 / 按负责人）与统计计数；
     - 显式操作入口：新建任务弹窗、编辑任务弹窗（含父任务下拉、前置依赖多选、负责人下拉、状态与备注）、行内快捷切换状态、单条删除确认、以及「清理已完成/已取消」确认入口。
     - 中英文 i18n 文案同步维护在 `web/src/i18n/zh-CN.ts` 与 `en.ts`。
7. **CLI / MCP 与 Skill 契约（T02）**：
   - `ConfluaClient` 补齐任务 CRUD 方法；CLI 新增 `conflua task list|get|create|update|delete|clear`（支持 `--channel-id`、`-o json` 及 `--task-seq` 定位）。
   - MCP 收敛暴露 **5 个工具**：`task_list`、`task_get`、`task_create`、`task_update`、`task_delete`（避免工具面膨胀；`task_get` / `task_update` / `task_delete` 均支持 `task_id` 或 `task_seq` 定位）。
   - Skill 更新：
     - `conflua/SKILL.md`：新增“管理频道任务”章节（MCP/CLI 对照表、父子与 DAG 依赖用法、Task 状态与 Delivery 事实分离说明）。
     - `lead/SKILL.md` 与 `dispatch-and-acceptance.md`：约定多步骤/多成员协作时由主责通过 `task_create` 拆解父子与依赖并显式指派 `assignee_member_id`，避免成员自行抢占；执行者仅更新自己名下任务状态（`in_progress` / `blocked`），交付后由主责核验真实 diff 再标记 `done`；单人小活仍可直接推进不强制建 Task。
     - `specflow/SKILL.md` 与 `task-coordination.md`：明确 `docs/plan` 承载静态方案契约、Conflua `Task` 承载频道动态状态，二者通过描述中的文档路径轻关联，避免重复维护 Markdown 状态表。

## Implementation steps / 实施步骤

1. **T01（领域业务 + 持久化 + HTTP + Web）**：完成数据库双迁移、领域模型与 DAG/树无环规则、仓储与应用服务、HTTP 路由与错误映射、Web 任务面板与操作入口，补齐后端单测、持久层对齐基线测试和前端单测。
2. **T02（CLI + MCP + Skill）**：基于 T01 冻结的 HTTP 契约，完成 `ConfluaClient`、CLI `task` 子命令、MCP 5 个 Task 工具、相关单测，并更新 `conflua` / `lead` / `specflow` 三个 Skill 与帮助文档索引。
3. **集成与验收**：合并两项成果后运行 `make check`、`make test` 与必要的持久化对齐检查，对照意图 A01–A06 完成验收记录。

## Tasks and coordination / 子任务与协调

- R1 实施工作区为 `D:/SourceCodes/mywork/conflua`。当前主责为频道 `0SDHS4XH8032M` 的架构（`0SDHS619M00GS`），负责分工、集成与验收。
- 用户消息 `seq:3` 授权实施 T01 和 T02，T02 以 T01 契约验收为前置。

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01 | [领域业务与 Web 页面](../task/20261202-channel-tasks/T01-domain-and-web.md) | 无；派发时登记工作基线 | Task 领域/DAG 校验、双库迁移、仓储、事件、HTTP API、Web 任务面板与单测；A01、A02、A03、A06 |
| T02 | [MCP、CLI 与 Skill 完善](../task/20261202-channel-tasks/T02-mcp-cli-and-skills.md) | T01 已验收的 HTTP 契约与响应结构 | `ConfluaClient`、CLI `task` 命令、MCP 工具、三个 Skill 更新与单测；A04、A05、A06 |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 架构、后端开发、前端开发、测试 | R1-T01 | `develop@c62e34e` 加共享工作区改动 | 领域、双库、HTTP 和 Web 已审查。交付见频道 `seq:12`、`seq:15`、`seq:16` |
| T02 | accepted | 后端开发、架构 | R1-T02 | `develop@c62e34e` 加共享工作区改动 | 已核对 CLI、五个 MCP 工具、Skill 和帮助。交付见频道 `seq:17` |

- T01 契约已用于 T02 接入。读写路径沿用本计划，列表缺省返回全部状态。详情、创建与更新直接返回 Task，单条删除返回 `204`，清理返回 `{clearedCount}`。创建人出自请求绑定的频道成员。主责验收各端改动与集成检查。
- 分配历史见当前频道，自用户消息 `seq:3` 起。

## Checks and review / 检查与审查记录

- 门禁入口：`make check`（`mypy src tests`、`mypy migrations`、`ruff`、`vue-tsc`、`eslint`、`prettier`）、`make test`（`pytest` 含 `tests/integration/test_schema_alignment.py` 与 `vitest`）。
- 测试边界遵循 `tests/README.md` 与 `tests/integration/README.md`：仅编写正向业务用例，新增单测聚焦领域树/DAG 无环规则、应用编排、持久化 SQL/迁移对齐与前端任务状态管理，不增加 HTTP/MCP 接口测试或端到端测试。
- 回滚安排：若需回滚数据库结构，停服并恢复迁移前备份，不使用 `alembic stamp` 绕过版本检查。
- 最终证据见[验证记录](../verification/20261202-channel-tasks.md)。
