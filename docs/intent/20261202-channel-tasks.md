# Intent / 意图：频道任务管理（Task）

最后修改时间: 2026-12-02 22:57:00

## Review status / 审查状态

Draft；依据频道 `0S9AZTQ7QZX5K` 用户消息 `seq:374`、`seq:376` 起草，待用户确认后进入实施。

## Background and goals / 背景与目标

- 当前 Conflua 聚焦消息路由与投递回执，`Delivery` 仅表达消息传输事实，不能代表业务任务状态；多成员协作时，仅靠消息流难以一眼掌握“还有哪些任务、谁负责、父子拆解及前置依赖关系、当前处于什么状态”，而手工维护仓库内 Markdown 状态表又易与聊天失步或产生写冲突。
- 引入频道级核心抽象 **「任务（Task）」**，用于大模型和用户在开发过程中记录待完成任务、表达父子拆解与前置依赖（DAG）、由主责分配负责人并跟踪精简状态流转。
- 坚持 Conflua 既有设计边界：`Task` 是声明式状态事实层，与消息投递（`Delivery`）解耦；采用**主责分配模式、避免抢占**，相关分工纪律由 Skill 约定，不在后端业务逻辑中硬编码抢占锁或角色权限断言。

## Scope / 范围

- **作用域与结构**：`Task` 隶属 `Channel`（与成员、消息、队列同级），提供频道内递增短号 `seq`（便于在消息中引用如 `T#1`），支持父子层级（`parentTaskId`）与前置依赖有向无环图（`dependsOnTaskIds`，DAG）。
- **精简状态流转**：支持 5 个直观状态——`todo`（待办）、`in_progress`（进行中）、`blocked`（阻塞）、`done`（已完成）、`cancelled`（已取消）；状态之间不设僵化转移拦截，支持按需调整、重开或取消。
- **数据保留与显式清理**：任务数据与状态**不随**频道清空（`channel_clear`）、频道归档（`channel_archive`）、频道删除（`channel_delete`）或成员移除而被自动清理或改写；在 Web 页面提供显式的任务增删改、改状态、指派负责人、维护父子/依赖关系及主动清理入口。
- **客户端与协作入口**：覆盖后端领域与 SQLite/PostgreSQL 双库持久化、HTTP API、频道实时事件推送、Web 任务面板、CLI 原子命令、MCP 收敛工具，以及 `conflua` / `lead` / `specflow` 三个 Skill 的协作约定更新。
- **不在本轮范围**：Web 端图形化 DAG 视图绘制（后续单独迭代）；后台自动派单/调度器；强制抢占锁或角色权限校验；自动因任务状态变更发送定向聊天消息；与仓库 `docs/plan` 文档的自动双向同步。

## Acceptance criteria / 验收标准

- A01：后端支持在指定频道内创建、查询（列表与详情）、更新、显式删除任务；任务支持父子层级关系与多前置依赖关系，领域规则保证同频道有效引用、父子无环及依赖 DAG 无环，且不因未抢占或角色身份拒绝常规分配与状态更新。
- A02：SQLite 与 PostgreSQL 两条 SQL-first Alembic 迁移链同步升级并保持结构与 ORM 元数据对齐；频道清空、频道归档/删除及成员移除均不自动删除或改写已有任务数据与状态。
- A03：Web 频道界面提供直观的任务面板及完整操作入口（查看父子结构与依赖标签、按状态/负责人筛选、新建与编辑任务、指定或调整负责人、快捷切换状态、显式删除或清理任务），并通过现有频道事件流在多客户端间实时刷新；中英文文案一致。
- A04：CLI 提供 `conflua task ...` 原子命令（支持默认文本输出与 `-o json`），MCP 暴露收敛的高内聚 Task 工具并能通过 HTTP 客户端完成全流程操作。
- A05：`conflua`、`lead`、`specflow` 三个 Skill 同步更新，清晰约束“由主责创建与分配、避免成员自行抢占、执行者推进自己名下任务状态、Task 状态与 Delivery 事实分离、轻量小活可按需免建 Task”等协作规范。
- A06：通过 `make check`、`make test` 及必要的持久化基线检查（含 SQLite/PostgreSQL DDL 与 ORM 对齐、DAG 无环与父子层级领域单测、前端 Store/API 单测），遵循 `tests/README.md` 正向测试准入边界。

## Workload and decomposition / 工作量与拆分

按用户 `seq:376` 确认的方向拆分为 2 个顺序依赖的子任务，降低契约反复并保持前后端一次闭环：

- **T01（领域业务 + 持久化 + HTTP API + Web 页面）**：先行交付完整后端领域模型、双库迁移、仓储、事件推送、HTTP 契约及 Web 任务面板操作入口（对应 A01、A02、A03、A06）。
- **T02（MCP + CLI + Skill 完善）**：基于 T01 已接受的 HTTP 契约，补齐 `ConfluaClient`、CLI `task` 子命令、MCP 工具与 `conflua` / `lead` / `specflow` Skill 文档更新（对应 A04、A05、A06）。

## Questions and decisions / 未决问题与决定

- **2026-12-02（用户 `seq:376` 确认）**：
  - 采用主责分配模式，避免抢占；在 Skill 层约束，不在后端业务逻辑中做抢占/角色断言。
  - 使用更精简的状态流转（`todo` / `in_progress` / `blocked` / `done` / `cancelled`）。
  - Task 支持父子关系与 DAG 依赖图结构；图形化 DAG 绘制留待后续迭代。
  - 任务状态不随频道归档、删除或清空自动清理；Web 页面保留显式管理与清理入口。
  - 拆分为 2 个任务：T01（领域业务 + Web 页面）、T02（Skill 与 MCP/CLI 完善）。

## Risks and review / 风险与审查记录

- **MCP 工具数量控制**：现有 MCP 工具已较多，T02 应控制 Task 工具数量（建议收敛为 4–5 个），避免稀释模型工具选择准确率。
- **双库迁移与基线约束**：需同步维护 `migrations/sqlite` 与 `migrations/postgresql` 的增量 revision 及 `MIGRATION_HEAD` / `POSTGRESQL_MIGRATION_HEAD`，并通过 `tests/integration/test_schema_alignment.py` 对齐检查。
- **与 SpecFlow 文档分工**：需在 Skill 中明确仓库 `docs/plan` 管静态方案设计、Conflua `Task` 管频道动态执行状态，避免两边重复抄写详细文档。
- 当前状态为 `Draft`，待用户在频道确认后标记 `Accepted` 并进入实施派发。
