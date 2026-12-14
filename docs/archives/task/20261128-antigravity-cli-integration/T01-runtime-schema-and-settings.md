# 子任务 T01：统一多运行时抽象契约、双 Agent 结构化配置与 Codex 适配器重构
最后修改时间: 2026-11-28 14:15:00

## 审查状态

Accepted（随总计划修订 2 一并接受；待 T00 完成及后续授权后派发）。

## 父任务与权威记录

- 总意图：[docs/intent/20261128-antigravity-cli-integration.md](../../intent/20261128-antigravity-cli-integration.md)。
- 权威总计划：`D:/SourceCodes/mywork/conflua` 下 [docs/plan/20261128-antigravity-cli-integration.md](../../plan/20261128-antigravity-cli-integration.md)；任务 ID：`T01`；方案修订：`2`。

## 目标与验收

- 在 T00 的干净基线之上，建立正交清晰的多运行时抽象（`AgentRuntimeAdapter`、`ExternalQueueSupport`、`RuntimeRouter`）、冻结领域/DTO/端口契约、实现结构化双 Agent 配置（`Preferences.agents` + `AgentRuntimeConfigProvider`），并将 `CodexDriver` 重构为动态读取配置的标准运行时适配器。
- 验收归属：`A01`（业务层与仓储适配）、`A02`（后端部分）。
- 完成条件：多运行时端口与路由无空壳方法、无硬编码 `if/else` 散落；`GET/PATCH /api/preferences` 读写结构化 `agents` 校验完整；`CodexDriver` 动态应用路径与权限；后端 mypy / ruff / unit tests 全通过。

## 范围与文件

- 修改范围：
  - 领域与 DTO：`src/conflua/domain/rooms/delivery.py`、`src/conflua/application/dto/{members,delivery,preferences}.py`
  - 运行时抽象端口：`src/conflua/application/runtimes/`（新建 `__init__.py`、`ports.py`：`AgentRuntimeAdapter`、`ExternalQueueSupport`、`AgentRuntimeConfigProvider`、`CodexRuntimeConfig`、`AntigravityRuntimeConfig`）、`src/conflua/application/members/{ports,sessions}.py`、`src/conflua/application/delivery/ports.py`
  - 统一路由门面：`src/conflua/infrastructure/runtimes/`（新建 `__init__.py`、`router.py`：`RuntimeRouter` 与 `SessionRuntimeResolver`）
  - 持久化仓储：`src/conflua/infrastructure/persistence/repositories/members.py`（`session_runtime`、`session_runtimes`、`save_observation` 泛化 `activity_source`）
  - 配置与偏好：`config/config.yaml`、`src/conflua/bootstrap/{settings,preferences}.py`、`src/conflua/application/preferences/{ports,service}.py`、`src/conflua/infrastructure/preferences/store.py`、`src/conflua/interfaces/http/preferences/routes.py`
  - Codex 适配器重构：`src/conflua/infrastructure/codex/{driver,dependencies}.py`
- 非目标：不改动 SQLite 迁移（已完成于 T00）；不实现 `AntigravityRuntimeAdapter`（归 T02）；不修改 HTTP 成员/会话路由或 CLI/MCP 命令（归 T03）；不修改前端（归 T04）。

## 输入

- 依赖 T00 accepted：单一 `0001_baseline`、`Session.runtime`、`AgentRuntime`、`SubmissionMethod` 含 `"prompt"`。

## 局部技术设计

1. **正交运行时契约（`application/runtimes/ports.py`）**：
   - `AgentRuntimeAdapter`：声明所有运行时共有的会话、模型、打断、投递（`submit -> QueueReceipt | SteerReceipt | DirectReceipt`）、能力目录及 `close()` 方法；
   - `ExternalQueueSupport`：仅声明外部队列操作（`enqueue`、`delete`、`activation_candidate`、`activate`、`read_input_page`、`read_queue_page`），不污染非外部队列运行时；
   - `DeliveryDriver` 增加 `external_queue(session_id: str) -> ExternalQueueSupport | None`，令 `DeliveryService` 与 `QueueClearService` 按能力协商而非硬编码运行时判断。
2. **单一路由门面（`infrastructure/runtimes/router.py`）**：
   - `RuntimeRouter` 持有一个 `adapters: Mapping[AgentRuntime, AgentRuntimeAdapter]` 与线程安全的 `SessionRuntimeResolver`（内存缓存 + DB `session_runtime(s)` 查询 + `register(session_id, runtime)`）；
   - 同时满足 `SessionDriver`、`DeliveryDriver`、`CapabilityDriver` 端口，并提供统一的 `close()` 关闭全部已注册适配器。
3. **投递领域与 DTO 扩展**：
   - `application/dto/delivery.py` 新增 `DirectReceipt(item_id, turn_id, note=None)` 与 `DeliveryImage(media_type, path)`，`QueueRequest` 增加可选 `images: tuple[DeliveryImage, ...] = ()`；
   - `domain/rooms/delivery.py` 新增 `prompt_accepted(delivery, item_id, turn_id, at, note=None)`，将 `submitting` 直接转为 `received`（`submission_method = "prompt"`）；
   - `application/dto/members.py` 扩展 `SessionInfo`、`SessionCandidate`、`CreatedSession`、`SessionSnapshot`、`NewMemberSession`、`ExistingMemberSession`、`CreateSessionRequest`、`BindMember` 增加 `runtime: AgentRuntime = "codex"`。
4. **结构化双 Agent 配置（`Preferences.agents`）**：
   - 值对象：`CodexAgentPreferences(path, permission)`、`AntigravityAgentPreferences(path, permission)`、`AgentPreferences(codex, antigravity)`；
   - `Preferences` / `StoredPreferences` / `UpdatePreferences` 嵌套 `agents` 字段，支持仅更新某一个 Agent 或单个字段（深合并，不覆盖未传字段）；路径校验拒绝空白、NUL 与换行；
   - `bootstrap/settings.py` 增加 `AntigravitySettings`（`command: list[str] = ["agy", "acp", "--stdio"]`、`rpc_timeout: float = 30.0`）及 `PreferencesSettings` 默认值；
   - `PreferencesService` 同时实现 `AgentRuntimeConfigProvider`，动态合并静态 `Settings` 与持久化 `preferences.json`，向适配器输出不可变 `CodexRuntimeConfig` / `AntigravityRuntimeConfig`。
5. **Codex 适配器重构**：
   - `CodexDriver` 显式声明 `runtime = "codex"` 并实现 `AgentRuntimeAdapter` 与 `ExternalQueueSupport`；
   - 通过 `AgentRuntimeConfigProvider` 动态构造 `ProxyRpc` 命令（用当前 `codex.path` 替换可执行首项）和 `thread/start` 权限映射（`full-access` / `workspace-write` / `read-only`），移除硬编码 YOLO 参数；保留旧构造兼容用于既有测试。

## 实施安排

1. 定义 `application/runtimes/ports.py`、扩展 `delivery`/`members` DTO 与 `domain/rooms/delivery.py`、`MemberRepository`。
2. 实现结构化 `Preferences.agents`、`FilePreferencesStore` 深合并、`/api/preferences` 路由与 `AgentRuntimeConfigProvider`。
3. 实现 `infrastructure/runtimes/router.py`（`RuntimeRouter`）。
4. 重构 `CodexDriver` 接入动态配置与 `AgentRuntimeAdapter` / `ExternalQueueSupport`。
5. 编写单元测试覆盖 `RuntimeRouter`、`Preferences.agents` 校验与持久化、`prompt_accepted` 及 `CodexDriver` 权限映射。

## 检查与风险

- 检查命令：`uv run --locked mypy src tests`、`uv run --locked ruff check .`、`uv run --locked pytest tests/unit`。
- 风险：`UpdatePreferences` 嵌套局部更新须在校验层拒绝空 `agents: {}` 或非法路径，并保持对只传 `language`/`theme` 的既有请求完全向后兼容。

## 交接依据

- 协议入口：`C:/Users/leon/.gemini/config/plugins/specflow/skills/specflow/SKILL.md` 及 `references/task-coordination.md`。
- 分配与授权：总计划修订 2 执行登记表 `T01-20261128-main-01`；用户 2026-11-28 指令授权提交 T00 后进入后续开发。
- 工作区与基线：`D:/SourceCodes/mywork/conflua`，基线提交 `65e6c9f`（T00 已接受并提交）。
- 可写回报位置：`docs/task/20261128-antigravity-cli-integration/T01-runtime-schema-and-settings.md`。

## 接收与进展

- 接收：2026-11-28 14:18:00，执行者：主会话，编号 `T01-20261128-main-01`，方案修订 2，基线 `65e6c9f`，前置 T00 已接受并提交，核对通过。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-28 14:18:00 | `T01-20261128-main-01` / 主会话 | 接收 T01 并开始实现多运行时抽象、结构化双 Agent 配置与 Codex 动态配置。 | 本文 |

## 交付与审查

- 交付：无。
- 实际变更与范围偏差：无。
- 验收：无。
- 版本：无。
- 检查与修复：无。
- 未完成项与风险：无。
