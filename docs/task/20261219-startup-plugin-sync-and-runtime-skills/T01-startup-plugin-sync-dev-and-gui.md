# Task / 子任务 T01：startup-plugin-sync-dev-and-gui

最后修改时间: 2026-12-19 20:47:21

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：[20261219-startup-plugin-sync-and-runtime-skills.md](../../intent/20261219-startup-plugin-sync-and-runtime-skills.md)、[20261219-startup-plugin-sync-and-runtime-skills.md](../../plan/20261219-startup-plugin-sync-and-runtime-skills.md)（任务 ID：`T01`，方案修订：`rev-1`）
- 交付与验收：确保 Conflua 在开发态（`make desktop`、`make webapi` / `conflua.server`）与 GUI 冻结态启动时均自动分发自带 `plugins/conflua`，修复开发态 `mcp.json` 渲染 `command + args` 问题与同版本自愈逻辑，覆盖 `A01`。
- 工作范围与直接依赖：
  - 直接前置任务：无
  - 可写文件：`src/conflua/bootstrap/plugin_sync.py`、`src/conflua/bootstrap/desktop.py`、`src/conflua/server.py`、`src/conflua/bootstrap/reload.py`（仅按需避免 `--reload` 重复触发）、`tests/unit/bootstrap/test_plugin_sync.py`、`tests/unit/bootstrap/test_desktop.py`、`tests/unit/bootstrap/test_server.py`、`tests/unit/interfaces/test_agent_setup_routes.py`
  - 共享约束：不得修改 `src/conflua/infrastructure/runtimes/`、`src/conflua/application/capabilities/`、`web/` 或 `scripts/agent.py`。
- 技术方案与检查：
  1. 改造 `plugin_sync._stage()`：通过 `resolve_conflua_mcp_command()` 获取 `(command, args)` 并同时写入 `.claude-plugin/mcp.json` 与 `.codex-plugin/mcp.json`；将 `command + args` 共同纳入 `stage` 目录哈希，确保开发态与冻结态互不冲突。
  2. 改造 `_needs_same_version_mcp_repair()`：除检查绝对路径 `command` 是否存在外，同时检查 `args` 是否与预期匹配（保留裸命令名 `"conflua"` 只读跳过不变）。
  3. 改造 `desktop.py`：移除 `start_plugin_sync()` 与 `on_agent_install_succeeded` 的 `_is_frozen()` 限制。
  4. 改造 `server.py` / `reload.py`：在服务端正常启动时触发一次 `start_plugin_sync()` 并向 `build_app()` 注入 `on_agent_install_succeeded` 回调；保证 `pytest` 直接调用 `build_app()` 零副作用，且 `--reload` 热重载子进程不重复拉起同步线程。
  5. 更新并补充单测（覆盖开发态/冻结态 staging、启动触发、`args` 自愈、单宿主故障隔离）。
  - 检查入口：`uv run --locked --no-sync pytest tests/unit/bootstrap/test_plugin_sync.py tests/unit/bootstrap/test_desktop.py tests/unit/bootstrap/test_server.py tests/unit/interfaces/test_agent_setup_routes.py` 及 `ruff` / `mypy`。
  - 风险：严禁单测触碰真实 `~/.codex`/`~/.claude`/`~/.grok`/`~/.gemini` 目录。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `rev-1`、分配编号 `T01-A1`、执行者 `启动同步开发 (0SJZS388403QT)`、频道任务 `T1 (0SJZR9VCW03CN)`、授权依据 `0SJCC2WC403JX seq: 33`
- 工作区、基线和前置版本：`/Users/hui/Documents/SourceCodes/conflua`、`develop@2f392839`、无前置任务
- 回报位置与渠道：本文件「Progress and submission」章节 + Conflua 频道 `0SJCC2WC403JX`
- 接收记录：2026-12-19 20:36 由 `启动同步开发 (0SJZS388403QT)` 接收 `T01-A1`（频道任务 `T1` 已置为 `in_progress`，授权依据 `0SJCC2WC403JX seq: 33`，派发消息 `seq: 34`）。已核对工作区 `/Users/hui/Documents/SourceCodes/conflua`、基线 `develop@2f392839` 及互斥文件范围，开始实施。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成实施与自检（无阻塞），待主责审查验收
- 交付：
  1. `src/conflua/bootstrap/plugin_sync.py`：
     - 新增 `_resolve_mcp_command()` 复用 `resolve_conflua_mcp_command()`，冻结态返回 `(resolve_frozen_cli_executable(...), ["mcp"])`，开发态返回 `(executable, ["-m", "conflua.cli", "mcp"])`。
     - `_stage()` 同时写入 `.claude-plugin/mcp.json` 与 `.codex-plugin/mcp.json` 的 `command` 与 `args`，并将 `[mcp_command, mcp_args]` 共同纳入 SHA-256 哈希与 `-v5` stage 目录名，避免开发态与冻结态互相覆盖。
     - `_needs_same_version_mcp_repair()` 扩展为同时校验绝对路径 `command` 存在性与 `args` 是否匹配当前模式预期（含 Claude 行内 `mcpServers` 缺失 `args` 时回退读取 `readFromFolder`/`installPath` 的 `mcp.json`），同时保持裸命令名 `"conflua"` 只读快路径不变。
     - 新增 `has_bundled_plugin()` 校验 `plugins/conflua` 与双市场清单存在有效后，`start_plugin_sync()` / `sync_host_plugin_async()` 才启动后台线程；单宿主异常（含 `OSError(errno.ENOEXEC, "Exec format error")`）保持在 `_sync_safely()` 内隔离记 warning，不阻塞启动。
  2. `src/conflua/bootstrap/desktop.py`：移除 `start_plugin_sync()` 与 `on_agent_install_succeeded` 回调注入的 `_is_frozen()` 限制，开发态与 GUI 冻结态桌面端均异步分发自带插件并在 Agent 安装成功后触发单宿主同步。
  3. `src/conflua/server.py`：在 `main()` 入口统一调用 `_start_server_plugin_sync(settings)`（`--reload` 仅在父监控进程触发一次，热重载子进程执行 `create_server_app()` 不重复触发）；`create_server_app()` 向 `build_app()` 注入 `on_agent_install_succeeded` 回调；`build_app()` 本身保持零自动同步副作用。未需改动 `src/conflua/bootstrap/reload.py`。
  4. `tests/unit/bootstrap/test_plugin_sync.py`、`tests/unit/bootstrap/test_desktop.py`、`tests/unit/bootstrap/test_server.py`、`tests/unit/interfaces/test_agent_setup_routes.py`：更新原“仅冻结态触发”契约单测为开发态/冻结态全覆盖，新增开发态/冻结态 staging 与哈希隔离、同版本 `args` 不匹配自愈、裸命令名只读快路径、`Exec format error` 隔离、缺失自带插件跳过、`server.main()` / `create_server_app()` / `build_app()` 隔离等单测（全部通过 mock 与 `tmp_path` 隔离，零触碰真实 `~/.codex`/`~/.claude`/`~/.grok`/`~/.gemini`）。
- 版本和证据：
  - 工作区 `/Users/hui/Documents/SourceCodes/conflua`，基线 `develop@2f392839`（未提交，按约束未执行 `git commit`）。
  - 修改文件（均在授权可写范围内，共 7 个代码/测试文件 + 本子任务文档）：
    - `src/conflua/bootstrap/plugin_sync.py` (+92/-29)
    - `src/conflua/bootstrap/desktop.py` (+10/-11)
    - `src/conflua/server.py` (+38/-2)
    - `tests/unit/bootstrap/test_plugin_sync.py` (+224/-35)
    - `tests/unit/bootstrap/test_desktop.py` (+14/-14)
    - `tests/unit/bootstrap/test_server.py` (+105/-3)
    - `tests/unit/interfaces/test_agent_setup_routes.py` (+11/-15)
- 检查和验收（对照 `A01`）：
  - `uv run --locked --no-sync pytest tests/unit/bootstrap/test_plugin_sync.py tests/unit/bootstrap/test_desktop.py tests/unit/bootstrap/test_server.py tests/unit/interfaces/test_agent_setup_routes.py` → **162 passed in 2.83s**
  - `uv run --locked --no-sync pytest tests/unit/bootstrap/test_development_reload.py` → **8 passed in 0.20s**
  - `uv run --locked --no-sync ruff check <7 modified files>` → **All checks passed!**
  - `uv run --locked --no-sync ruff format --check <7 modified files>` → **7 files already formatted**
  - `uv run --locked --no-sync mypy <7 modified files>` → **Success: no issues found in 7 source files**
- 风险与未完成项：
  - 全仓 `make check` / `make test` 及本机实机启动验证归属 `T04` 集成阶段执行（当前工作区同时存在 `T02`/`T03` 并行改动）。
  - 按已锁定决策 D02，开发态 `plugin_sync` 指向 `~/.conflua/plugin-stage/<version>-<hash>-v5`；若后续在同一机器运行 `make install`，`scripts/agent.py check` 仍会检测市场源差异（已在总意图风险 1 登记）。
