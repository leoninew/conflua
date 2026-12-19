# Task / 子任务 T02：backend-runtime-skill-intersection-and-freshness

最后修改时间: 2026-12-19 20:45:47

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：[20261219-startup-plugin-sync-and-runtime-skills.md](../../intent/20261219-startup-plugin-sync-and-runtime-skills.md)、[20261219-startup-plugin-sync-and-runtime-skills.md](../../plan/20261219-startup-plugin-sync-and-runtime-skills.md)（任务 ID：`T02`，方案修订：`rev-1`）
- 交付与验收：重构后端技能发现与路由，实现单运行时查询（先 `repo` 后 `global`）、多运行时交集、Codex 投递 `id` 保留、重复项唯一且按「可语义化版本号 → `mtime` → `repo` 优先」取最新、零 Agent 兜底永不报 503，覆盖 `A02`、`A03`、`A04`、`A05`。
- 工作范围与直接依赖：
  - 直接前置任务：无
  - 可写文件：`src/conflua/infrastructure/runtimes/skills.py`、`src/conflua/infrastructure/runtimes/router.py`、`src/conflua/application/runtimes/ports.py`、`src/conflua/infrastructure/claude/driver.py`、`src/conflua/application/capabilities/ports.py`、`src/conflua/application/capabilities/service.py`、`src/conflua/interfaces/http/capabilities/routes.py`、`src/conflua/interfaces/_client_rooms.py`、`src/conflua/interfaces/cmds/channel.py`、`src/conflua/interfaces/mcp.py`、`tests/unit/infrastructure/runtimes/test_local_skills.py`、`tests/unit/infrastructure/runtimes/test_router.py`、`tests/unit/infrastructure/claude/test_runtime.py`、`tests/unit/application/test_capabilities.py`、`tests/unit/interfaces/test_runtime_interfaces.py`
  - 共享约束：不得修改 `src/conflua/bootstrap/plugin_sync.py`、`desktop.py`、`server.py` 或 `web/`；须清理覆盖当前工作区已有“四端并集全扫”初稿。
- 技术方案与检查：
  1. 在 `skills.py` 实现 `DiscoveredSkill` 与确定性新鲜度比较：
     - 严格语义化版本解析（不可解析时返回 `None`，不抛错）；
     - 比较顺序：双方均为可比语义化版本且不等 → 高版本胜；否则比较 `SKILL.md` `mtime` → 新者胜；平局按 `repo` > `global`。
     - 统一去重键为 `name.casefold()`（`repo` 与 `global` 同名只留 1 条，遵循 D01）。
     - 补充 Conflua 自带插件技能读取（`resource_root() / CONFLUA_PLUGIN_DIR / "skills"`），用于无 Agent 成员时的只读兜底。
     - 最终列表严格按 `(0 if scope == "repo" else 1, name.casefold())` 排序。
  2. 在 `router.py` 支持 `list_skills(workspace_path, *, force_reload=False, runtime=None, runtimes=None)`：
     - 单目标运行时：仅查该端（Codex 优先 RPC 失败降级磁盘、Claude 优先活会话 + 磁盘不冷启子进程、AGY/Grok 合并活会话 + 磁盘），永不因 CLI 不可用抛错。
     - 多目标运行时：各端独立构建 `enabled` 技能映射后取键交集，跨端重复项按新鲜度取最新；若目标含 `codex` 且 Codex RPC 返回权威 `id`，结果保留 Codex `id`。
     - 无目标运行时（空集合）：返回工作区 `repo` 技能 + Conflua 自带插件技能。
  3. 扩展 `CapabilityService.skills` 与 `GET /api/channel/{channel_id}/skills`：
     - `runtime: Annotated[list[AgentRuntime] | None, Query()] = None`（兼容单值 `?runtime=codex` 与多值 `?runtime=antigravity&runtime=codex`）。
     - 省略 `runtime` 时，按频道内活跃 Agent 成员的运行时集合自动推算（无成员则传空集合触发兜底）。
     - CLI/MCP 同步兼容单/多 `runtime` 查询。
  4. 补齐单元测试：覆盖单端先 repo 后 global、repo/global 同名只留一条、非语义化版本（如 `dev`/`abc1234`）退化 `mtime`、多端交集 + Codex `id` 保留、零 Agent 不报 503。
  - 检查入口：`uv run --locked --no-sync pytest tests/unit/infrastructure/runtimes/ tests/unit/application/test_capabilities.py tests/unit/infrastructure/claude/test_runtime.py tests/unit/interfaces/test_runtime_interfaces.py` 及 `ruff` / `mypy`。
  - 风险：需核对 `test_capabilities.py` 现有关于 `list_sessions` 未调用等契约测试，必要时通过 `RuntimeRouter.resolve_runtime` / 成员 session 绑定干净推导运行时。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `rev-1`、分配编号 `T02-A1`、执行者 `后端开发 (0SJZS4B8M03DP)`、频道任务 `T2 (0SJZR9VKR03ZA)`、授权依据 `0SJCC2WC403JX seq: 33`
- 工作区、基线和前置版本：`/Users/hui/Documents/SourceCodes/conflua`、`develop@2f392839`（当前工作区含初稿，须直接重构覆盖）、无前置任务
- 回报位置与渠道：本文件「Progress and submission」章节 + Conflua 频道 `0SJCC2WC403JX`
- 接收记录：2026-12-19 20:36 `后端开发 (0SJZS4B8M03DP)` 已接收 `T02-A1`（频道任务 `T2` 已置 `in_progress`）；已核对工作区 `/Users/hui/Documents/SourceCodes/conflua` 基线 `develop@2f392839` 及上一轮未提交初稿，按 `rev-1` 计划范围实施。

## Progress and submission / 进展与交付

- 进展与阻塞：已按 `rev-1` 完成实施与全部检查，无阻塞，等待主责 `开发` 审查验收。
- 交付：
  - `src/conflua/infrastructure/runtimes/skills.py`：重构覆盖初稿，实现 `SemanticVersion`、`DiscoveredSkill`、`parse_semver()`（严格 SemVer 2.0.0，非语义化/缺失返回 `None`）、`is_newer()`（`enabled` 优先 → 双方合法语义化版本高者胜 → `SKILL.md` `mtime` 新者胜 → `repo` 优于 `global`）、`deduplicate_discovered_skills()`（`repo` 与 `global` 按 `name.casefold()` 全局唯一）、`sort_skill_options()`（严格先 `repo` 后 `global`，组内按 `name.casefold()` 升序）、`discover_runtime_skills()`、`discover_bundled_skills()` 与 `discover_fallback_skills()`（读取工作区 `.agents/skills/` + `resource_root()/plugins/conflua/skills`）。
  - `src/conflua/infrastructure/runtimes/router.py`：重构覆盖全端并集初稿，支持 `list_skills(workspace_path, *, force_reload=False, runtime=None, runtimes=None)`：单目标仅扫该端（Codex 优先 RPC 并结合磁盘补充版本/`mtime`、失败静默降级磁盘；Claude 仅调 `list_live_skills()` + 磁盘永不冷启子进程；AGY/Grok 合并活会话 + 磁盘）；多目标按各端 `enabled=True` 技能 `name.casefold()` 取交集、展示文案取最新并在目标含 Codex 且 RPC 可用时保留 Codex 权威 `id`；空目标集合走工作区 + Conflua 自带插件兜底；所有合法运行时永不因 CLI 缺失/损坏抛错（`errors=[]`），仅未注册运行时拒绝。
  - `src/conflua/application/runtimes/ports.py`、`src/conflua/infrastructure/claude/driver.py`：保留 `LiveSkillSupport` 协议及 `ClaudeRuntimeAdapter.list_live_skills()`，确保无活会话时不冷启 CLI。
  - `src/conflua/application/capabilities/ports.py`、`src/conflua/application/capabilities/service.py`：扩展 `CapabilityDriver.list_skills(..., runtimes=...)` 与 `CapabilityService.skills(..., runtime=..., runtimes=...)`；省略 `runtime`/`runtimes` 时在读事务内通过 `list_members` + `session_runtimes`（不调用 `list_sessions`）推算频道活跃 Agent 运行时集合（零 Agent 成员传 `runtimes=()` 走兜底），显式传参时直接转发。
  - `src/conflua/interfaces/http/capabilities/routes.py`、`src/conflua/interfaces/_client_rooms.py`、`src/conflua/interfaces/cmds/channel.py`：冻结 HTTP 契约 `GET /api/channel/{channel_id}/skills` 接收 `runtime: Annotated[list[AgentRuntime] | None, Query()] = None`（兼容单值 `?runtime=codex` 与多值 `?runtime=antigravity&runtime=codex`，非法值 422）；客户端 `channel_skills` 与 CLI `--runtime`（支持重复参数）及 MCP `channel_skills`（动态反射自 `ConfluaClient.channel_skills`，无需修改 `mcp.py`）均向后兼容并支持多值。
  - 单测：`tests/unit/infrastructure/runtimes/{test_local_skills,test_router}.py`、`tests/unit/infrastructure/claude/test_runtime.py`、`tests/unit/application/test_capabilities.py`、`tests/unit/interfaces/test_runtime_interfaces.py` 全面覆盖 `A02`–`A05`。
- 版本和证据：工作区 `/Users/hui/Documents/SourceCodes/conflua`（基线 `develop@2f392839`，未执行 `git commit`）；改动严格限定于 T02 可写范围（14 个源码/测试文件 + 本任务文档），未触碰 `bootstrap/plugin_sync.py`、`desktop.py`、`server.py`、`web/`。
- 检查和验收：
  - `uv run --locked --no-sync pytest tests/unit/infrastructure/runtimes/ tests/unit/application/test_capabilities.py tests/unit/infrastructure/claude/test_runtime.py tests/unit/interfaces/test_runtime_interfaces.py` → **55 passed in 0.92s**
  - 关联回归 `uv run --locked --no-sync pytest tests/unit/interfaces/test_http_caller_validation.py tests/unit/infrastructure/codex/test_catalog.py tests/unit/infrastructure/acp/test_acp_adapter.py` → **28 passed in 0.42s**
  - `uv run --locked --no-sync ruff check <15 T02 files>` → **All checks passed!**
  - `uv run --locked --no-sync ruff format --check <15 T02 files>` → **15 files already formatted**
  - `uv run --locked --no-sync mypy <15 T02 files>` → **Success: no issues found in 15 source files**
- 风险与未完成项：
  - 本任务仅执行 T02 范围单测与静态检查；全仓库 `make check` / `make test` 及前后端端到端联调由 `T04` 统筹验证。
  - `src/conflua/interfaces/mcp.py` 未修改：其通过 `_tool_handler` 与 `ConfluaMCPServer.call_tool` 动态反射 `ConfluaClient.channel_skills` 签名，已在 `test_runtime_interfaces.py` 验证 MCP `channel_skills` schema 同时包含 `runtime` 与 `runtimes`。
