# Plan / 计划：windows-desktop-updater-fix

最后修改时间: 2026-12-14 10:42:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261214-windows-desktop-updater-fix.md`（`Accepted`）
- 验收编号：`A01`–`A05`

## Technical decisions / 技术设计与决策

1. **修复 Windows 外部更新器启动方式（解决 A01 / A03）**
   - 在 `src/conflua/bootstrap/desktop_update/installer.py` 中：
     - 将 Windows `creationflags` 从 `CREATE_NO_WINDOW | DETACHED_PROCESS` 改为 `CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP`（已在本机实测验证可后台无窗口执行 PowerShell 脚本）。
     - `powershell.exe` 优先定位 `%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe`（不存在时回退 `powershell.exe`），参数补充 `-NoLogo -NonInteractive`，保留 `-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File <script>`。
     - 启动子进程前构造干净环境变量 `_sanitized_updater_env()`：继承当前环境（保留 `USERPROFILE`、`APPDATA`、`LOCALAPPDATA`、`PATH` 等），剔除旧 PyInstaller 进程可能注入的内部变量（`_MEIPASS2`、`_PYI_APPLICATION_HOME_DIR`、`_PYI_ARCHIVE_FILE`、`_PYI_PARENT_PROCESS_LEVEL`、`_PYI_SPLASH_IPC`、`_PYI_CHILD_PROCESS`、`PYTHONHOME`、`PYTHONPATH` 等）。
2. **修复 Windows 跨盘符目录替换并提升健壮性（解决 A02 / A03）**
   - **双层保障（同盘暂存 + 脚本跨盘兜底）**：
     - 在 `manager.py` 的 `install_update()` 中，当 `capability.install_root` 存在时，优先将更新包解压至安装目录同盘同级临时目录：`install_root.parent / f".conflua-update-stage-{candidate.version}-{os.getpid()}"`（`detect_install_capability` 已验证 `install_root.parent` 可写）；解压或启动失败时在 `except` 中及时清理该暂存目录；启动时 `cleanup_stale_downloads()` 同时清理可能因异常断电遗留的 `.conflua-update-stage-*` 目录。
     - 在 `installer.py` 的 `build_windows_updater_script()` 中，仍显式比较 `[System.IO.Path]::GetPathRoot($InstallDir)` 与 `[System.IO.Path]::GetPathRoot($StagedDir)`：若不同盘符，在移动旧目录前先 `Copy-Item -Recurse -Force` 到 `$InstallDir.new-<ts>`（同盘兄弟目录），随后对同盘目录执行原子 `Move-Item`，确保即使跨盘调用也不破坏现有安装目录。
     - 进程等待超时延长至 60 秒；补充对 `$InstallDir\conflua.com` 与 `$InstallDir\_internal\conflua-cli.exe` 残留辅助进程的清理；记录 `Move-Item` 重试最后错误详情，并用外层 `try / catch` 保证任何异常都写入 `updater.log`。
     - 启动新版或回滚拉起旧版时统一使用 `Start-Process -FilePath $exe -WorkingDirectory $InstallDir`。
     - 更新成功后除删除 `$BackupDir` 与 `$UpdatesDir` 外，若传入同盘暂存父目录 `$StageParentDir`（且与 `$UpdatesDir` 不同）也一并清理。
3. **端到端真机闭环验证方案（解决 A05）**
   - 使用修复后代码，仅在构建期间临时将 `src/conflua/__init__.py` 的 `__version__` 改为 `0.177.0`（低于当前 GitHub Latest `v0.178.0`），本地打包到 `D:\SourceCodes\mywork\conflua\dist`，随后立刻恢复 `src/conflua/__init__.py` 原值。
   - 将构建好的测试包解压到 D 盘临时目录（例如 `D:\tmp\conflua-update-test\conflua`），设置独立临时 `USERPROFILE` 到 C 盘目录（例如 `C:\Users\wangm25\AppData\Local\Temp\conflua-update-home`）并启动测试包，完整触发自动更新到 GitHub 真实 `v0.178.0` 并核验结果，测试结束后清理临时测试目录。

## Implementation steps / 实施步骤

1. 修改 `src/conflua/bootstrap/desktop_update/installer.py`：修复 Windows 启动标志与 `powershell.exe` 参数、增加环境变量清理、完善 Windows 更新脚本（跨盘兜底复制、同盘暂存父目录清理、60s 等待、异常日志、`-WorkingDirectory`）。
2. 修改 `src/conflua/bootstrap/desktop_update/manager.py`：调整安装暂存目录至安装目录同盘同级目录、失败清理及启动清理残留 `.conflua-update-stage-*`，并将 `stage_parent` 传入 `launch_external_updater`。
3. 更新 `tests/unit/bootstrap/test_desktop_update.py`：新增并更新单元测试，覆盖 Windows 启动标志（不含 `DETACHED_PROCESS`）、环境变量清洗、跨盘脚本生成与执行验证、同盘暂存与残留清理。
4. 运行后端只读质量检查与单元测试（`mypy src tests`、`mypy migrations`、`ruff check .`、`ruff format --check .`、`pytest tests/unit`），并确认全量通过。
5. 执行端到端真机升级测试：临时低版本打包 -> 还原版本号 -> D 盘临时目录 + C 盘临时 `USERPROFILE` 真实升级到 GitHub `v0.178.0` -> 校验版本、进程重启与 `updater.log` -> 清理临时目录。
6. 更新 `docs/verification/20261214-windows-desktop-updater-fix.md`、将频道任务标为 `done`，并在频道 `0SG25NEBM00E0` 向用户汇报交付结果。

## Tasks and coordination / 子任务与协调

小变更不拆分子任务，使用频道 `0SG25NEBM00E0` 的单一任务进行状态跟踪：

- 方案修订、权威协调根与主责：`D:/SourceCodes/mywork/conflua` / `agy`（`0SG261CW403K0`）
- 阶段授权：Conflua 频道 `0SG25NEBM00E0` 消息 `seq: 10`（连续推进 Intent → Plan → Implementation → Verification）

## Checks and review / 检查与审查记录

- 后端只读检查：`uv run --locked --no-sync mypy src tests`、`uv run --locked --no-sync mypy migrations`、`uv run --locked --no-sync ruff check .`、`uv run --locked --no-sync ruff format --check .`、`uv run --locked --no-sync pytest tests/unit`
- 端到端真机验证：本地临时包（`0.177.0`）跨盘（C 盘用户目录 + D 盘安装目录）真实升级至 GitHub `v0.178.0`
