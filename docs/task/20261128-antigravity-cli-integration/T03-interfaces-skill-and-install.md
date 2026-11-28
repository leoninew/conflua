# 子任务 T03：HTTP / CLI / MCP 接口对齐、Skill 与插件安装同步
最后修改时间: 2026-11-28 14:15:00

## 审查状态

Accepted（随总计划修订 2 一并接受；待 T01 完成及后续授权后派发）。

## 父任务与权威记录

- 总意图：[docs/intent/20261128-antigravity-cli-integration.md](../../intent/20261128-antigravity-cli-integration.md)。
- 权威总计划：`D:/SourceCodes/mywork/conflua` 下 [docs/plan/20261128-antigravity-cli-integration.md](../../plan/20261128-antigravity-cli-integration.md)；任务 ID：`T03`；方案修订：`2`。

## 目标与验收

- 对齐 HTTP、Python Client、CLI、MCP 的多运行时 `runtime` 参数契约，抽象 CLI 统一环境会话身份解析（支持 `ANTIGRAVITY_CONVERSATION_ID`），更新协作 `SKILL.md`，并让 `make install` 同步支持 `agy plugin` 安装与校验。
- 验收归属：`A04`（CLI/Skill 侧）、`A07`（接口部分）、`A08`（插件安装部分）。
- 完成条件：全部接口缺省兼容 `codex`、显式传 `antigravity` 正确透传；CLI 自动识别 `CONFLUA_SESSION_ID` / `CODEX_THREAD_ID` / `ANTIGRAVITY_CONVERSATION_ID`；`agy plugin validate plugins/conflua` 通过；接口单测、mypy、ruff 全通过。

## 范围与文件

- 修改范围：
  - HTTP 路由：`src/conflua/interfaces/http/sessions/routes.py`、`src/conflua/interfaces/http/rooms/routes.py`
  - Client / CLI / MCP：`src/conflua/interfaces/client.py`、`src/conflua/interfaces/cli.py`、`src/conflua/interfaces/cmds/member.py`、`src/conflua/interfaces/cmds/codex.py`、`src/conflua/interfaces/mcp.py`
  - 插件与安装：`plugins/conflua/plugin.json`（新建）、`plugins/conflua/mcp_config.json`（新建）、`plugins/conflua/skills/conflua/SKILL.md`、`scripts/install_agy.py`（新建）、`Makefile`
- 非目标：不新增本机 `conflua agy ...` 辅助查询子命令；不破坏 vendored `scripts/install.py` 的同步引擎；不修改 `AntigravityRuntimeAdapter`（归 T02）或前端（归 T04）。

## 输入

- 依赖 T01 accepted：`AgentRuntime`、`CreateSessionRequest.runtime`、`BindMember.runtime`、`AddMember` 会话联合体 `runtime`、`SessionDriver`/`MemberService` 的 `runtime` 签名。

## 局部技术设计

1. **HTTP 路由扩展**：
   - `GET /api/session/models` 增加 `runtime: AgentRuntime = "codex"` 查询参数；
   - `GET /api/session/{session_id}` 增加可选 `runtime: AgentRuntime | None = None` 查询参数；
   - `GET /api/room/{room_id}/channel/{channel_id}/session` 增加 `runtime: AgentRuntime = "codex"` 查询参数；
   - `POST /api/session`、`POST .../member/add`、`POST .../member/{member_id}/bind` 复用 T01 DTO 接受 `runtime`（缺省 `"codex"`）。
2. **CLI 统一环境身份解析与命令参数**：
   - 在 `src/conflua/interfaces/cli.py` 提取纯函数 `_default_session_id(environ)`，按优先级读取 `CODEX_THREAD_ID` → `ANTIGRAVITY_CONVERSATION_ID`（位于显式 `--session-id` / `CONFLUA_SESSION_ID` 之后）；
   - `member sessions`、`member bind` 与 `codex session create` / `models` 增加可选 `--runtime`（`codex` / `antigravity`，默认 `codex`）；
   - `interfaces/mcp.py`：`session_models`、`session_create`、`member_sessions`、`member_bind`、`member_add` 透传可选 `runtime`（缺省 `"codex"`），同步核对 `strict_tools` 参数白名单，并将 `session_required` 文案泛化为“MCP 调用缺少会话上下文”。
3. **Antigravity 插件清单与 `make install` 同步**：
   - 新增 `plugins/conflua/plugin.json`（符合 Antigravity plugin schema）与 `plugins/conflua/mcp_config.json`，与既有 `.codex-plugin/plugin.json` / `.mcp.json` 共存；
   - 新建独立且可测试的 `scripts/install_agy.py`（支持 `check` / `apply`，检测到 `agy` 时执行 `agy plugin validate plugins/conflua` 与 `agy plugin install plugins/conflua`；本机未装 `agy` 时安全跳过）；
   - `Makefile` `install` 目标串联 `scripts/install_agy.py`，并更新 `SKILL.md`。

## 实施安排

1. 更新 HTTP `sessions/routes.py` 与 `rooms/routes.py`。
2. 更新 `ConfluaClient`、`cli.py`、`cmds/member.py`、`cmds/codex.py` 与 `mcp.py`。
3. 补充 `plugins/conflua/{plugin.json,mcp_config.json}`、更新 `SKILL.md`，实现 `scripts/install_agy.py` 并接入 `Makefile`。
4. 编写接口层单元测试（HTTP 参数、Client 编码、CLI 多运行时 env 回退、MCP schema 与参数校验、`install_agy.py`）。

## 检查与风险

- 检查命令：`uv run --locked mypy src tests`、`uv run --locked ruff check .`、`uv run --locked pytest tests/unit/interfaces`、`agy plugin validate plugins/conflua`。
- 风险：`mcp.py` 的 `strict_tools` 白名单自动源自 `ConfluaClient` 方法签名，须确保 `ConfluaClient` 与 `mcp.py` 工具参数名严格一致。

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
