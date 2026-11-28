# 子任务 T02：Antigravity ACP 运行时适配器与多运行时调度贯通
最后修改时间: 2026-11-28 14:15:00

## 审查状态

Accepted（随总计划修订 2 一并接受；待 T01 完成及后续授权后派发）。

## 父任务与权威记录

- 总意图：[docs/intent/20261128-antigravity-cli-integration.md](../../intent/20261128-antigravity-cli-integration.md)。
- 权威总计划：`D:/SourceCodes/mywork/conflua` 下 [docs/plan/20261128-antigravity-cli-integration.md](../../plan/20261128-antigravity-cli-integration.md)；任务 ID：`T02`；方案修订：`2`。

## 目标与验收

- 按纯传输层 / 会话状态机 / 运行时适配器三层架构实现 `infrastructure/antigravity/`（实现 `AgentRuntimeAdapter`，零空壳队列方法），贯通 `DeliveryService`、`QueueClearService`、`MemberService` 与 `bootstrap/http.py` 的多运行时装配与优雅关闭。
- 验收归属：`A03`、`A04`（托管侧）、`A05`（后端链路）、`A06`、`A08`（能力降级）。
- 完成条件：单测完整覆盖 ACP JSON-RPC 传输层、`ManagedAcpSession` steering 计数、三合一 `open_worker` 身份注入、重启懒恢复、权限映射、`DirectReceipt` 投递与 `ExternalQueueSupport` 能力探测；后端 mypy / ruff / pytest 全通过。

## 范围与文件

- 修改范围：
  - 新建 `src/conflua/infrastructure/antigravity/`：`__init__.py`、`errors.py`、`models.py`、`rpc.py`（纯 stdio JSON-RPC 2.0 客户端）、`session.py`（`ManagedAcpSession` 状态机）、`driver.py`（`AntigravityRuntimeAdapter`）、`dependencies.py`
  - 修改：`src/conflua/application/delivery/service.py`（`DirectReceipt` → `prompt_accepted`、通过 `external_queue(session_id)` 探测决定是否轮询/激活、解析 `DeliveryImage`）、`src/conflua/application/messages/service.py`（外部队列清理仅作用于支持 `ExternalQueueSupport` 的目标）、`src/conflua/application/members/service.py`（按 `runtime` 透传 `candidates`/`add_member`/`bind`/`create_session` 与 `activity_source=info.runtime`）、`src/conflua/bootstrap/http.py`（向 `RuntimeRouter` 注册 `CodexDriver` 与 `AntigravityRuntimeAdapter`，`lifespan` 统一调用 `runtime_router.close()`）
- 非目标：不修改迁移或 Preferences（归 T00/T01）；不修改 HTTP routes / CLI / MCP / Skill（归 T03）；不修改前端（归 T04）。

## 输入

- 依赖 T01 accepted：`AgentRuntimeAdapter`、`ExternalQueueSupport`、`RuntimeRouter`、`AgentRuntimeConfigProvider`、`DirectReceipt`、`DeliveryImage`、`prompt_accepted`。

## 局部技术设计

1. **纯传输层（`infrastructure/antigravity/rpc.py`）**：
   - `AcpRpcClient` 仅负责启动子进程（Windows 使用 `CREATE_NO_WINDOW`）、独立读线程解析行分隔 JSON-RPC 2.0、按 `id` 关联并发 `Future`、分发通知回调（`session/update`）与服务端请求回调（`session/request_permission`）、以及优雅关闭（关 stdin → wait → terminate → kill）。不含任何 Conflua 业务概念。
2. **单会话托管状态机（`infrastructure/antigravity/session.py`）**：
   - `ManagedAcpSession` 封装单个 `AcpRpcClient` 及其状态：
     - `open(session_id, cwd, mcp_servers, system_prompt_append, mode, model)`：统一走 `initialize` → `session/resume` → 按需 `session/set_config_option(mode)` 与 `session/set_model`；
     - `send_prompt(blocks) -> int`：发送 `session/prompt` 并将请求 `id` 加入 `pending_prompt_ids` 集合；后台回调收到对应响应后移除该 `id`；**仅当 `pending_prompt_ids` 为空时返回 `idle`，非空即 `active`**，准确处理 ACP steering 提前返回前一条 `end_turn` 的交接行为；
     - `cancel()`：空闲返回 `not_running`；忙碌发送 `session/cancel` 并等待未决 prompt 以 `cancelled` 结束；
     - 权限回调：非 `full-access` 档位收到 `session/request_permission` 时返回明确取消/拒绝响应，绝不阻塞死锁；
     - 进程异常退出时自动清空 `pending_prompt_ids` 并标记 `closed`。
3. **运行时适配器与三合一生命周期（`infrastructure/antigravity/driver.py`）**：
   - `AntigravityRuntimeAdapter` 实现 `AgentRuntimeAdapter`（不实现 `ExternalQueueSupport`）：
     - `allocate_session(cwd)` 通过轻量短连接 `session/new` → `session/close` 分配 `sessionId`；
     - 新建会话、绑定已有会话与重启后懒恢复**统一调用 `open_worker(session_id, cwd)`**，复用同一套 `conflua` MCP（`CONFLUA_SESSION_ID` + `CONFLUA_URL`）与 `systemPrompt.append` 注入逻辑；
     - 权限映射：`full-access` 启动带 `--dangerously-skip-permissions`；`sandbox-auto` 启动带 `--sandbox` 且 `mode="auto"`；`accept-edits` / `plan` 设置对应 ACP `mode`；
     - 元数据查询：`list_sessions(cwd)` 调 `session/list(cwd)` 并按 Conflua 规范路径二次校验；`list_models()` 带短 TTL 缓存；`inspect` 对重启后未加载但存在于历史中的会话回报 `idle`（可懒唤醒）；
     - 能力映射：从缓存的 `available_commands_update` 映射基础 `SkillCatalog`；`submit()` 将消息中引用的 Skill 转为 `/skill-name` 提示、将 `DeliveryImage` 转为 ACP `image` block；MCP 引用在正文保留指引，不阻塞投递。
4. **应用层无补丁适配**：
   - `DeliveryService.submit()` 识别 `DirectReceipt` 直接调用 `prompt_accepted` 落库 `received` 并触发 `request_presence`；
   - `DeliveryService.observe()` / `activate_after_submission()` 通过 `driver.external_queue(session_id)` 探测，返回 `None` 时直接跳过；
   - `bootstrap/http.py` 注入实际监听的 `conflua_base_url` 给 `AntigravityRuntimeAdapter`，确保托管子进程 MCP 精准连回当前实例。

## 实施安排

1. 实现 `infrastructure/antigravity/{errors,models,rpc,session,driver,dependencies}.py`。
2. 适配 `DeliveryService`、`QueueClearService`、`MemberService` 与 `bootstrap/http.py`。
3. 编写单元测试（使用 fake stdio ACP 进程替身测试 `rpc`、steering 交接计数、三合一 `open_worker`、cancel、set_model、懒恢复、图片块与 `DeliveryService` 能力探测）。

## 检查与风险

- 检查命令：`uv run --locked mypy src tests`、`uv run --locked ruff check .`、`uv run --locked pytest tests/unit`。
- 风险：`conflua mcp` 在开发 venv 与 PyInstaller 打包模式下的启动入口差异，通过独立 `_resolve_mcp_command()` 封装并单测覆盖两种路径。

## 交接依据

未分配（待总计划修订 2 接受及 T01 accepted 后填写）。

## 接收与进展

- 接收：未分配。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |

## 交付与审查

- 交付：无。
- 实际变更与范围偏差：无。
- 验收：无。
- 版本：无。
- 检查与修复：无。
- 未完成项与风险：无。
