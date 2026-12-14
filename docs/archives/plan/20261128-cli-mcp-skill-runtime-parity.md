# Plan / 计划：CLI / MCP / Skill 多运行时与全能力对齐
最后修改时间: 2026-11-28 20:40:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：[20261128-cli-mcp-skill-runtime-parity.md](file:///D:/SourceCodes/mywork/conflua/docs/intent/20261128-cli-mcp-skill-runtime-parity.md)
- 覆盖验收标准：A01–A05（多运行时与推理强度全入口对齐、偏好与能力目录补齐、CLI 原子命令边界、Skill/MCP 文档同步与全量验证）。

## Technical decisions / 技术设计与决策

1. **后端最小增量补齐（A01）**
   - `SessionSnapshot`（`src/conflua/application/dto/members.py`）新增可选字段 `model: str | None = None`、`reasoning_effort: str | None = None`，并在 `MemberService.session_status` 中透传 `info.model` 与 `info.reasoning_effort`。
   - `CapabilityDriver.list_skills`、`CapabilityService.skills`、`RuntimeRouter.list_skills` 和 `GET /api/room/{room_id}/channel/{channel_id}/skills` 新增可选参数 `runtime: AgentRuntime | None = None`。当 `runtime is None` 时 `CapabilityService.skills` 仍按原签名调用 `driver.list_skills(workspace_path, force_reload=force_reload)`，确保旧测试与单运行时调用兼容；当提供 `runtime` 时由 `RuntimeRouter` 路由到对应适配器。同时将 `CapabilityService.mcp_servers` 中 `member_mcp_unsupported` 错误文案泛化为 `"仅绑定智能体会话的成员支持 MCP 目录"`。

2. **Client 与 MCP 接口扩展（A02）**
   - `ConfluaClient` 新增：
     - `preferences_get()` → `GET /api/preferences`
     - `preferences_update(language=None, theme=None, codex_path=None, codex_permission=None, antigravity_path=None, antigravity_permission=None)` → `PATCH /api/preferences`（客户端拦截空更新，返回 `update_fields_required`）
     - `channel_skills(room_id=None, force_reload=False, runtime=None)` → `GET {channel_path}/skills`
     - `member_mcp(room_id=None, member_id=...)` → `GET {member_path}/mcp`
   - `ConfluaClient.member_group_delete` 新增 `close_session: bool = True`，仅在 `not close_session` 时附加 `close_session=false` 查询参数。
   - `ConfluaClient.message_publish` 与 MCP `message_publish` 新增 `capabilities: list[CapabilityReference] | None = None`，非空时写入请求体 `capabilities`。
   - MCP 注册 `preferences_get`、`channel_skills`、`member_mcp` 到 `READ_TOOLS`，注册 `preferences_update` 到 `WRITE_TOOLS`；`preferences_get` / `preferences_update` 设为非频道作用域（无需 `channel_id`）；`strict_tools` 补齐 `member_model_update`、`preferences_update`、`channel_skills`、`member_mcp`。
   - MCP `_caller()` 依次读取 `meta.get("threadId")`、`meta.get("conversationId")`、`meta.get("sessionId")`、`client.session_id`（`CONFLUA_SESSION_ID`）与环境变量 `ANTIGRAVITY_CONVERSATION_ID`（不读取 `CODEX_THREAD_ID`，保持 Codex 共享 MCP 隔离）。

3. **CLI 原子命令扩展（A03）**
   - 新增 `src/conflua/interfaces/cmds/session.py` 注册顶级命令组 `conflua session`：
     - `create`（`--cwd`, `-m/--model`, `--runtime`, `--reasoning-effort`）
     - `models`（`--runtime`）
     - `get`（`SESSION_ID`, `--runtime`；直连服务端）
     - `close`（`SESSION_ID`）
     - `bindings`（`SESSION_ID`）
   - 保留 `conflua codex` 作为向后兼容入口及本机共享 daemon 诊断工具；为 `conflua codex session get` 增加 `--runtime`（仅与 `--server` 同用，单独使用时抛 `click.UsageError`）。
   - 新增 `src/conflua/interfaces/cmds/preferences.py` 注册顶级命令组 `conflua preferences`（`get` / `update`）。
   - 在 `cmds/channel.py` 新增 `conflua channel skills --channel-id CHANNEL [--force-reload] [--runtime ...]`；在 `cmds/member.py` 新增 `conflua member mcp MEMBER_ID --channel-id CHANNEL`、为 `member group delete` 增加 `--close-session/--no-close-session`。
   - 在 `cmds/message.py` 为 `message get` 增加 `--message-seq`（与可选位置参数 `message_id` 二选一），为 `message publish` 增加可重复的 `--skill ID[=NAME]` 和 `--mcp-server ID[=NAME]`；在 `cmds/queue.py` 为 `queue delete` 增加 `--message-seq`；在 `cmds/delivery.py` 为 `delivery list` 和 `delivery get` 增加 `--message-seq`（保持 `delivery get MESSAGE_ID DELIVERY_ID` 完全兼容，同时支持 `delivery get DELIVERY_ID --message-seq SEQ`）。

4. **Skill / Plugin Manifest / 文档同步（A04）**
   - 更新 `mcp.py` 的 `instructions` 与 `client.py` / `cmds/*.py` 文案，覆盖双运行时、推理强度、偏好配置、能力目录与 `capabilities`。
   - 更新 `plugins/conflua/skills/conflua/SKILL.md` 与 `plugins/conflua/.codex-plugin/plugin.json`；保留 `plugins/conflua/mcp_config.json` 兼容 `agy plugin validate`。

## Implementation steps / 实施步骤

1. 补齐 `SessionSnapshot` 字段与 `skills` 运行时路由（覆盖 A01）。
2. 扩展 `ConfluaClient` 和 MCP 工具、`_caller()` 及 `instructions`（覆盖 A02、A04）。
3. 新增 CLI `session` / `preferences` 命令组并补齐 `channel` / `member` / `message` / `queue` / `delivery` / `codex` 原子选项（覆盖 A03、A04）。
4. 更新 `SKILL.md` 与 `.codex-plugin/plugin.json`（覆盖 A04）。
5. 新增单元与集成测试，执行 `make check`、`make test` 与 `scripts/install_agy.py check`（覆盖 A05）。

## Files to change / 修改范围

- `src/conflua/application/dto/members.py`
- `src/conflua/application/members/service.py`
- `src/conflua/application/capabilities/ports.py`
- `src/conflua/application/capabilities/service.py`
- `src/conflua/infrastructure/runtimes/router.py`
- `src/conflua/interfaces/http/capabilities/routes.py`
- `src/conflua/interfaces/client.py`
- `src/conflua/interfaces/mcp.py`
- `src/conflua/interfaces/cli.py`
- `src/conflua/interfaces/cmds/session.py`（新增）
- `src/conflua/interfaces/cmds/preferences.py`（新增）
- `src/conflua/interfaces/cmds/codex.py`
- `src/conflua/interfaces/cmds/channel.py`
- `src/conflua/interfaces/cmds/member.py`
- `src/conflua/interfaces/cmds/message.py`
- `src/conflua/interfaces/cmds/queue.py`
- `src/conflua/interfaces/cmds/delivery.py`
- `plugins/conflua/skills/conflua/SKILL.md`
- `plugins/conflua/.codex-plugin/plugin.json`
- `tests/unit/interfaces/test_runtime_interfaces.py`
- `tests/unit/interfaces/test_mcp_catalog.py`
- `tests/unit/interfaces/test_cli_client.py`
- `tests/unit/application/test_capabilities.py`

## Tasks and coordination / 子任务与协调

不适用。

## Verification plan / 检查与验证安排

- 后端与前端类型、lint、格式检查：`make check`（或 `uv run --locked mypy src tests`、`uv run --locked ruff check .`、`uv run --locked ruff format --check .`）。
- 后端全量测试：`uv run --locked pytest`。
- Antigravity 插件校验：`uv run --locked python scripts/install_agy.py check`。

## Risks and recovery / 风险与恢复

- 全部改动集中在接口层与轻量 DTO/路由扩展，若某入口参数校验不兼容可单独回滚对应命令模块，不影响核心持久化与运行时守护逻辑。

## Implementation delivery / 实施记录

- **工作基线**：`develop` 分支（基于 `3b2fdb2`，工作区另含前置未提交的 `.github/workflows/build-desktop.yml` 与 `.github/workflows/help-pages.yml` 修改）。
- **实际变更摘要**：
  - A01：`SessionSnapshot` 增加 `model` / `reasoningEffort` 并由 `MemberService.session_status` 透传；`GET /api/room/{room_id}/channel/{channel_id}/skills`、`CapabilityService.skills`、`CapabilityDriver.list_skills`、`RuntimeRouter.list_skills` 支持可选 `runtime` 路由，`CapabilityService.mcp_servers` 泛化错误文案。
  - A02：`ConfluaClient` 与 MCP Server 新增 `preferences_get`、`preferences_update`、`channel_skills`、`member_mcp`；`member_group_delete` 增加 `close_session`；`message_publish` 增加 `capabilities`；MCP `_caller()` 补齐 `meta`（`threadId` / `conversationId` / `sessionId`）→ `CONFLUA_SESSION_ID` → `ANTIGRAVITY_CONVERSATION_ID` 识别；`strict_tools` 补齐 `member_model_update` / `preferences_update` / `channel_skills` / `member_mcp`。
  - A03：CLI 新增原子命令组 `conflua session`（`create/models/get/close/bindings`）与 `conflua preferences`（`get/update`）；`codex session get --server` 补齐 `--runtime`；补齐 `channel skills`、`member mcp`、`member group delete --close-session/--no-close-session`、`message publish --skill/--mcp-server` 及 `message get` / `queue delete` / `delivery list/get` 的 `--message-seq`；保持 CLI 原子边界，未新增 `member add` / `member remove`。
  - A04：同步更新 MCP `instructions`、工具 docstring、CLI 帮助、`plugins/conflua/skills/conflua/SKILL.md`（精简至 15,754 字节，消除 `agy plugin validate` 的 24,000 字节截断告警）及 `plugins/conflua/.codex-plugin/plugin.json`。
  - A05：补充能力路由、MCP 全链路与 CLI 原子命令单测。
  - 补充完善：
    - 合并 `scripts/install_agy.py` 至 `scripts/install.py`（新增 `--agy` 适配器；非 `--strict` 模式下缺失 `codex`/`agy` 时记录警告日志并跳过而不报错），同步更新 `Makefile`、`docs/guide/{windows-desktop,macos-desktop,releases}.md`、`help/content/{guide/agents,reference/windows,reference/macos}.md` 与 `README.md`。
    - 按方案 A 彻底分离服务端与本机诊断边界：清理 `conflua codex` 下与 `conflua session` 重叠的服务端子命令（`create/models/bindings/close/get --server`），新增本机 `conflua codex models` / `codex_models` 与本机 `conflua agy`（`models` / `session list` / `session get`）及对应 MCP 本地诊断工具（`agy_models` / `agy_session_list` / `agy_session_get`）。
    - 按思维导图对齐后端 HTTP 路由、Web 前端页面路由、CLI 与 MCP 命名（不做兼容适配、无 `legacy_router`、无重复 router 导出、无前端重定向）：
      - 后端所有频道作用域接口收敛为 `/api/channel/{channel_id}/...`（服务端按 `channel_id` 解析 `room_id`），路由按领域拆分为 `preferences` / `rooms` / `channels` / `members` / `messages` / `queues` / `images` / `capabilities` / `sessions` / `events` 单 router 注册；图片内联正则仅匹配 `/api/channel/{TSID}/image/{img-...}`。
      - Web 前端路由仅保留 4 个规范路径：`/preferences`、`/`、`/room/:roomId`、`/channel/:channelId`。
      - MCP 与 CLI 按 P0+P1 完成正交精简（MCP **62 → 44 个工具，精简 29%**，零能力损失）：
        - 移除所有频道作用域 `ConfluaClient` 方法、CLI 子命令及 MCP 工具上已失效的 `room_id` / `--room-id` 参数。
        - MCP 移除 4 个纯客户端派生工具（`delivery_list`、`delivery_get`、`member_list`、`image_read`）、5 个纯 Web BFF/轮询工具（`channel_snapshot`、`channel_metadata`、`channel_activity`、`channel_events`、`message_updates`）、1 个两步领号工具（`channel_issue_id`，由 `channel_create` 自动领号吸收）、2 个重复原子成员工具（`member_create` 由 `member_add(session=None)` 吸收，`member_delete` 由 `member_remove(close_session=False)` 吸收）以及 6 个与服务端重叠的本机诊断工具（`codex_models`、`codex_session_list/get`、`agy_models`、`agy_session_list/get`，下沉为 CLI 专属排障，MCP 保留无可替代的 `codex_queue_list`）。
        - 客户端同步移除了多余的 `GET /api/channel/{id}` 预解析请求与死代码；CLI 保留完整原子命令和本机 `codex` / `agy` 诊断。
- **检查结果**：
  - `uv run --locked ruff check .`：通过（0 errors）
  - `uv run --locked ruff format --check .`：通过（536 files already formatted）
  - `uv run --locked mypy src tests`：通过（283 source files, 0 issues）
  - `uv run --locked pytest`：594 passed
  - `uv run --locked pytest tests/integration`：16 passed
  - `uv run --locked python scripts/install.py plugin check --codex --agy`：通过（`SKILL.md` 缩减至 14,379 字节，无截断告警）
  - `web`: `pnpm run typecheck`、`pnpm run lint`、`pnpm run format`、`pnpm run test`（39 files / 275 passed）、`pnpm build` 全部通过（本轮 P0+P1 未改前端）
- **未运行项与风险**：
  - 未执行 `make install` 同步本机插件缓存，亦未执行 `git commit` / `git push`（待用户确认）。
  - 等待用户审查实现结果并决定是否同步本机插件或提交。

## User review notes / 用户审查记录

- 2026-11-28：依据用户明确授权直接接受 Intent/Plan 并推进实施。
