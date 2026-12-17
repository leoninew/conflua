# Task / 子任务 T02：backend-agent-setup-http-wiring

最后修改时间: 2026-12-17 09:40:30

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- **总意图与权威总计划**：`docs/intent/20261217-agent-install-assistant.md`（`Accepted`）、`docs/plan/20261217-agent-install-assistant.md`（任务 ID：`T02`，对应频道 `T3` / `0SJ65QS4802P7`，方案修订：`r1`）
- **交付与验收**：实现 `/api/preferences/agents/*` HTTP 接口、严格本机回环与同源 `Origin` 安全守卫、免 DB 事务中间件放行、异常处理器映射、`AgentSetupService` 依赖与桌面冻结态单端插件同步回调装配及 HTTP 单元测试（验收归属：`A03`、`A04`、`A05`、`A06`）。
- **工作范围与直接依赖**：
  - 直接前置任务：`T01`（需 `T01` 已审查接受的 `AgentSetupService`、DTO、错误类型与 `sync_host_plugin_async`）。
  - 允许新增/修改的文件范围：
    - 新增：`src/conflua/interfaces/http/preferences/agent_setup_routes.py`
    - 修改：`src/conflua/interfaces/http/preferences/dependencies.py`、`src/conflua/interfaces/http/routes.py`、`src/conflua/interfaces/http/middleware.py`、`src/conflua/interfaces/http/exception_handlers.py`、`src/conflua/interfaces/http/dto.py`、`src/conflua/bootstrap/dependencies.py`、`src/conflua/bootstrap/http.py`、`src/conflua/bootstrap/desktop.py`
    - 新增单测：`tests/unit/interfaces/test_agent_setup_routes.py`
  - 禁止修改范围：`src/conflua/application/agent_setup/`、`src/conflua/infrastructure/agent_setup/`（除非主责审批回归）、`web/`（归 `T03`）、`help/`（归 `T04`）。
- **技术方案与检查**：
  1. **HTTP 路由（`agent_setup_routes.py`）**：严格按总计划第 2.2 节实现 6 个端点：
     - `GET /api/preferences/agents/setup?refresh=false`
     - `GET /api/preferences/agents/{runtime}/setup?refresh=false`
     - `POST /api/preferences/agents/{runtime}/install`（请求体仅允许 `{"confirmed": true}`，`extra="forbid"`，返回 `202`）
     - `GET /api/preferences/agents/{runtime}/install?after=0`
     - `POST /api/preferences/agents/{runtime}/install/cancel`
     - `POST /api/preferences/agents/{runtime}/login-terminal`
  2. **本机同源安全守卫**：
     - 校验 `not request.scope.get("conflua_remote")`、`request.client.host in {"127.0.0.1", "::1", "localhost", "testclient"}`、且可选 `Origin` 头唯一并严格匹配本机回环 origin（端口 `1..65535`）；
     - 写/执行类 `POST` 端点未通过一律返回 `403` + `code: "local_only_operation"`；
     - 只读 `GET` 端点在远端访问时返回 `canInstall: false`、`canOpenLoginTerminal: false`、`installJob: null`，不暴露可写入口。
  3. **中间件、异常与装配**：
     - `RequestTransactionMiddleware` 对 `/api/preferences/agents` 前缀豁免数据库事务；
     - `exception_handlers.py` 注册 `AgentInstallConflictError`（409）、`AgentInstallNotFoundError`（404）、`AgentNotInstalledError`（409）、`InstallerUnavailableError`（503）、`LoginTerminalUnavailableError`（503）、`LocalOnlyOperationError`（403）统一错误响应；
     - 在 `bootstrap/http.py` / `bootstrap/desktop.py` 装配 `AgentSetupService`，并在 `PreferencesService.update` 修改智能体路径后失效探测缓存，且仅在冻结态桌面端注入安装后单端插件同步回调（`sync_host_plugin_async`），保持源码开发态不自动改用户全局插件。
     - 确保 `app` 生命周期关闭（lifespan shutdown）时清理仍在运行的安装子进程，防止残留孤儿进程。
  4. **检查入口**：
     - `uv run --locked --no-sync mypy src tests`
     - `uv run --locked --no-sync ruff check .`
     - `uv run --locked --no-sync ruff format --check .`
     - `uv run --locked --no-sync pytest tests/unit/interfaces/test_agent_setup_routes.py tests/unit`

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `r1` ｜ 分配编号 `A01-T02` ｜ 执行者 `后端开发`（`0SJ69C0E400KY`，`antigravity/gemini-4-neon/high`）｜ 授权依据：频道 `0SJ620RDC01VH` `seq: 5`
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua-1217-2` ｜ 分支 `conflua/1217-2` ｜ 前置 `T01`（`A01-T01`）已于 2026-12-17 09:33 审查验收通过（工作区未提交快照，93 项核心单测 + `mypy` + `ruff` 全绿）
- 回报位置与渠道：写入本文件「Progress and submission / 进展与交付」并在 Conflua 频道 `0SJ620RDC01VH` 向 `@产品`（`0SJ62JMPR03GD`）汇报且引用派发消息。
- 接收记录：2026-12-17 09:34:30 后端开发（`0SJ69C0E400KY`）已接收分配 `A01-T02`（频道任务 `T3` / `0SJ65QS4802P7`），已核对工作区 `D:/SourceCodes/mywork/conflua-1217-2` 与已验收 `T01` 快照，并将 `T3` 状态更新为 `in_progress`。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成实施并通过全部必跑检查，无阻塞，等待主责审查验收并合入 `T04` 整体验证。
- 交付：
  - **新增文件**：
    - `src/conflua/interfaces/http/preferences/agent_setup_routes.py`：实现总计划第 2.2 节 6 个端点（`GET /api/preferences/agents/setup`、`GET /api/preferences/agents/{runtime}/setup`、`POST /api/preferences/agents/{runtime}/install` 返回 `202` 且严格校验 `StartAgentInstallRequest`、`GET /api/preferences/agents/{runtime}/install?after=...`、`POST /api/preferences/agents/{runtime}/install/cancel`、`POST /api/preferences/agents/{runtime}/login-terminal`），以及复刻 `LocalPeerGuard` 的 `is_local_agent_setup_request` / `require_local_agent_setup_access` 本机回环与同源 `Origin` 守卫（远端写/执行一律 `403 local_only_operation`，只读 `GET` 传 `local_access=False` 降级）
    - `tests/unit/interfaces/test_agent_setup_routes.py`：20 项 HTTP 路由、camelCase 契约、DB 事务豁免、严格参数校验、全部 6 个错误码映射、9 类非本机/远端/非法 Origin 守卫矩阵、合法回环 Origin、`PATCH /api/preferences` 缓存失效、`build_app` lifespan 关闭子进程清理以及冻结/非冻结桌面端单端插件同步回调装配单测
  - **修改文件**：
    - `src/conflua/interfaces/http/dto.py`：`HttpDependencies` 增加 `agent_setup: AgentSetupService | None = None`
    - `src/conflua/interfaces/http/preferences/dependencies.py`：新增 `get_agent_setup`、`get_optional_agent_setup`、`AgentSetupDependency`、`OptionalAgentSetupDependency`
    - `src/conflua/interfaces/http/preferences/routes.py`：`PATCH /api/preferences` 更新 `agents` 分段后主动调用 `agent_setup.invalidate_cache()`
    - `src/conflua/interfaces/http/routes.py`：在 `api_router` 挂载 `agent_setup_router`
    - `src/conflua/interfaces/http/middleware.py`：`RequestTransactionMiddleware` 对 `/api/preferences/agents` 及子路径豁免数据库事务
    - `src/conflua/interfaces/http/exception_handlers.py`：注册 6 个 `AgentSetupError` 子类的统一错误映射（`403 local_only_operation`、`404 agent_install_not_found`、`409 agent_install_in_progress`、`409 agent_not_installed`、`503 installer_unavailable`、`503 login_terminal_unavailable`）
    - `src/conflua/bootstrap/dependencies.py`：新增 `create_agent_setup_service` 并通过 `create_http_dependencies` 注入 `agent_setup`
    - `src/conflua/bootstrap/http.py`：在 `create_app` / `build_app` 装配 `AgentSetupService`（支持注入 `agent_setup_service` 与 `on_agent_install_succeeded`），写入 `app.state.agent_setup` 并在 lifespan shutdown 调用 `agent_setup.close()` 清理残留安装子进程
    - `src/conflua/bootstrap/desktop.py`：仅在 `_is_frozen()` 为真时包装 `build_app` 注入 `on_agent_install_succeeded` 调用 `sync_host_plugin_async`；非冻结源码开发态保持 `None`，不自动修改用户全局插件
- 版本和证据：
  - 工作区：`D:/SourceCodes/mywork/conflua-1217-2`（分支 `conflua/1217-2`，基线 `ac95ef29` + 已验收 `T01` / `T03`，未执行 `git commit`）
  - 文件边界核对：未触碰 `web/`、`help/`、`src/conflua/application/agent_setup/`、`src/conflua/infrastructure/agent_setup/`。
- 检查和验收：
  - `uv run --locked --no-sync mypy src tests` → `Success: no issues found in 474 source files`（退出码 `0`）
  - `uv run --locked --no-sync ruff check .` → `All checks passed!`（退出码 `0`）
  - `uv run --locked --no-sync ruff format --check .` → `1102 files already formatted`（退出码 `0`）
  - `uv run --locked --no-sync pytest tests/unit/interfaces/test_agent_setup_routes.py tests/unit` → `1284 passed in 110.00s`（退出码 `0`）
  - `git diff --check`（T02 范围）→ 通过（退出码 `0`）
- 风险与未完成项：
  - 无遗留阻塞或未完成项；后端探测/安装引擎（`T01`）与 HTTP/桌面端装配（`T02`）已完整闭环，可进入 `T04` 集成验证。
