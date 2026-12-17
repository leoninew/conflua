# Task / 子任务 T01：backend-agent-setup-engine

最后修改时间: 2026-12-17 09:31:30

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- **总意图与权威总计划**：`docs/intent/20261217-agent-install-assistant.md`（`Accepted`）、`docs/plan/20261217-agent-install-assistant.md`（任务 ID：`T01`，对应频道 `T1` / `0SJ65PYBM024Z`，方案修订：`r1`）
- **交付与验收**：实现四端官方免 Node 安装白名单目录、跨平台可执行文件探测与路径回退统一（覆盖 4 个 runtime 与 `plugin_sync.py`）、受控一键安装作业引擎（代理透传、实时有界日志、取消进程树、防并发、装后单端插件同步触发）、本机登录终端拉起及后端单元测试（验收归属：`A01`、`A02`、`A04`、`A05`、`A06`）。
- **工作范围与直接依赖**：
  - 直接前置任务：无（基线 `ac95ef29`）。
  - 允许新增/修改的文件范围：
    - 新增：`src/conflua/application/dto/agent_setup.py`
    - 新增：`src/conflua/application/errors/agent_setup.py`
    - 新增：`src/conflua/application/agent_setup/__init__.py`、`ports.py`、`service.py`
    - 新增：`src/conflua/infrastructure/agent_setup/__init__.py`、`catalog.py`、`locator.py`、`runner.py`
    - 修改：`src/conflua/infrastructure/codex/rpc.py`、`src/conflua/infrastructure/acp/rpc.py`、`src/conflua/infrastructure/claude/protocol.py`、`src/conflua/bootstrap/plugin_sync.py`
    - 新增/修改单测：`tests/unit/application/test_agent_setup_service.py`、`tests/unit/infrastructure/test_agent_setup_runner.py` 及必要的 `tests/unit/bootstrap/test_plugin_sync.py` / runtime 定位单测补充
  - 禁止修改范围：`src/conflua/interfaces/http/`、`src/conflua/bootstrap/{dependencies,http,desktop}.py`（归 `T02`）、`web/`（归 `T03`）、`help/`（归 `T04`）。
- **技术方案与检查**：
  1. **静态白名单目录（`catalog.py`）**：严格按总计划第 1.1 节录入 `codex`、`antigravity`、`grok`、`claude` 在 `windows` / `macos` / `linux` 的官方原生免 Node 安装命令、来源域名、默认安装目录、备选安装命令、登录/校验命令与官方文档 URL；Windows 下为 `claude` 增加 Git Bash 前置探测。
  2. **统一路径解析与探测（`locator.py`）**：
     - 区分裸命令名与显式路径；裸命令依次检索当前 `PATH` → 刷新后的用户级 `PATH`（Windows 注册表展开 / POSIX 常见目录）→ 各 runtime 官方默认安装目录；
     - 显式路径不存在时标 `invalid_path` 并额外探测 `detectedDefaultPath`；
     - 同步接入 `codex/rpc.py`、`acp/rpc.py`、`claude/protocol.py` 与 `bootstrap/plugin_sync.py`（补齐 `codex` / `agy` 原生默认目录回退，保留既有 `.cmd`/`.ps1` 安全校验）；
     - 新增 `sync_host_plugin_async(runtime, config, resources, user_root)` 供安装成功后异步触发单端插件同步。
     - 版本探测采用 `3.0s` 短超时，失败返回 `None` 不影响 `installed` 判定；探测快照带 15s TTL 缓存且支持强制刷新。
  3. **受控安装作业与登录终端（`runner.py`、`service.py`）**：
     - DTO 字段与 JSON 别名严格对齐总计划第 2.2 节（camelCase 序列化）；
     - 单智能体互斥防并发（运行中再次启动抛 `AgentInstallConflictError`），支持超时预算（默认 600s）、有界行缓冲（400 行 / 500 字符截断 / `logCursor` 增量读取）、取消进程树（Windows `taskkill /T /F` / POSIX `killpg`）；
     - 代理仅读取 `PreferencesService` 已保存的对应智能体 `HTTPS_PROXY`，Windows 下优先 `pwsh` 或在 PowerShell 5.1 包装脚本中显式设置 `[Net.WebRequest]::DefaultWebProxy` 并用 `curl.exe` 下载官方脚本，确保代理生效；Codex 注入 `CODEX_NON_INTERACTIVE=1`；
     - 完成后立即强制重探测并按需调用注入的 `on_install_succeeded` 回调（记录 `pluginSyncTriggered`）；
     - `open_login_terminal(runtime)` 按白名单启动本机终端并透传代理；未安装抛 `AgentNotInstalledError`，无可用终端抛 `LoginTerminalUnavailableError`。
  4. **检查入口与红线**：
     - `uv run --locked --no-sync mypy src tests`
     - `uv run --locked --no-sync ruff check .`
     - `uv run --locked --no-sync ruff format --check .`
     - `uv run --locked --no-sync pytest tests/unit`
     - 单测全部通过 mock/fake subprocess 与临时目录完成，严禁联网下载脚本或触碰真实用户配置目录。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `r1` ｜ 分配编号 `A01-T01` ｜ 执行者 `后端开发`（`0SJ69C0E400KY`，`antigravity/gemini-4-neon/high`）｜ 授权依据：频道 `0SJ620RDC01VH` `seq: 5`
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua-1217-2` ｜ 分支 `conflua/1217-2` ｜ 基线 `ac95ef29`
- 回报位置与渠道：写入本文件「Progress and submission / 进展与交付」并在 Conflua 频道 `0SJ620RDC01VH` 向 `@产品`（`0SJ62JMPR03GD`）汇报且引用派发消息。
- 接收记录：2026-12-17 09:12:00 后端开发（`0SJ69C0E400KY`）已接收分配 `A01-T01`（频道任务 `T1` / `0SJ65PYBM024Z`），已核对工作区 `D:/SourceCodes/mywork/conflua-1217-2`（分支 `conflua/1217-2`，基线 `ac95ef29`），并将 `T1` 状态更新为 `in_progress`。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成实施并通过全部必跑检查，无阻塞，等待主责审查验收并解封 `T02`。
- 交付：
  - **新增文件**：
    - `src/conflua/application/dto/agent_setup.py`：完整 Pydantic 契约 DTO（严格对齐总计划第 2.2 节 camelCase JSON 别名与 `StartAgentInstallRequest` 严格布尔 `confirmed: Literal[True]` + `extra="forbid"` 校验）
    - `src/conflua/application/errors/agent_setup.py`：`AgentSetupError`、`LocalOnlyOperationError`（`local_only_operation`）、`AgentInstallConflictError`（`agent_install_in_progress`）、`AgentInstallNotFoundError`（`agent_install_not_found`）、`AgentNotInstalledError`（`agent_not_installed`）、`InstallerUnavailableError`（`installer_unavailable`）、`LoginTerminalUnavailableError`（`login_terminal_unavailable`）
    - `src/conflua/application/agent_setup/{__init__.py,ports.py,service.py}`：`AgentSetupService`、`InstallCancellation`、`InstallExecutionResult`、`ProbeSnapshot` 与端口协议（含 15s TTL 探测缓存及路径变更/手动失效、单智能体防并发重入、有界 400 行 / 500 字符截断 / `logCursor` 增量日志缓冲、取消与 `close()` 进程树清理、装后强制重探测与 `on_install_succeeded` 插件同步回调、远端只读降级字段脱敏）
    - `src/conflua/infrastructure/agent_setup/{__init__.py,catalog.py,locator.py,runner.py}`：
      - `catalog.py`：四端（`codex` / `antigravity` / `grok` / `claude`）× 三平台（`windows` / `macos` / `linux`）静态官方免 Node 安装白名单、备选命令、登录/校验命令与 Windows Claude Git Bash 前置探测
      - `locator.py`：`resolve_agent_executable`、`fallback_agent_executable`、`refreshed_user_path_dirs`（Windows 注册表 `HKCU`/`HKLM` 展开、macOS/Linux 常见 bin 目录）、`default_executable_candidates` 与 `probe_agent_version`（3.0s 超时、复用各 runtime 安全包装器）
      - `runner.py`：`LocalAgentEnvironmentInspector` 与 `LocalAgentInstaller`（Windows 优先 `pwsh` 其次 `powershell.exe`，`curl.exe -fsSL` 或 `urllib.request` 下载官方脚本 + UTF-8 BOM 包装脚本设置 `Tls12` 与 `[System.Net.WebRequest]::DefaultWebProxy`，`CODEX_NON_INTERACTIVE=1`，POSIX `curl -fsSL` + `sh`/`bash` + `start_new_session=True`，Windows `taskkill /T /F` 与 POSIX `os.killpg` 进程树终止，三平台白名单登录终端拉起）
    - `tests/unit/application/test_agent_setup_service.py`：服务层契约序列化、严格校验、TTL 缓存、防并发、有界增量日志、装后重探测与插件同步、失败/超时/取消/`close()`、登录终端与远端脱敏单测（8 项）
    - `tests/unit/infrastructure/test_agent_setup_runner.py`：白名单目录、Git Bash 前置探测、统一路径回退与 runtime 包装器安全校验、版本探测、Windows/POSIX 安装执行与代理包装脚本、进程树取消与超时、三平台登录终端单测（26 项）
  - **修改文件**：
    - `src/conflua/infrastructure/codex/rpc.py`：`_launch_command` 接入 `fallback_agent_executable("codex", ...)`，保留原有 `.cmd`/`.bat`/`.ps1` 安全校验
    - `src/conflua/infrastructure/acp/rpc.py`：`_fallback_acp_executable` 复用统一回退（补齐 `agy` 的 Windows `%LOCALAPPDATA%\agy\bin\agy.exe` 与 POSIX `~/.local/bin/agy`），保留 `.ps1` 拒绝检查
    - `src/conflua/infrastructure/claude/protocol.py`：`resolve_claude_command` 复用统一回退，保留 `.cmd`/`.bat`/`.ps1` 安全校验
    - `src/conflua/bootstrap/plugin_sync.py`：`_sync_safely` 统一复用 `resolve_agent_executable` 覆盖四端，并新增 `sync_host_plugin_async(runtime, config, resources, user_root)` 供冻结态桌面端单宿主异步插件同步
    - `tests/unit/bootstrap/test_plugin_sync.py`：修正既有 `shutil.which` 宽泛 mock 并新增 `codex`/`agy` 默认目录回退与 `sync_host_plugin_async` 单测（+2 项）
- 版本和证据：
  - 工作区：`D:/SourceCodes/mywork/conflua-1217-2`（分支 `conflua/1217-2`，基线 `ac95ef29`，未执行 `git commit`）
  - 与并发任务 `T03` 的 `web/src/services/agentSetupApi.ts` 已核对全部 DTO camelCase 字段名，零偏差。
  - 文件范围核对：未改动 `src/conflua/interfaces/http/`、`src/conflua/bootstrap/{dependencies,http,desktop}.py`、`web/`、`help/`。
- 检查和验收：
  - `uv run --locked --no-sync mypy src tests` → `Success: no issues found in 472 source files`（退出码 `0`）
  - `uv run --locked --no-sync ruff check .` → `All checks passed!`（退出码 `0`）
  - `uv run --locked --no-sync ruff format --check .` → `1100 files already formatted`（退出码 `0`）
  - `uv run --locked --no-sync pytest tests/unit` → `1264 passed in 62.50s`（退出码 `0`，全部使用 mock/fake subprocess 与临时目录，无真实联网或用户目录修改）
  - `git diff --check -- src tests docs/task/20261217-agent-install-assistant/T01-backend-agent-setup-engine.md` → 通过（退出码 `0`）
- 风险与未完成项：
  - `T02` 接入说明：`AgentSetupService` 已提供 `get_all_setup`、`get_agent_setup`、`invalidate_cache`、`start_install`、`get_install_status`、`cancel_install`、`open_login_terminal` 与 `close()`（供 lifespan shutdown 清理活跃子进程），且 6 个错误类均在 `conflua.application.errors.agent_setup` 就绪。
  - 其余 HTTP 路由、本机同源守卫、依赖装配与桌面冻结态回调注册按拆分范围留待 `T02` 实施。
