# Task / 子任务 T01：cross-edition-updater

最后修改时间: 2026-12-23 22:53:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20261223-tauri-transition-and-macos-signing.md](../../intent/20261223-tauri-transition-and-macos-signing.md)
  - 总计划：[20261223-tauri-transition-and-macos-signing.md](../../plan/20261223-tauri-transition-and-macos-signing.md)（`rev-1`）
  - 对应频道任务：`T2`（`0SM9WZFT40C2S`，父任务 `T1` / `0SM9WY8980DKM`）
- **交付目标与验收**：
  - 使过渡版 PyWebView 更新器在后续纯 Tauri Release 不再提供 PyWebView 资产时，能自动匹配对应平台 Tauri 资产并完成校验、原地替换（或 NSIS 桥接并拉起新装程序），打通 `v0.228.0 → 过渡版 → 纯 Tauri` 两跳升级闭环。
  - 对应意图验收标准：`A01`。
- **可写范围与前置依赖**：
  - **直接前置依赖**：无（基线 `2e7bdc0d`）。
  - **可写文件边界**：
    - `src/conflua/bootstrap/desktop/host/update/release.py`
    - `src/conflua/bootstrap/desktop/host/update/archive.py`
    - `src/conflua/bootstrap/desktop/host/update/operations.py`
    - `src/conflua/bootstrap/desktop/host/update/manager.py`
    - `src/conflua/bootstrap/desktop/host/update/bridge.py`
    - `tests/unit/bootstrap/desktop/host/test_update.py`
  - **共享约束**：不得修改 `scripts/`、`desktop/`、`web/` 或 `.github/`；保留既有 Tauri→Tauri 更新行为与 SHA-256 强制校验，不放宽路径穿越或非受信任 GitHub 域名检查。
- **实施步骤与检查入口**：
  1. 在 `release.py` 为 `ReleaseAssetCandidate` 新增 `target_shell_edition: ShellEdition = "pywebview"` 字段；在 `extract_desktop_release_candidate()` 中：
     - 当 `shell_edition == "pywebview"` 时，优先匹配 `conflua-<ver>-<suffix>.zip`（`target_shell_edition="pywebview"`）；
     - 若该 Release 不含 PyWebView 资产，则按平台回退匹配 Tauri 资产：Windows 依次尝试 `conflua-<ver>-windows-x64-tauri-setup.exe`（`asset_kind="nsis"`）与 `conflua-<ver>-windows-x64-tauri.zip`（`asset_kind="zip"`），macOS 尝试 `conflua-<ver>-macos-<arch>-tauri.zip`（`asset_kind="zip"`），均标记 `target_shell_edition="tauri"`。
     - 当 `shell_edition == "tauri"` 时，保持现有优先级并标记 `target_shell_edition="tauri"`。
  2. 在 `operations.py` 与 `manager.py` 中，将缓存验证、下载后归档验证和安装解压统一改为以 `candidate.target_shell_edition` 调用 `validate_desktop_archive` / `extract_desktop_archive`，使 PyWebView 进程能够正确校验并原地替换成 Windows Tauri 目录或 macOS Tauri `Conflua.app`，同时保留“PyWebView 资产不得混装 Tauri 布局”的互检语义。
  3. 在 `bridge.py` 的 `build_windows_nsis_bridge_script()` 中，补充 `/S` 静默安装退出码为 `0` 后的拉起兜底逻辑（探测 `$env:LOCALAPPDATA\Conflua\conflua.exe`，若尚未运行则启动并写入 `updater.log`）。
  4. 在 `tests/unit/bootstrap/desktop/host/test_update.py` 补全单元测试：
     - 过渡版 PyWebView 面对同时含 PyWebView + Tauri 的 Release 优先沿用 PyWebView，面对仅含 Tauri 资产（Windows ZIP / Windows NSIS / macOS amd64 & arm64 ZIP）的纯 Tauri Release 自动跨壳命中并标记 `target_shell_edition="tauri"`；
     - PyWebView 客户端下载并原地提取校验 Windows/macOS Tauri 归档成功，同时仍拒绝篡改或残缺 Tauri 归档；
     - NSIS 桥接脚本包含静默安装成功后的拉起与日志逻辑。
  5. 必跑检查：
     - `uv run --locked --no-sync mypy src/conflua/bootstrap/desktop/host/update tests/unit/bootstrap/desktop/host/test_update.py`
     - `uv run --locked --no-sync ruff check . && uv run --locked --no-sync ruff format --check .`
     - `uv run --locked --no-sync pytest tests/unit/bootstrap/desktop/host/test_update.py`

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`conflua-tauri` worktree，分支 `conflua/tauri`，基线 `2e7bdc0d`（未执行 `git commit`）。
- 实际变更与偏差：
  - `src/conflua/bootstrap/desktop/host/update/release.py`：`ReleaseAssetCandidate` 新增 `target_shell_edition: ShellEdition = "pywebview"`；`extract_desktop_release_candidate()` 在 `shell_edition == "pywebview"` 时先匹配 PyWebView `.zip`（`target_shell_edition="pywebview"`），缺失（或 URL 不可信）时单向跨壳回退 Tauri 资产（Windows 优先 `-tauri-setup.exe` 再回退 `-tauri.zip`，macOS 匹配 `-tauri.zip`），均标记 `target_shell_edition="tauri"`；`shell_edition == "tauri"` 保持原行为且绝不回退 PyWebView。
  - `src/conflua/bootstrap/desktop/host/update/archive.py`：在 `extract_desktop_archive()` Windows `tauri` 分支补齐 `conflua-cli.exe` 文件存在性校验，与 macOS `conflua-cli` 校验对称（防止目录条目伪装通过 ZIP 清单检查）。
  - `src/conflua/bootstrap/desktop/host/update/operations.py`、`manager.py`：将 `is_cached_archive_valid`、`download_and_verify_archive`、`probe_cached_candidate`、`revalidate_or_discard_cached_archive`、`verify_and_stage_archive`、`stage_and_launch_update` 统一改为以 `candidate.target_shell_edition` 作为唯一事实源执行校验、缓存探查/复检与解压（`self._shell_edition` 仅传给 `fetch_and_probe_latest` 用于 Release 资产匹配），保留 PyWebView 3 参 `extract_fn` 兼容分支、同轨道防混装、强制 SHA-256 与受信任 GitHub 域名校验。
  - `src/conflua/bootstrap/desktop/host/update/bridge.py`：在 `build_windows_nsis_bridge_script()` 中于 `$proc.ExitCode -ne 0` 判断之后补充 `$env:LOCALAPPDATA\Conflua\conflua.exe` 兜底检查与拉起逻辑（短轮询 `Get-CimInstance Win32_Process` 核对精确路径，未运行时 `Start-Process` 启动并记录 `updater.log`，检查/启动异常捕获记日志而不影响安装退出码）。
  - `tests/unit/bootstrap/desktop/host/test_update.py`：更新原“PyWebView 永远拒绝 Tauri-only Release”断言，补齐双平台（Windows / macOS `amd64` & `arm64`）双版本优先、跨壳匹配与不可信 URL 跳过、Windows ZIP 跨壳下载/缓存复检/重启探查/解压与残缺包/目录伪装拦截、Windows NSIS 跨壳强制 SHA-256/迁移标记/桥接脚本装后拉起兜底、macOS ZIP 跨壳升级与防混装拦截共 4 组单测。
  - 偏差说明：无业务逻辑偏差；因工作区最初无 `.venv`，按 `make deps` 执行了 `uv sync --all-groups --all-extras --locked` 补齐本地环境。
- 检查结果：
  - `uv run --locked --no-sync mypy src/conflua/bootstrap/desktop/host/update tests/unit/bootstrap/desktop/host/test_update.py`：通过（`Success: no issues found in 10 source files`）。
  - `uv run --locked --no-sync ruff check src/conflua/bootstrap/desktop/host/update tests/unit/bootstrap/desktop/host/test_update.py`：通过（`All checks passed!`）。
  - `uv run --locked --no-sync ruff format --check src/conflua/bootstrap/desktop/host/update tests/unit/bootstrap/desktop/host/test_update.py`：通过（`10 files already formatted`）。
  - `uv run --locked --no-sync pytest tests/unit/bootstrap/desktop/host/test_update.py`：通过（`28 passed in 22.23s`）。
  - `git diff --check -- src/conflua/bootstrap/desktop/host/update tests/unit/bootstrap/desktop/host/test_update.py`：通过（无空白/冲突问题）。
  - 全仓 `uv run --locked --no-sync ruff check .`：当前仅命中并行任务 `T02` 在改文件（`scripts/desktop_build.py` 3 处、`tests/unit/packaging/test_desktop_build.py` 2 处、`tests/unit/packaging/test_desktop_restart.py` 2 处），未越界修改；待并行合流后由 `T05` 统一跑通全仓门禁。
- 风险与阻塞：无本任务阻塞。Windows NSIS 桥接脚本实机 PowerShell 执行与双平台端到端两跳模拟验收归属 `T05`。
