# Task T01 / 任务 T01：ACP 离线摘要缓存、Windows 内置控制台 MCP 入口与 `agy` 插件去重

最后修改时间: 2026-12-07 15:56:30

## References / 引用

- Intent: `docs/intent/20261207-acp-presence-cache-and-console-mcp.md`
- Plan: `docs/plan/20261207-acp-presence-cache-and-console-mcp.md`
- 历史架构不变量：`docs/intent/20261129-antigravity-presence-and-member-resume.md`、`docs/intent/20261130-windows-zero-flash-cli-shim.md`、`docs/intent/20261130-packaged-skill-mcp-readiness.md`

## Scope and ownership / 范围与职责

- 负责人：`后端开发`
- 覆盖验收标准：`A01`、`A02`、`A03`
- 修改范围（仅限以下路径）：
  - `src/conflua/infrastructure/acp/adapter.py`
  - `src/conflua/infrastructure/antigravity/driver.py`
  - `src/conflua/infrastructure/grok/driver.py`
  - `src/conflua/infrastructure/runtimes/hosted.py`
  - `src/conflua/bootstrap/plugin_sync.py`
  - `packaging/conflua.spec`
  - `packaging/conflua_com.cs`
  - `plugins/conflua/mcp_config.json`（删除）
  - `scripts/binary.py`
  - `scripts/refresh_plugin.py`
  - 相关单元测试（`tests/unit/infrastructure/acp/`、`tests/unit/infrastructure/antigravity/`、`tests/unit/bootstrap/test_plugin_sync.py`、`tests/unit/packaging/test_binary.py` 等）
  - 本文档「进展与交付」小节
- 禁止事项：
  - 严禁触碰正在运行的 `dist/conflua/` 目录（切勿对 `dist/` 执行 `pyinstaller`）。
  - 严禁改动 `web/`、`mobile/`、`gate/`、数据库迁移或版本号（`__init__.py` / `plugin.json`）。
  - 严禁改动用户主目录（`~/.gemini`、`~/.codex`、`~/.conflua`）。
  - 严禁执行 `git commit` 或 `git push`。

## Detailed requirements / 详细要求

### 1. ACP 离线会话摘要 TTL 缓存与并发收敛（A01）
1. 在 `src/conflua/infrastructure/acp/adapter.py` 新增 `SUMMARY_CACHE_TTL_SECONDS = 300.0`，并在 `AcpRuntimeAdapter.__init__`（及 `AntigravityRuntimeAdapter`、`GrokRuntimeAdapter`）支持可选 `summary_cache_ttl_seconds: float = SUMMARY_CACHE_TTL_SECONDS`。
2. 增加 `self._summary_lock = Lock()` 与 `self._summaries_cache: tuple[float, dict[str, AcpSessionSummary]] | None = None`，实现单飞刷新与二次检查（不嵌套持有 `self._lock` 跨越 RPC，避免死锁）。
3. 行为契约：
   - `inspect_sessions()`：存活 worker 始终实时读 `self._workers`；离线会话优先命中有效缓存（0 次 `session/list` 冷启），过期或首次时合并执行一次 `_list_summaries(None)`；刷新前检查 `cancelled()`。
   - `find_session()` / `inspect()`：存活 worker 直接返回；离线会话复用有效缓存（缺失或过期时刷新）。
   - `list_sessions(working_path=None)`：显式刷新始终调用 `_list_summaries(working_path)`；当 `working_path is None` 时同步刷新 `_summaries_cache`。
   - `resume_session()`、`close_session()`：使用 `_find_summary(session_id, refresh=True)` 保持权威核验，绝不凭陈旧缓存误判；`create_session()` 与 `close_session()` 后刷新或失效缓存，避免新会话丢失或已删会话残留。
4. 注意排查并保持所有既有 `test_acp_adapter.py`、`test_antigravity_driver.py`、`test_acp_thread.py` 测试契约，同时新增覆盖缓存命中、TTL 过期、并发合并、取消短路、生命周期更新/失效的专项单元测试。

### 2. Windows 内置控制台入口 `_internal/conflua-cli.exe`（A02）
1. `packaging/conflua.spec`：
   - 保持顶层 `conflua.exe` 为 `console=False`、`exclude_binaries=True`。
   - Windows（`is_win`）下共用同一 `PYZ(desktop.pure)` 构建 `cli_executable = EXE(pyz, desktop.scripts, [], exclude_binaries=True, name="conflua-cli", console=True, contents_directory=".", icon=str(app_icon), target_arch=target_arch)`，并通过 `COLLECT` 放入 `_internal/conflua-cli.exe`（顶层仍无额外 `.exe`）。
   - macOS 分支保持不变。
2. `src/conflua/infrastructure/runtimes/hosted.py`：
   - 实现 `resolve_frozen_cli_executable(executable: Path | None = None) -> Path`：Windows 下若目标为 `conflua.exe` 且同目录 `_internal/conflua-cli.exe` 存在（`is_file()`），返回 `_internal/conflua-cli.exe`；其余情况返回原路径。
   - `resolve_conflua_mcp_command()` 在冻结态调用 `resolve_frozen_cli_executable()`。
3. `src/conflua/bootstrap/plugin_sync.py`：
   - 在冻结态解析插件 MCP 命令路径时复用 `resolve_frozen_cli_executable()`（若目标可执行文件同目录存在 `_internal/conflua-cli.exe` 则写入其绝对路径，否则回退原路径）。
4. `packaging/conflua_com.cs`：
   - 无参数调用时保持转发到同目录 `conflua.exe`（GUI 零黑窗）；
   - 带参数调用时若同目录 `_internal\conflua-cli.exe` 存在则优先转发到 `_internal\conflua-cli.exe`，否则回退到 `conflua.exe`。
5. `scripts/binary.py`：
   - 为 `main()` 增加可选参数 `--package PATH`（供隔离目录验证使用，默认仍为 `dist/conflua` 或 `dist/Conflua.app`）。
   - 增加纯标准库 PE 子系统检查函数 `read_pe_subsystem(path: Path) -> int`：
     - `validate_package()`（Windows）要求 `_internal/conflua-cli.exe` 存在，校验 `conflua.exe` 为 `IMAGE_SUBSYSTEM_WINDOWS_GUI (2)`、`_internal/conflua-cli.exe` 为 `IMAGE_SUBSYSTEM_WINDOWS_CUI (3)`；顶层仍严格仅允许 `conflua.exe` 与 `conflua.com`。
   - `smoke_cli()` 与 `smoke_mcp()` 在 Windows 下覆盖 `_internal/conflua-cli.exe`（CLI + stdio MCP）以及 `conflua.exe` / `conflua.com`（CLI）。

### 3. 移除 `plugins/conflua/mcp_config.json`（A03）
1. 删除 `plugins/conflua/mcp_config.json`；保留 `plugins/conflua/.mcp.json`、`plugin.json`、`.codex-plugin/plugin.json`、`.claude-plugin/plugin.json` 与全部 `skills/`。
2. `src/conflua/bootstrap/plugin_sync.py`：`_stage()` 仅改写 `.mcp.json`（移除对 `mcp_config.json` 的读写）。
3. `scripts/binary.py`：`validate_package()` 必选文件清单移除 `mcp_config.json`，并禁止包内残留 `resources/plugins/conflua/mcp_config.json`。
4. `scripts/refresh_plugin.py`：`MCP_FILES` 更新为 `{Path(".mcp.json")}`；`refresh()` 对 `destination != source` 且存在遗留 `mcp_config.json` 的安装目录予以清理（遵守 `dry_run`）。
5. 同步更新 `tests/unit/packaging/test_binary.py`、`tests/unit/bootstrap/test_plugin_sync.py`、`tests/unit/infrastructure/acp/test_hosted.py` 等单测。

## Verification commands / 验证命令

- `uv run --locked --no-sync mypy src tests`
- `uv run --locked --no-sync mypy migrations`
- `uv run --locked --no-sync ruff check .`
- `uv run --locked --no-sync ruff format --check .`
- `uv run --locked --no-sync pytest`
- `git diff --check`

## Progress and delivery / 进展与交付

- 2026-12-07，`#23`（`F-T01`）完成。派发基线为 `715d8de`，共享工作区实际验证于其直接后继 `71b5a70`，该提交为独立的 Codex/Web 提示修复。
- **A01**　Antigravity 与 Grok 的离线查询复用默认 300 秒的全量摘要，包含空列表和缺失会话。有效 worker 实时返回快照。并发冷读共享一次 `session/list`，等待者在取得刷新锁后复核取消状态。显式全量列表更新缓存，按目录列表独立查询。离线恢复、关闭重新核验，创建和关闭结束时使缓存失效。
- **A02**　Windows GUI 与内置控制台入口共用 `PYZ`。冻结态托管 MCP、插件 staging、有参 `.com` 优先选择 `_internal/conflua-cli.exe`，无参 `.com` 启动 GUI。`scripts/binary.py --package PATH --smoke` 可在指定包目录核验 GUI/CUI 子系统、三个 CLI 入口以及内置控制台的 stdio MCP 握手。
- **A03**　删除 `plugins/conflua/mcp_config.json`，staging 只渲染 `.mcp.json` 并使用新的缓存目录后缀，打包检查拒绝遗留文件。`refresh_plugin.py` 对独立安装目录清理该文件，保留 `.mcp.json` 中已配置的绝对命令路径，`--dry-run` 仅统计变动。
- **验证**　通过 `uv run --locked --no-sync` 执行 `mypy src tests`（388 个文件）、`mypy migrations`（8 个文件）、`ruff check .`、`ruff format --check .`（862 个文件）与 `pytest`（928 项通过）。额外执行 `pytest -q tests/integration tests/thread`（24 项通过）。`git diff --check` 通过。
- **交接**　R01 可开始独立审查。T01 的打包测试使用临时 PE 和模拟进程，隔离 Windows 实包、`.com` 转发、stdio MCP 握手与 `agy plugin validate` 由 T02 实机验收。
