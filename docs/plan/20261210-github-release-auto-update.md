# Plan / 计划：github-release-auto-update

最后修改时间: 2026-12-10 19:06:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261210-github-release-auto-update.md`（`Accepted`）
- 覆盖验收标准：`A01`、`A02`、`A03`、`A04`、`A05`

## Technical decisions / 技术设计与决策

1. **统一更新状态契约（PC + Android 同构）**
   - 双端均返回与推送同构 JSON 快照 `AppUpdateSnapshot`：
     - `platform`（`"desktop" | "android"`）
     - `status`（`"idle" | "checking" | "up_to_date" | "available" | "downloading" | "verifying" | "permission_required" | "ready_to_install" | "installing" | "error"`）
     - `currentVersion`、`latestVersion`、`releaseTag`、`releaseName`、`releaseUrl`、`releaseNotes`、`publishedAt`
     - `assetName`、`assetSize`、`downloadedBytes`、`totalBytes`、`progress`（0..100）
     - `downloadedPath`、`canApplyInPlace`、`errorCode`、`errorMessage`、`checkedAt`
   - 统一通过 DOM 事件 `conflua-app-update-state` 向 WebView 推送实时状态变更（进度节流，避免高频桥接调用）。

2. **GitHub Releases 发现与校验规则（`A01`、`A02`、`A03`）**
   - 查询入口：`GET https://api.github.com/repos/leoninew/conflua/releases/latest`；若该 Release 未包含目标平台资产（如多平台 CI 尚未全部上传完成），自动回退请求 `GET https://api.github.com/repos/leoninew/conflua/releases?per_page=10`，选取最新非 `draft`、非 `prerelease` 且存在匹配资产的正式版本。
   - 资产匹配规则：
     - PC：`conflua-<X.Y.Z>-<platform>-<arch>.zip`（`windows-x64`、`macos-amd64`、`macos-arm64`）；
     - Android：`conflua-<X.Y.Z>-android.apk`（严格排除 `-debug.apk`）。
   - SHA-256 校验来源：优先提取 `asset.digest`（`sha256:<hex>`），缺失时查找同名 `<asset>.sha256` 资产下载解析；同时在 `.github/workflows/build-desktop.yml` 与 `.github/workflows/build-android.yml` 补充生成并上传 `.sha256` 文件。
   - 安全约束：请求与 30x 重定向仅允许 HTTPS 且主机处于白名单（`api.github.com`、`github.com`、`*.githubusercontent.com`）。

3. **PC 桌面端更新器设计（`A02`）**
   - 新增 `src/conflua/bootstrap/desktop_update.py`（纯标准库 `urllib.request` / `hashlib` / `zipfile` / `subprocess`，零新增第三方依赖）：
     - `parse_semver`、`is_newer_version`、`is_trusted_github_url`、`select_desktop_release`、`validate_desktop_archive` 等纯函数便于完整单测；
     - `DesktopUpdateManager`：
       - 维护线程安全状态与后台下载线程，支持 6 小时静默检查冷却、`check(manual)`、`download()`、`cancel_download()`、`install(trigger_exit)`、`open_download_location()`、`cleanup_stale_downloads()`；
       - 下载到 `~/.conflua/updates/<version>/<asset>.part`，校验大小、SHA-256 及 ZIP 路径穿越与关键入口文件后原子落盘为 `.zip`；
       - `detect_install_capability()` 判断当前是否 `sys.frozen`、目录可写及非 macOS App Translocation，给出 `canApplyInPlace`；
       - `install()` 仅在 `canApplyInPlace=True` 且已落盘有效包时：预解压到 `~/.conflua/updates/<version>/staged/`（Windows 用 `ZipFile`，macOS 用 `/usr/bin/ditto -x -k` 保留符号链接与可执行位），生成脱离主进程的外部替换脚本（Windows `.ps1`：等待 PID 退出 → 精准清理本目录残留 `conflua-cli.exe` → 备份旧目录 → 移入新目录 → 失败自动回滚 → 拉起新版；macOS `.sh`：等待 PID 退出 → `mv` 备份与替换 `.app` → 去 quarantine → `open -n` 拉起新版 → 失败回滚），脚本启动后触发 `DesktopExitBridge.confirm_exit(close_sessions=False)` 平滑离线并退出。
   - 接入 `src/conflua/bootstrap/desktop.py`：
     - `DesktopWindowBridge` 新增 `app_update_get_state`、`app_update_check`、`app_update_download`、`app_update_cancel`、`app_update_install`、`app_update_open_download`；
     - 在 `run_desktop()` 中初始化 `DesktopUpdateManager`、绑定 `window` 推送事件，并在启动时异步清理历史更新缓存。

4. **Android 原生壳更新器设计（`A03`）**
   - 扩展 `mobile/android/app/src/main/java/cn/preflite/conflua/SimpleJson.java`：新增 `parseObject` / `parseArray` 及嵌套 `{}` / `[]` 解析能力。
   - 新增 `GitHubReleaseUpdateChecker.java`：纯 JVM 逻辑，包含 SemVer 解析比较、GitHub 白名单域名校验、Release JSON 解析与 `.sha256` 文本解析、HTTP 请求（可注入 `UrlOpener` 便于单测）。
   - 新增 `AppUpdateManager.java`：状态机、6 小时静默冷却、后台单线程流式下载与取消（强制重定向白名单检查）、SHA-256 与文件大小校验、`PackageManager.getPackageArchiveInfo` 包名与 `versionCode` 校验、私有缓存目录 `cacheDir/updates/` 清理与 `FileProvider` 安装 URI 生成。
   - 修改 `AndroidManifest.xml` 添加 `android.permission.REQUEST_INSTALL_PACKAGES`。
   - 修改 `MainActivity.java`：
     - 注册 `ActivityResultLauncher<Intent>` 承接未知来源安装权限设置返回，授权通过后自动继续安装；
     - `ShellActions` 暴露 `getAppUpdateState`、`checkForAppUpdate`、`downloadAppUpdate`、`cancelAppUpdateDownload`、`installAppUpdate`；
     - 推送 `conflua-app-update-state` 事件，`onDestroy()` 释放更新管理器。
   - 同步更新 `mobile/README.md` 契约说明。

5. **Web 前端统一更新服务与 UI（`A04`）**
   - `web/src/services/capacitorShell.ts`：新增 Android 更新桥接函数与 `conflua-app-update-state` 事件订阅。
   - `web/src/services/desktopUpdate.ts`：新增 PC PyWebView 更新桥接函数与事件订阅（仅在本地桌面壳启用，绝不作用于远端被控 PC）。
   - `web/src/services/appUpdate.ts`：统一响应式更新控制器，启动后延迟触发一次静默检查，封装 check / download / cancel / install / openDownload。
   - `web/src/components/AppUpdateSection.vue`：可复用轻量更新面板（展示版本/状态、进度条、变更日志摘要、操作按钮、错误提示与 GitHub Release 兜底外链）。
   - 入口集成：
     - `web/src/domains/remote/ClientSettingsPage.vue`：在「关于」卡片中展示 `AppUpdateSection`（仅 Android 壳可见）；
     - `web/src/components/AppMenu.vue`：在「关于」弹窗中展示 `AppUpdateSection`，发现新版本时在顶栏齿轮与「关于」菜单项显示非侵入红点；
     - `web/src/domains/settings/SettingsPage.vue` + `settingsNavigation.ts`：在 PC 本地桌面壳的「常规」分组中新增「应用更新」设置卡（`#settings-app-update`）；
     - `web/src/App.vue`：应用就绪后初始化静默检查，并在连接管理页客户端设置齿轮上按需显示新版本红点。
   - 补齐 `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts` 双语文案。

## Implementation steps / 实施步骤

1. **PC 桌面端更新器与后端单元测试**
   - 实现 `src/conflua/bootstrap/desktop_update.py` 并接入 `src/conflua/bootstrap/desktop.py`；
   - 编写 `tests/unit/test_desktop_update.py` 覆盖 SemVer、资产选择与回退、白名单重定向校验、下载/取消/SHA-256/ZIP 校验、安装能力探测、脚本生成与 `DesktopWindowBridge` 接线。
2. **Android 原生壳更新器与 JUnit 单元测试**
   - 扩展 `SimpleJson.java`，新增 `GitHubReleaseUpdateChecker.java` 与 `AppUpdateManager.java`；
   - 更新 `AndroidManifest.xml`、`MainActivity.java`、`mobile/README.md`；
   - 编写 `SimpleJsonUpdateTest.java`、`GitHubReleaseUpdateCheckerTest.java` 覆盖嵌套 JSON 解析、SemVer 比较、Release 筛选、白名单校验与 `.sha256` 解析。
3. **CI 发布流程补齐 `.sha256` 校验资产**
   - 更新 `.github/workflows/build-desktop.yml` 与 `.github/workflows/build-android.yml`，上传对应 `.sha256` 校验文件。
4. **Web 前端统一更新服务、UI 与单元测试**
   - 更新 `capacitorShell.ts`，新增 `desktopUpdate.ts`、`appUpdate.ts`、`AppUpdateSection.vue`；
   - 接入 `ClientSettingsPage.vue`、`AppMenu.vue`、`SettingsPage.vue`、`settingsNavigation.ts`、`App.vue` 及双语 i18n；
   - 补充/更新单测（`capacitorShell.test.ts`、`desktopUpdate.test.ts`、`appUpdate.test.ts`、`ClientSettingsPage.test.ts`、`AppMenu.test.ts`、`settingsNavigation.test.ts`）。
5. **全量验证与 SpecFlow 验证记录**
   - 执行后端 `mypy` / `ruff` / `pytest`、前端 `typecheck` / `lint` / `format` / `test` / `build`、Android `testDebugUnitTest` / `assembleDebug`；
   - 生成并填写 `docs/verification/20261210-github-release-auto-update.md`，更新频道任务状态并向用户汇报。

## Tasks and coordination / 子任务与协调

单人全栈实施，在 Conflua 频道 `0SG25NEBM00E0` 创建 1 条主任务跟踪进度，不拆分子任务文档。

- 方案修订、权威协调根与主责：`rev-1` / `D:\SourceCodes\mywork\conflua` / `@agy`
- 阶段授权：`seq: 4`（用户指示「先只考虑 GitHub release 下，Android和PC端. 采纳发现版本和点击下载的方式，Specflow记录任务和实施」）

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T1 | `docs/plan/20261210-github-release-auto-update.md` | 无（基于 `develop@5c87f28`） | GitHub Release 下 PC + Android 发现版本与点击下载安装闭环、CI 校验资产、Web 统一 UI 与全量验证（`A01`–`A05`） |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T1 | done | agy（0SG261CW403K0） | A1 | `develop@5c87f28`（工作区已验） | 已通过 `A01`–`A05` 全量验证 |

## Checks and review / 检查与审查记录

- 全量验证已通过，详见 `docs/verification/20261210-github-release-auto-update.md`（后端 `mypy` + `ruff` + `pytest` 971 passed；前端 `typecheck` + `lint` + `format` + `vitest` 102 文件 / 741 passed + `pnpm build`；Android `testDebugUnitTest` 45 passed + `assembleDebug` + `aapt2` 全绿）。
