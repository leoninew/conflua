# Plan / 计划：windows-zip-autoupdate

最后修改时间: 2026-12-25 15:05:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图：[20261225-windows-zip-autoupdate.md](../intent/20261225-windows-zip-autoupdate.md)（`Accepted`，验收 `A01`–`A07`）。
- 工作区与基线：主工作区仓库根目录 `D:/SourceCodes/mywork/conflua`，分支 `develop`，起始基线 `d160d4b5`。

## Technical decisions / 技术设计与决策

- **C01（双匹配资产发现与 Windows 目标恢复）**：
  - `src/conflua/bootstrap/desktop/host/update/release.py`：
    - `DesktopPlatformTarget` 恢复 `system: Literal["windows", "macos"]`、`architecture: Literal["x64", "amd64", "arm64"]`。
    - `detect_desktop_target()` 恢复 `win32` + `{"amd64", "x86_64"}` → `DesktopPlatformTarget(system="windows", architecture="x64")`，继续保持 macOS `amd64`/`arm64`，其余平台返回 `None`。
    - 新增 `expected_desktop_asset_names(version, target) -> tuple[str, ...]`，固定按顺序返回 `(f"conflua-{version}-{target.suffix}.zip", f"conflua-{version}-{target.suffix}-tauri.zip")`；保留 `expected_desktop_asset_name(version, target)` 返回当前发布的 `-tauri.zip` 名称以兼容调用方。
    - `extract_desktop_release_candidate()` 依次尝试 `expected_desktop_asset_names()`：命中第一个存在于 `assets` 中的候选资产，校验其 `browser_download_url` 属于可信 GitHub 域名（若首选命中但 URL 不可信则拒绝该候选，不误降级绕过校验；若首选不存在则回退 `-tauri.zip`），并按实际命中的资产名查找对应的 `<asset_name>.sha256`。
- **C02（Windows 便携 ZIP 校验、解压与纯 Tauri PowerShell 替换）**：
  - `src/conflua/bootstrap/desktop/host/update/archive.py`：
    - `validate_desktop_archive()` 按 `target.system` 分流：Windows 要求 `conflua/conflua.exe`、`conflua/conflua-cli.exe` 及至少一个 `conflua/_internal/...` 条目（不接受旧 PyWebView 布局）；macOS 保持现有 `Conflua.app` Tauri 布局校验。
    - `extract_desktop_archive()` 在 Windows 上先执行 `validate_desktop_archive()`，再解压到临时目录并校验 `conflua/conflua.exe`、`conflua/conflua-cli.exe` 为文件且 `conflua/_internal` 为目录，返回 `stage_dir / "conflua"`；macOS 保持 `ditto` 逻辑不变。
  - `src/conflua/bootstrap/desktop/host/update/installer.py`：
    - `detect_install_capability()` 恢复 `win32` 分支：以 `exe_path.parent` 为 `install_root`；若检测到 `uninstall.exe` / `Uninstall.exe` 则返回 `InstallCapability(False, install_root, "nsis_managed")`（防止桥接器误操作 NSIS 安装目录）；若缺少 `conflua.exe` 或 `_internal/` 返回 `unexpected_layout`；若 `install_root` 或其父目录不可写返回 `install_dir_not_writable`；否则返回 `InstallCapability(True, install_root)`。
    - 恢复 `_ps_quote`、`_resolve_windows_powershell`、`_windows_updater_creation_flags` 与 `build_windows_updater_script()`（纯 Tauri 版：等待 `old_pid` + `extra_wait_pids` 退出，清理同目录残留 `conflua-cli.exe`，跨卷复制至同盘临时目录，25×400ms 重试备份旧目录并原子换入新目录，失败回滚旧目录并重新拉起 `conflua.exe`，成功后清理备份与暂存目录，全程记录 `updater.log`）。
    - `launch_external_updater()` 在 `target.system == "windows"` 时写入 `apply-update-{version}.ps1`（`utf-8-sig`）并隐藏无窗口启动 PowerShell（剥离 PyInstaller 环境变量）。
  - `src/conflua/bootstrap/desktop/host/update/__init__.py` 导出新增/恢复的公开符号。
- **C03（构建、发布与 CI 13 项资产契约）**：
  - `scripts/desktop_build.py`：`main()` 移除 Windows 跳过归档的早退分支，使 Windows 与 macOS 一致在验证与 CLI 冒烟通过后产出 `dist/conflua-<ver>-windows-x64-tauri.zip` + `.sha256`；保留 `dist/conflua/` 目录并在 `GITHUB_OUTPUT` 同时输出 `package`、`artifact_name`、`archive`、`sha256`。
  - `scripts/desktop_restart.py`：非 `--fast` 模式统一日志提示为校验并归档 Release ZIP。
  - `Makefile`：同步 `help` 中 `desktop-build` 说明。
  - `scripts/release.py`：`expected_release_asset_names()` 增补 `conflua-{clean}-windows-x64-tauri.zip` 与 `.sha256`（11 → 13 项）。
  - `.github/workflows/build-desktop.yml`：`build-windows-tauri` 校验并上传 Windows ZIP + `.sha256`（tag 发布走 `conflua-<ver>-windows-x64-tauri` 汇总进 Draft Release，非 tag CI 走 `windows-tauri-conflua-...` Workflow Artifact）；`release` job 强制校验并上传 11 项桌面资产。
  - `.gitlab-ci.yml`：同步校验、上传 `conflua-windows-x64-tauri.zip` 与 `.sha256` 至 Generic Packages、job artifacts 与 GitLab Release 链接。
- **C04（文档与测试同步）**：
  - 遵循 `testing-policy` 更新 `test_update.py`、`test_desktop_build.py`、`test_desktop_restart.py`、`test_release.py`（清理已失效的“不支持 Windows 便携 ZIP”旧断言，补充 Windows 便携更新端到端状态机、双匹配优先级与回退、ZIP 布局校验、PowerShell 脚本生成、NSIS 目录防误判、Windows 打包归档与 13 项资产单测）。
  - 同步更新 `docs/guide/{windows-desktop,macos-desktop,releases}.md`、`desktop/README.md` 与 `help/content/{,en/}{getting-started/install,reference/settings-updates}.md`。
- **C05（防 CWD 泄漏：外壳、sidecar 与更新脚本工作目录解耦，对应 `A06`）**：
  - `desktop/src/sidecar.rs` & `desktop/src/main.rs`：新增 `resolve_safe_working_dir(current_cwd, current_exe, override_cmd, fallback_dirs)`；当未设 `CONFLUA_DESKTOP_HOST_CMD`（非开发态）且当前工作目录位于可执行文件安装目录（Windows 为 `exe.parent()`，macOS `.app` 为外层 `.app` bundle）内时，在拉起 sidecar 前调用 `std::env::set_current_dir` 切至安装目录外的安全目录（优先用户主目录，回退系统临时目录），确保外壳、WebView2 与 sidecar 均不持有安装目录 CWD 句柄。
  - `src/conflua/bootstrap/desktop/host/sidecar.py`：在 `run_desktop_host()` 启动早期（冻结态 `sys.frozen`）增加二次兜底 `_detach_cwd_from_install_dir(active_user_root)`，若当前 `cwd` 仍位于安装目录内且 `active_user_root` 在安装目录外，则创建并 `os.chdir(active_user_root)`，确保所有托管智能体（`codex`/`agy`/`claude`/`grok`）与 MCP 子进程不再继承安装目录句柄。
  - `src/conflua/bootstrap/desktop/host/update/installer.py`：`build_windows_updater_script()` 新增 `launch_work_dir`（默认取 `updates_dir.parent`，由 `launch_external_updater` 传入 `updates_root.parent` 即 `~/.conflua`，若其位于安装目录内则回退父级/主目录），所有 `Start-ConfluaExe` 调用均传入 `$LaunchWorkDir` 而非 `$InstallDir`。
- **C06（外部更新替换失败落盘与重启后 UI 反馈，对应 `A07`）**：
  - `src/conflua/bootstrap/desktop/host/update/installer.py`：定义 `LAST_UPDATE_ERROR_FILENAME = "last-update-error.json"` 与 `PersistedApplyError`，提供 `read_last_update_error(updates_root, current_version=...)`（自动清理损坏、缺字段或 `version <= current_version` 的陈旧标记）与 `clear_last_update_error(updates_root)`。Windows PowerShell 与 macOS shell 外部更新脚本在替换安装目录失败时写入 `errorCode="install_dir_locked"`、在暂存缺失/新目录换入/未预期异常时写入 `errorCode="install_failed"`（UTF-8 无 BOM JSON，含 `version`/`errorCode`/`message`/`installDir`/`logPath`/`failedAt`；Windows 失败时额外向 `updater.log` 记录仍在运行的同目录 `conflua*.exe` 进程辅助排障），替换成功并拉起新版前删除该文件。
  - `src/conflua/bootstrap/desktop/host/update/{state,manager,__init__}.py`：`DesktopUpdateManager` 初始化时自动读取有效失败标记并置 `status="error"`（带 `persisted_apply_error=True`）；自动静默检查（`manual=False`）遇到未确认的持久安装失败时直接返回当前错误快照、不吞掉提示；用户显式点击「检查更新」（`manual=True`）或发起新安装时清除标记并恢复正常检查（自动命中已缓存的本地 ZIP，无需重下）。
  - `web/src/components/AboutInfoContent.vue` & `web/src/i18n/{zh-CN,en}.ts`：在 `mapUpdateErrorMessage()` 增加 `install_dir_locked` 与 `install_failed` 映射，补充中英明确提示文案。

## Implementation steps / 实施步骤

1. **后端更新引擎**：修改 `src/conflua/bootstrap/desktop/host/update/{release,archive,installer,__init__}.py`，实现 Windows 目标检测、双匹配、Windows Tauri ZIP 校验/解压与 PowerShell 原地替换。
2. **构建、发布与 CI**：修改 `scripts/desktop_build.py`、`scripts/desktop_restart.py`、`Makefile`、`scripts/release.py`、`.github/workflows/build-desktop.yml`、`.gitlab-ci.yml`。
3. **指南与帮助文档**：更新 `docs/guide/{windows-desktop,macos-desktop,releases}.md`、`desktop/README.md` 与 `help/content/{,en/}{getting-started/install,reference/settings-updates}.md`。
4. **单元测试与门禁**：更新 4 份测试文件，运行全仓 `make check`、`make test`、帮助文档构建及本机 Windows 打包验证。
5. **验证与收口**：创建 `docs/verification/20261225-windows-zip-autoupdate.md` 记录真实命令、结果与风险，并在频道汇报。
6. **追加实施 T01（工作目录隔离）**：实现 `desktop/src/{sidecar.rs,main.rs}`、`src/conflua/bootstrap/desktop/host/sidecar.py` 与 `installer.py` 的 CWD 解耦，补充 Rust 与 Python 单测。
7. **追加实施 T02（失败落盘与前端反馈）**：实现 `installer.py` / `state.py` / `manager.py` 的 `last-update-error.json` 读写清理与 `manual=False` 防吞错，以及 `AboutInfoContent.vue` + 中英 i18n 文案与前后端单测。
8. **追加验收 T03（三端门禁与实机脚本复验）**：运行 Python（`mypy`/`ruff`/`pytest`）、Rust（`cargo fmt`/`clippy`/`test`）、Web（`typecheck`/`lint`/`format`/`vitest`）及 PowerShell 5.1 实机锁文件写入 `last-update-error.json` 演练，更新 `docs/verification/20261225-windows-zip-autoupdate.md` 并在频道收口汇报。

## Checks and review / 检查与审查记录

- 计划质量门禁：`make check`、`make test`、`cd help && corepack pnpm build`、本机 Windows `desktop_build.py` 打包/ZIP 归档验证、`git diff --check`。
- 实际检查结果将在 `docs/verification/20261225-windows-zip-autoupdate.md` 如实记录。
