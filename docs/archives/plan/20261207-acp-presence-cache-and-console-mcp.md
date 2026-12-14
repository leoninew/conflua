# Plan / 计划：消除 ACP 轮询进程风暴、Windows 无头 MCP 弹窗与 `agy` 重复 MCP 拉起

最后修改时间: 2026-12-07 15:56:30

## Intent reference / 意图引用

- `docs/intent/20261207-acp-presence-cache-and-console-mcp.md`（Status: `Accepted`）
- 关联既有约束：`docs/intent/20261129-antigravity-presence-and-member-resume.md`、`docs/intent/20261130-windows-zero-flash-cli-shim.md`、`docs/intent/20261130-packaged-skill-mcp-readiness.md`

## Overview / 总体架构方案

本次修复在 `develop` 共享工作区围绕三个正交切面落地，不涉及数据库迁移、前端或移动端改动：

### 1. ACP 离线会话摘要 TTL 缓存与并发单飞（`A01`）
- **文件**：
  - `src/conflua/infrastructure/acp/adapter.py`
  - `src/conflua/infrastructure/antigravity/driver.py`
  - `src/conflua/infrastructure/grok/driver.py`
- **关键设计**：
  - 在 `adapter.py` 定义 `SUMMARY_CACHE_TTL_SECONDS = 300.0`，并在 `AcpRuntimeAdapter.__init__`（及 `AntigravityRuntimeAdapter` / `GrokRuntimeAdapter`）增加可选参数 `summary_cache_ttl_seconds: float = SUMMARY_CACHE_TTL_SECONDS`。
  - 在 `AcpRuntimeAdapter` 增加：
    - `self._summary_lock = Lock()`（专用于摘要缓存读写与单飞刷新，绝不嵌套持有 `self._lock` 跨越 RPC）
    - `self._summaries_cache: tuple[float, dict[str, AcpSessionSummary]] | None = None`
  - 辅助方法：
    - `_update_summary_cache(summaries: list[AcpSessionSummary], *, full: bool)`：仅当 `full=True`（即 `working_path is None` 的全量 `session/list`）时整体写入 `(monotonic(), {s.session_id: s for s in summaries})`；局部刷新或单会话变更可按需更新/失效缓存。
    - `_get_all_summaries(*, refresh: bool = False, cancelled: Callable[[], bool] | None = None) -> dict[str, AcpSessionSummary]`：
      - 当 `not refresh` 且 `self._summary_cache_ttl_seconds > 0` 时，先快速检查有效缓存直接返回。
      - 需要刷新时获取 `self._summary_lock` 后做二次检查（double-checked locking），防止并发 presence tick 重复拉起多个 `agy.exe`；拉起前检查 `cancelled()`，若已取消直接返回 `{}` 或提前中止。
      - 调用 `self._list_summaries(None)` 并将结果写入 `self._summaries_cache`。
    - `_invalidate_summary_cache()`：清除 `self._summaries_cache = None`。
  - 各入口语义：
    - `inspect_sessions(session_ids, cancelled=cancelled)`：存活 worker 仍直接读取 `self._workers` 内存快照（实时无延迟）；离线 `missing` 列表调用 `_get_all_summaries(refresh=False, cancelled=cancelled)`，命中有效缓存时 **0 次子进程启动**。
    - `find_session(session_id)` / `inspect(session_id)`：先查 `self._workers`；离线时调用 `_find_summary(session_id, refresh=False)` 复用有效缓存（若未命中且缓存过期再刷新），避免单会话 `refresh_session_presence()` 触发多余冷启。
    - `list_sessions(working_path=None)`：显式列表刷新始终调用 `_list_summaries(working_path)` 获取权威最新列表；当 `working_path is None` 时同步刷新 `_summaries_cache`。
    - `resume_session(session_id, cwd=None)` 与 `close_session(session_id)`：调用 `_find_summary(session_id, refresh=True)` 保持权威核验，绝不凭陈旧缓存复活已删除会话；`close_session()` 与 `create_session()` 完成后调用 `_invalidate_summary_cache()`（或在 `create_session` 写入新会话信息并失效旧全量缓存，确保后续离线探测不丢新会话、不留已删会话）。

### 2. Windows 内置控制台入口 `_internal/conflua-cli.exe`（`A02`）
- **文件**：
  - `packaging/conflua.spec`
  - `packaging/conflua_com.cs`
  - `src/conflua/infrastructure/runtimes/hosted.py`
  - `src/conflua/bootstrap/plugin_sync.py`
  - `scripts/binary.py`
- **关键设计**：
  - **`packaging/conflua.spec`**：
    - 复用同一份 `pyz = PYZ(desktop.pure)`。
    - 保持主入口 `executable = EXE(pyz, desktop.scripts, [], exclude_binaries=True, name="conflua", console=False, ...)`（默认 `contents_directory="_internal"`，位于顶层 `dist/conflua/conflua.exe`）。
    - 仅在 Windows（`is_win`）下追加内置控制台入口：
      ```python
      cli_executable = EXE(
          pyz,
          desktop.scripts,
          [],
          exclude_binaries=True,
          name="conflua-cli",
          console=True,
          contents_directory=".",
          icon=str(app_icon),
          target_arch=target_arch,
      )
      ```
      通过 `COLLECT(executable, desktop.binaries, desktop.datas, [("conflua-cli.exe", cli_executable.name, "BINARY")], name="conflua")` 将 `conflua-cli.exe` 放进 `dist/conflua/_internal/conflua-cli.exe`。
      因 `contents_directory="."` 不注入 `pyi-contents-directory` 选项，PyInstaller 引导器直接从 `_internal/` 加载 `python312.dll` 并设 `sys._MEIPASS = <pkg>/_internal`，与 `resource_root()` 完全兼容；同时因 `console=True`，任何引导器/DLL 错误仅写 `stderr` 并返回非零退出码，绝不弹出 `MessageBoxW`。
  - **共享解析函数（`src/conflua/infrastructure/runtimes/hosted.py`）**：
    - 提供 `resolve_frozen_cli_executable(executable: Path | None = None) -> Path`：
      - `target = Path(sys.executable).absolute() if executable is None else executable`
      - 仅当 `sys.platform == "win32"` 时，若 `target.name.lower() == "conflua.exe"`，检查 `candidate = target.parent / "_internal" / "conflua-cli.exe"`，存在（`is_file()`）则返回 `candidate`，否则回退 `target`。
    - `resolve_conflua_mcp_command()` 在 `getattr(sys, "frozen", False)` 时返回 `(str(resolve_frozen_cli_executable()), ["mcp"])`。
    - `plugin_sync.py` 的 `start_plugin_sync()` 在冻结态计算插件 MCP 命令路径时同样调用 `resolve_frozen_cli_executable(Path(sys.executable).absolute())`（并在 `_stage` 的路径哈希中自然反映新可执行路径，注意单元测试中显式传入模拟 `executable` 给 `_sync_host` 时仍按传入路径解析——若该模拟路径旁存在 `_internal/conflua-cli.exe` 才切换，不存在则保持原样，不破坏现有单测）。
  - **`packaging/conflua_com.cs`**：
    - 当 `rawArgs` 非空且同目录下 `_internal\conflua-cli.exe` 存在时，优先转发到 `_internal\conflua-cli.exe`；当 `rawArgs` 为空（无参启动 GUI）或 `_internal\conflua-cli.exe` 不存在时，仍转发到 `conflua.exe`。
  - **`scripts/binary.py`**：
    - 新增可选 CLI 参数 `--package PATH`（默认仍为 `ROOT / "dist" / ("Conflua.app" if system == "macos" else "conflua")`），方便在隔离 `--distpath` 目录下运行校验与 `--smoke` 冒烟而不触碰运行中的 `dist/conflua`。
    - 新增纯标准库 `read_pe_subsystem(path: Path) -> int` 读取 Windows PE `OptionalHeader.Subsystem`（`IMAGE_SUBSYSTEM_WINDOWS_GUI = 2`、`IMAGE_SUBSYSTEM_WINDOWS_CUI = 3`）；在 `validate_package()`（Windows）中校验 `_internal/conflua-cli.exe` 存在，并在文件非空（或具有 `MZ` 头；注意现有单测 `create_package` 用 `touch()` 创建空桩文件，故可更新 `create_package` 写入最小合法 PE 头或严格校验真实 PE 头并补齐单测覆盖真实/错配 PE 子系统！推荐直接给 `create_package` 写极简合法 PE 桩头 + 专门的 PE 子系统错配拒绝单测，避免跳过校验！）。
    - `smoke_cli()` 与 `smoke_mcp()` 在 Windows 下同时覆盖 `conflua.exe`、`conflua.com` 与 `_internal/conflua-cli.exe`（尤其 `smoke_mcp` 重点覆盖 `_internal/conflua-cli.exe`）。

### 3. 移除 `plugins/conflua/mcp_config.json` 消除 `agy` 双开 MCP（`A03`）
- **文件**：
  - 删除 `plugins/conflua/mcp_config.json`
  - `src/conflua/bootstrap/plugin_sync.py`：`_stage()` 仅改写 `".mcp.json"`（不再读取不存在的 `"mcp_config.json"`）。
  - `scripts/binary.py`：`validate_package()` 必选清单移除 `resources/plugins/conflua/mcp_config.json`，并可显式拒绝意外残留的 `mcp_config.json`（可选，防止回流）。
  - `scripts/refresh_plugin.py`：`MCP_FILES` 改为 `{Path(".mcp.json")}`；在 `refresh()` 中当目标安装目录存在遗留的 `mcp_config.json`（且 `destination != source`）时同步清理（`dry_run` 仅计数不删除），便于开发者执行 `make skill` 即可清掉旧配置。
  - `tests/unit/packaging/test_binary.py` 与 `tests/unit/bootstrap/test_plugin_sync.py` 同步更新。

## Verification strategy / 验证策略

1. **单元测试**：
   - `tests/unit/infrastructure/acp/test_acp_adapter.py` & `tests/unit/infrastructure/antigravity/test_antigravity_driver.py`：验证离线 `inspect_sessions()` 多次轮询命中缓存（仅 1 次 `session/list`）、TTL 过期后重新拉取、并发调用合并为单次 RPC、`list_sessions()` 刷新缓存、`create_session()` / `close_session()` 失效缓存、`resume_session()` 保持权威核验。
   - `tests/unit/infrastructure/acp/test_hosted.py`：验证 Windows 冻结态下 `_internal/conflua-cli.exe` 存在时优先解析、不存在时回退、`conflua-cli.exe` 自身不重复拼接、非 Windows 保持原样。
   - `tests/unit/bootstrap/test_plugin_sync.py`：验证仅改写 `.mcp.json`、Windows 冻结态存在 `_internal/conflua-cli.exe` 时写入其路径、不存在时回退。
   - `tests/unit/packaging/test_binary.py`：验证 `_internal/conflua-cli.exe` 存在性与 PE 子系统校验（GUI=2 / CUI=3）、顶层仍禁止额外 `.exe`/`.com`、移除 `mcp_config.json` 依赖与 `--package` 隔离目录支持。
2. **全量质量门禁**：
   - `uv run --locked --no-sync mypy src tests`
   - `uv run --locked --no-sync mypy migrations`
   - `uv run --locked --no-sync ruff check .`
   - `uv run --locked --no-sync ruff format --check .`
   - `uv run --locked --no-sync pytest`
   - `git diff --check`
3. **隔离实机打包与插件冒烟（T02）**：
   - 在隔离目录 `build/verify-dist` 执行 `uv run --locked --no-sync pyinstaller --noconfirm --clean --distpath build/verify-dist --workpath build/verify-pyinstaller packaging/conflua.spec`（绝不触碰运行中的 `dist/conflua`）。
   - 执行 `uv run --locked --no-sync python scripts/binary.py --package build/verify-dist/conflua --smoke`，核验 PE 子系统、CLI、stdio MCP 与 `conflua.com` 转发。
   - 执行 `agy plugin validate plugins/conflua` 验证移除 `mcp_config.json` 后插件合法。
   - 验证结束后彻底清理 `build/verify-dist` 与 `build/verify-pyinstaller`。

## Task breakdown / 任务拆分

- **T01**：`docs/task/20261207-acp-presence-cache-and-console-mcp/T01-acp-cache-console-mcp-and-agy-dedup.md` — 后端开发实施 `A01`、`A02`、`A03` 及单测。
- **R01**：审查对 `T01` 执行独立只读审查。
- **T02**：`docs/task/20261207-acp-presence-cache-and-console-mcp/T02-verification-and-packaged-smoke.md` — 测试执行全量门禁与隔离实机打包冒烟，产出 `docs/verification/20261207-acp-presence-cache-and-console-mcp.md`。
