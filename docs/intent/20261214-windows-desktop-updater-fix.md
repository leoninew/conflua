# Intent / 意图：windows-desktop-updater-fix

最后修改时间: 2026-12-14 10:42:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- 背景：自 `v0.170.0` 起 Conflua 已在 GitHub Releases 发布 Android APK 与 PC 桌面端 ZIP 制品并携带应用内自动更新能力。Android APK 自动更新已验证可正常拉起安装，但 Windows PC 端点击“重启并更新”后窗口关闭却没有任何后续反应，且 `~/.conflua/logs/updater.log` 未生成。
- 已确认根因：
  1. **Windows 进程创建标志冲突**：`src/conflua/bootstrap/desktop_update/installer.py` 启动 `powershell.exe` 时混用了 `subprocess.CREATE_NO_WINDOW | subprocess.DETACHED_PROCESS`。Windows `CreateProcess` 禁止混用这两个标志，实测该组合导致 `powershell.exe -File` 静默以退出码 `0` 立即结束，外部更新脚本一行未执行，导致程序退出后无替换也无重启。
  2. **跨盘符 `Move-Item` 失败**：用户安装目录位于 `D:\ProgramFiles\conflua`，而下载与解压暂存目录位于 `C:\Users\<user>\.conflua\updates\<ver>\staged\conflua`。Windows PowerShell 的 `Move-Item` 不支持跨卷移动目录，修复启动标志后会立即因跨盘移动失败而触发回滚。
- 目标：修复 Windows PC 端外部更新器的启动方式、跨盘符替换逻辑与重启环境，并通过单元测试及“本地低版本修复包（D 盘临时安装目录 + C 盘临时 `USERPROFILE`）真实升级至 GitHub Latest `v0.178.0`”完成端到端真机闭环验证。

## Scope / 范围

- 范围内：
  - `src/conflua/bootstrap/desktop_update/installer.py`：修复 Windows `powershell.exe` 启动参数与标志、支持同盘与跨盘目录替换、显式指定重启工作目录与清理 PyInstaller 继承环境变量、完善失败日志与残留清理。
  - `src/conflua/bootstrap/desktop_update/manager.py`：优化安装前暂存解压目录选择（优先安装目录同盘同级临时目录）及启动清理残留暂存目录。
  - `tests/unit/bootstrap/test_desktop_update.py`：补充针对 Windows 启动标志、跨盘替换脚本、同盘暂存及环境变量清理的单元测试。
  - 端到端真机验证：使用修复后的代码在本地构建一个低版本临时桌面包（构建后还原版本号），部署至 D 盘临时目录并配合 C 盘临时 `USERPROFILE` 启动，真实下载并升级至 GitHub Release `v0.178.0`，核验日志、文件替换与重启后版本。
- 范围外：
  - 不改动 Android 端自动更新逻辑、不改动 GitHub Actions 流水线、不修改用户日常使用的 `D:\ProgramFiles\conflua` 与 `C:\Users\wangm25\.conflua`。
  - 未获明确授权前不执行 Git 提交、打 Tag 或远程推送。

## Acceptance criteria / 验收标准

- A01：Windows 外部更新器通过 `CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP`（不含 `DETACHED_PROCESS`）后台静默拉起 `powershell.exe`，能够可靠执行 `-File` 脚本并写入 `~/.conflua/logs/updater.log`。
- A02：当安装目录与用户数据目录处于不同盘符（例如 C 盘用户目录、D 盘安装目录）时，解压暂存与替换流程能够成功完成目录切换并清理备份及临时暂存目录；若切换失败则可靠回滚旧版、重新拉起旧版并在 `updater.log` 记录原因。
- A03：重启拉起的新版 `conflua.exe` 工作目录为安装目录，且不携带会污染新版运行的旧进程 PyInstaller 内部环境变量。
- A04：项目后端检查与单测（`mypy src tests`、`mypy migrations`、`ruff check .`、`ruff format --check .`、`pytest tests/unit`）全部通过。
- A05：端到端真机升级验证通过：本地构建的低版本测试包（D 盘临时目录 + C 盘临时 `USERPROFILE`）从 GitHub Releases 发现并下载真实 `v0.178.0`，点击“重启并更新”后自动关闭旧进程、完成 C->D 跨盘替换、自动拉起新版窗口且版本变为 `0.178.0`，`updater.log` 记录成功且无残留备份/暂存目录。

## Workload and decomposition / 工作量与拆分

- 本次变更集中在 `desktop_update` 两个模块及对应单测，改动边界清晰、无跨成员并发修改，采用单一计划直接实施与验证，不拆分子任务。

## Questions and decisions / 未决问题与决定

- D01（测试方式选择）：相比下载线上旧包（不含修复代码）或签出旧 tag 本地构建（同样不含修复代码），采用“在当前修复代码上临时压低版本号本地构建测试包 + D 盘临时安装目录 + C 盘临时 `USERPROFILE` + 升级到 GitHub 真实 `v0.178.0`”的方案，既零污染日常环境又能验证完整跨盘升级闭环。

## Risks and review / 风险与审查记录

- 风险 1：本地构建临时压低版本号后必须立即还原 `src/conflua/__init__.py`，避免污染工作区或误提交。
- 风险 2：端到端实测时本地测试包启动可能触发 `start_plugin_sync()`；启动前需核对临时 `USERPROFILE` 是否会触及真实客户端配置，避免修改用户本机已同步插件。
- 授权来源：Conflua 频道 `0SG25NEBM00E0` 消息 `seq: 8`（问题排查与方案评估）、`seq: 10`（用户指令 `$conflua:specflow 记录问题并实施`）。
