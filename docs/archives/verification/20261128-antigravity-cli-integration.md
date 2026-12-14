# 验证记录：接入 Antigravity CLI（agy）实现多运行时共存协作
最后修改时间: 2026-11-28 15:02:00

## 关联文档

- 意图：[docs/intent/20261128-antigravity-cli-integration.md](../intent/20261128-antigravity-cli-integration.md)
- 计划：[docs/plan/20261128-antigravity-cli-integration.md](../plan/20261128-antigravity-cli-integration.md)
- 基线提交：`65e6c9f`（`chore(migrations): squash sqlite migrations into multi-runtime baseline`）

## 自动化质量门禁（2026-11-28）

| 检查项 | 命令 | 结果 |
| --- | --- | --- |
| Python 类型检查（含 migrations） | `uv run --locked mypy src tests migrations` | 通过（274 个文件，0 错误） |
| Python Lint | `uv run --locked ruff check .` | 通过（0 错误） |
| Python 格式检查 | `uv run --locked ruff format --check .` | 通过（519 个文件已格式化） |
| Antigravity 插件校验 | `uv run --locked python scripts/install_agy.py check` | 通过（`skills 1 · mcpServers 1`，无 Skill 截断告警；仅保留 Codex 共存 `.mcp.json` 提示） |
| 后端单元测试 | `uv run --locked pytest -q` | 通过（580 passed） |
| 后端集成测试 | `uv run --locked pytest -m integration -q tests/integration` | 通过（16 passed，含 `test_multi_runtime_coexistence.py`） |
| 前端类型检查 | `cd web && corepack pnpm run typecheck` | 通过（`vue-tsc --build` 0 错误） |
| 前端 Lint | `cd web && corepack pnpm run lint` | 通过（`eslint .` 0 错误） |
| 前端格式检查 | `cd web && corepack pnpm run format` | 通过（`prettier --check .`） |
| 前端单元测试 | `cd web && corepack pnpm run test` | 通过（39 个测试文件，268 passed） |

## 隔离真实端到端演练证据

在隔离临时目录、临时 SQLite 库、临时 `preferences.json` 与随机本地端口（`127.0.0.1:5483`）启动完整 Conflua 服务与真实 `agy acp --stdio` 托管子进程：

1. **双运行时偏好持久化**：`GET /api/preferences` 默认返回 `codex: {path: "codex", permission: "full-access"}` 与 `antigravity: {path: "agy", permission: "full-access"}`；`PATCH /api/preferences` 切换权限后持久化生效。
2. **真实模型发现**：`GET /api/session/models?runtime=antigravity` 经 `agy models` 返回 27 个实时模型且不产生脏会话。
3. **真实 `agy ↔ agy` 完整协作链路**：
   - 同频道创建真实成员 `Agy-Alpha`（`gemini-3.8-flash-high`）与 `Agy-Beta`（`gemini-3.8-flash-high`）。
   - 人类成员向 `Agy-Alpha` 发消息 → `Agy-Alpha` 经托管注入的 `conflua` MCP（携带 `CONFLUA_SESSION_ID` 与临时 `CONFLUA_URL`）调用 `member_catalog` 与 `message_publish` → 向 `Agy-Beta` 发布 `PING-FROM-ALPHA`（`seq=2`）。
   - Conflua 将 `seq=2` 投递给 `Agy-Beta`（`status=received`, `submissionMethod=prompt`, `receivedTurnId=acp-4`）→ `Agy-Beta` 收到后调用 `message_publish` 向人类成员 `用户` 回复 `PONG-FROM-BETA`（`seq=3`）。
4. **模型切换与打断**：
   - `PATCH .../member/{alpha}/model` 成功将 `Agy-Alpha` 切换至 `gemini-4-neon-high`。
   - `POST .../member/{alpha}/interrupt` 返回 `{'status': 'not_running', 'turnId': None}`（并发转向期间的活跃打断由 `tests/unit/infrastructure/antigravity/test_rpc_and_session.py` 完整覆盖）。
5. **重启懒恢复**：调用 `runtime_router.close()` 关闭全部托管 ACP worker 后向 `Agy-Beta` 发送消息 → 自动通过 `session/resume` 重建托管进程并完成回复 `RECOVERED-OK`（`seq=5`）。
6. **真实 `agy → codex` 跨运行时投递**：
   - 在同频道添加真实本机共享 daemon 的 `Codex-Gamma`（`gpt-6.2-sol`）。
   - `Agy-Beta` 调用 `message_publish` 向 `Codex-Gamma` 发送 `CROSS-PING-FROM-AGY`（`seq=7`）→ Conflua 成功投递并经真实 Codex daemon 接收确认（`status=received`, `submissionMethod=queue`, `receivedItemId=01a220f1-fe35-75e0-8808-f1a1686bb05c`, `receivedTurnId=01a220f1-f15c-7a03-aa12-a5410994fa40`）。
   - **环境边界说明**：由于本机共享 Codex daemon 全局 MCP 指向默认正式端口 `9081` 而非临时演练端口 `5483`，未在临时端口上收到 Codex 反向回发；反向 `Codex → Agy` 路径已通过 `tests/integration/test_multi_runtime_coexistence.py` 在真实 HTTP + SQLite + `RuntimeRouter` 下完整验证。
7. **资源与环境清理**：演练结束后通过 `member/remove(closeSession=true)` 关闭全部成员会话，删除临时目录，并调用 `ConversationService/DeleteConversation` 删除 2 个临时 Agy 演练会话（均返回 HTTP 200），未污染用户正式数据库或偏好文件。

## 意图验收对照（A01–A09）

- **A01（单一基线与持久化）**：已通过 `T00`（`65e6c9f`）与 `test_sqlite_database.py`、`test_multi_runtime_coexistence.py` 验证。
- **A02（双 Agent 路径与权限配置）**：已通过后端偏好单测、前端 `preferences.test.ts`、`AgentSettingsCard.vue` 与真实服务 `GET/PATCH /api/preferences` 验证。
- **A03（Agy ACP 托管驱动与无中断转向）**：已通过 `test_rpc_and_session.py`、`test_antigravity_driver.py` 与真实 ACP 演练验证。
- **A04（无冲突 MCP 身份注入与 CLI 环境变量识别）**：已通过真实 `agy ↔ agy` MCP 通信与 `test_runtime_interfaces.py` 验证。
- **A05（跨运行时共存与互发）**：已通过 `test_multi_runtime_coexistence.py` 与真实 `agy ↔ agy` + `agy → codex` 演练验证。
- **A06（会话控制与重启懒恢复）**：已通过 `member_model_update`、`member_interrupt`、`member_remove` 与 `runtime_router.close()` 懒恢复演练验证。
- **A07（Web 添加成员先选运行时与文案泛化）**：已通过 `RoomSetupDialog.vue`、`RoomPage.vue`、`MessageDetails.vue`、`roomApi.test.ts` 与 `i18n.test.ts` 验证。
- **A08（Antigravity 插件校验与 `make install` 集成）**：已通过 `plugins/conflua/{plugin.json,mcp_config.json}`、`scripts/install_agy.py` 与 `agy plugin validate` 验证。
- **A09（全仓质量门禁）**：前后端类型检查、lint、格式与全部单测/集成测试全绿。
- **A10（`T06` 新建会话推理强度与统一选择缓存）**：
  - 后端：`uv run --locked ruff format --check src tests migrations`、`uv run --locked ruff check .`、`uv run --locked mypy src tests migrations`（275 files, 0 errors）、`uv run --locked pytest`（585 passed）、`uv run --locked pytest -m integration tests/integration`（16 passed）。
  - 前端：`vue-tsc --build`（0 errors）、`eslint .`（0 errors）、`prettier --check .`、`vitest run`（39 files / 272 passed，含 `createNewSessionSelectionStorage` 单一缓存键 `conflua:app:member-new-session` 及 `resolveSessionModel` / `resolveReasoningEffort` 覆盖）。
  - 本机实测：`AntigravityRuntimeAdapter.list_models()` 将 27 项平铺变体准确收拢为与 ACP `configOptions` 一致的 11 个基础模型及各自 `default_reasoning_effort` / `supported_reasoning_efforts`；`CodexDriver.create_session` 通过 `thread/start` `config.model_reasoning_effort` 实测覆写默认强度并经 `thread/read` 确认生效。
