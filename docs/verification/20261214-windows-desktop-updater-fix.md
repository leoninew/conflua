# Verification / 验证：windows-desktop-updater-fix

最后修改时间: 2026-12-14 10:54:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 对照意图文档 `docs/intent/20261214-windows-desktop-updater-fix.md` 与计划文档 `docs/plan/20261214-windows-desktop-updater-fix.md`，本次修改严格限定在计划范围内，无范围外改动：
  - `src/conflua/bootstrap/desktop_update/installer.py`（+163/-44）：
    - 将 Windows `subprocess.Popen` 启动标志由 `CREATE_NO_WINDOW | DETACHED_PROCESS` 改为 `CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP`；
    - 显式解析 `%SYSTEMROOT%\System32\WindowsPowerShell\v1.0\powershell.exe`，增加 `-NoLogo -NonInteractive`；
    - 增加 `_sanitized_updater_env()` 清洗 PyInstaller 继承环境变量；
    - 增强 `build_windows_updater_script()`：等待旧进程退出上限延长至 60s、清理同目录下残留 `conflua-cli.exe` / `conflua.com`、跨盘符先 `Copy-Item` 至同盘 `$InstallDir.new-<ts>` 再原子 `Move-Item`、外层 `try / catch` 记录完整异常并回滚、重启与回滚统一传 `-WorkingDirectory $InstallDir`、清理同盘暂存父目录 `$StageParentDir`；
    - `build_macos_updater_script()` 同步支持清理 `$STAGE_PARENT_DIR` 并延长等待窗口至 60s。
  - `src/conflua/bootstrap/desktop_update/manager.py`（+31/-15）：
    - `install_update()` 将解压暂存目录调整为安装目录同盘同级临时目录 `install_root.parent / ".conflua-update-stage-<ver>-<pid>"`，并将 `stage_parent_dir` 传入外部更新器；异常或关闭中止时立即清理；
    - `cleanup_stale_downloads()` 补充清理异常遗留的 `.conflua-update-stage-*` 同级暂存目录。
  - `tests/unit/bootstrap/test_desktop_update.py`（+67/-9）：补充 Windows 启动标志（确认不含 `DETACHED_PROCESS`）、环境变量清洗、跨盘脚本生成、同盘暂存及残留清理单测。
- 工作区核查：`src/conflua/__init__.py` 已保持 `0.178.0` 未改动，所有临时构建与测试目录（`D:\tmp\conflua-e2e-dist`、`D:\tmp\conflua-e2e-work`、`%TEMP%\conflua-e2e-home`）均已清理完毕。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `test_launch_external_updater_windows_uses_safe_flags_and_sanitized_env` 验证 `creationflags == CREATE_NO_WINDOW \| CREATE_NEW_PROCESS_GROUP` 且不含 `DETACHED_PROCESS`；本机实测 `powershell.exe` 成功后台静默执行 `-File` 并完整写入 `updater.log`。 |
| A02 | 通过 | 实测验证了两种场景：（1）跨卷 `C:\...\updates1\0.178.0\staged\conflua` -> `D:\tmp\conflua-updater-e2e-d\conflua-cross` 触发跨卷 `Copy-Item` 后原子切换成功，无残留；（2）同卷兄弟暂存 `D:\...\ .conflua-update-stage-...` -> `D:\...\conflua` 原子切换成功且自动清理备份、暂存父目录与下载目录；脚本同时保留异常回滚与旧版拉起逻辑。 |
| A03 | 通过 | 单测验证 `_MEIPASS2`、`_PYI_APPLICATION_HOME_DIR`、`PYTHONPATH` 已从子进程环境剔除且保留业务环境变量；脚本统一使用 `Start-Process -FilePath $ExePath -WorkingDirectory $WorkDir`；端到端实测重启后的 `conflua.exe`（`PID=37368`）正常启动并提供服务。 |
| A04 | 通过 | 后端全量质量检查与单元测试均通过（见下表）。 |
| A05 | 通过 | 使用修复后代码本地打包临时 `0.177.0` 冻结桌面包至 `D:\tmp\conflua-e2e-dist\conflua`，配合 C 盘隔离 `USERPROFILE`（`%TEMP%\conflua-e2e-home`）启动：旧进程 `PID=37640` 在 `http://127.0.0.1:9083` 提供 `/api/app`（`version=0.177.0`）；从 GitHub Releases 真实发现并下载 `conflua-0.178.0-windows-x64.zip`（62,892,248 bytes）并通过 SHA-256 与布局校验；触发安装与关闭旧窗口后，`updater.log` 记录 `Updater started -> Launching updated Conflua -> Updater finished successfully`；新版进程 `PID=37368` 自动拉起，`/api/app` 返回 `version=0.178.0`，`conflua-cli.exe --version` 返回 `0.178.0`，无备份/暂存/下载目录残留。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests` | 通过（445 个源文件，0 errors） |
| `uv run --locked --no-sync mypy migrations` | 通过（8 个源文件，0 errors） |
| `uv run --locked --no-sync ruff check .` | 通过（All checks passed） |
| `uv run --locked --no-sync ruff format --check .` | 通过（1018 files already formatted） |
| `uv run --locked --no-sync pytest tests/unit` | 通过（1064 passed in 24.32s） |
| Windows 真实 `powershell.exe` 跨卷/同卷切换脚本实测 | 通过（Case 1 跨卷 `C: -> D:` 与 Case 2 同卷兄弟暂存均通过，`updater.log` 完整，无残留） |
| Windows 冻结包端到端升级实测（`0.177.0` -> GitHub `v0.178.0`） | 通过（`OLD_PID=37640` -> `NEW_PID=37368`，`/api/app` 与 `conflua-cli.exe --version` 均升级为 `0.178.0`，`updater.log` 成功，无残留） |
| 前端检查（`web/`）/ `gate-test` / `android-test` | 未运行（本次未修改前端、Gate 与 Android 代码） |

## Risks and conclusion / 风险与结论

- 结论：所有验收标准（`A01`–`A05`）均已满足，Windows PC 端应用内自动更新“重启无反应”与“跨盘符替换失败”两个根因已修复并经真实冻结包端到端验证通过。
- 注意事项：
  1. 已发布的 `v0.170.0`–`v0.178.0` 旧版桌面包中运行的是旧版 `installer.py`，仍受本次修复前的启动标志问题影响；本次修复发布新版本（例如 `v0.179.0`）并安装后，从该版本起往后续版本的 PC 端原地自动更新即可完整生效。
  2. macOS 端仅同步扩展了 `$STAGE_PARENT_DIR` 清理与 60s 等待上限，本次在 Windows 环境未做 macOS 真机验证，已通过脚本单测覆盖。
- 建议提交信息：
  `fix(desktop): fix Windows updater launch flags and cross-volume replacement`
