# Intent / 意图：github-release-auto-update

最后修改时间: 2026-12-10 18:56:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景与问题**：当前 Conflua 通过 GitHub Releases（`leoninew/conflua`）发布 PC 端（Windows x64 / macOS amd64 & arm64 绿色 ZIP）与 Android 端（签名 APK），用户只能手工前往 GitHub Releases 查看并下载覆盖安装，缺少应用内的版本发现、一键下载、完整性校验与安装引导闭环。
- **目标**：
  1. 在不引入额外自建分发服务器的前提下，直接基于 **GitHub Releases** 实现 **PC 桌面端**与 **Android 原生壳**的「发现新版本 + 用户手动点击下载安装」更新闭环；
  2. 双端共享统一的状态机契约与校验规则（严格 HTTPS 白名单域名、SemVer 比较、SHA-256 完整性校验、排除 draft/prerelease 与 debug APK）；
  3. **Android 端**：应用内检查 GitHub Release 最新签名 APK → 用户点击下载（带进度与取消）→ SHA-256 及包名/`versionCode` 校验 → 引导「允许安装未知来源」权限并通过现有 `FileProvider` 拉起系统包安装器覆盖升级；
  4. **PC 桌面端**：应用内检查 GitHub Release 对应平台 ZIP → 用户点击下载（带进度与取消）→ SHA-256 与 ZIP 结构校验 → 支持一键「重启并更新」（安全退出并由独立外部脚本完成备份、原子替换、重启及失败回滚）以及「打开所在文件夹」手动兜底（对只读目录、macOS App Translocation 或源码开发态优雅降级）；
  5. 在 PC 与 Android 端提供克制、非侵入的更新入口与新版本红点提示，不打断正在协作的智能体会话，且绝不越权修改远端被控 PC。

## Scope / 范围

- **本轮交付（`src/`、`mobile/`、`web/`、`.github/workflows/`、`docs/`）**：
  - **CI 校验资产（`.github/workflows/build-desktop.yml`、`.github/workflows/build-android.yml`）**：在发布 Release 时为各平台桌面 ZIP 和签名 Release APK 额外生成并上传标准 `.sha256` 校验文件（客户端优先读取 GitHub API `asset.digest`，缺失时自动回退读取 `.sha256` 资产）。
  - **PC 桌面端（`src/conflua/bootstrap/desktop_update.py`、`src/conflua/bootstrap/desktop.py`、`tests/unit/`）**：
    - 封装 GitHub Releases 查询、目标平台资产匹配（`windows-x64` / `macos-amd64` / `macos-arm64`）、严格 HTTPS 白名单下载与取消、SHA-256 与 ZIP 完整性校验、安装目录可写与 macOS App Translocation 检测、外部安全替换与回滚脚本（Windows PowerShell / macOS POSIX sh）、打开下载位置、启动清理过期缓存；
    - 通过 `DesktopWindowBridge` 暴露 `app_update_*` 方法，通过 `conflua-app-update-state` 事件推送状态更新，重启安装时复用 `DesktopExitBridge` 安全通知离线并退出。
  - **Android 原生壳（`mobile/android/`、`mobile/README.md`）**：
    - 扩展 `SimpleJson.java` 支持嵌套对象与数组解析，保证纯 JVM 单元测试独立于 Android `org.json` stub；
    - 新增 `GitHubReleaseUpdateChecker.java`（SemVer 比较、GitHub Release 解析、严格 HTTPS 白名单）与 `AppUpdateManager.java`（状态机、节流检查、流式下载/取消、SHA-256 与包信息校验、缓存清理）；
    - 在 `AndroidManifest.xml` 增加 `REQUEST_INSTALL_PACKAGES` 权限，在 `MainActivity.java` 接入未知来源权限授权回调、桥接方法与 `conflua-app-update-state` 事件推送；
    - 补齐 Android JUnit 单元测试并更新 `mobile/README.md`。
  - **Web 前端统一更新服务与 UI（`web/src/`、`web/tests/`）**：
    - 扩展 `capacitorShell.ts`、新增 `desktopUpdate.ts` 与统一门面 `appUpdate.ts`；
    - 新增通用更新区块组件 `AppUpdateSection.vue`，接入 Android `ClientSettingsPage.vue`（关于卡片）、双端 `AppMenu.vue`（关于弹窗 + 菜单红点）、PC `SettingsPage.vue`（常规分组「应用更新」卡片 + `settingsNavigation.ts`）以及 `App.vue`（连接管理页客户端设置齿轮红点）；
    - 补齐中英双语 i18n 文案与前端单元测试。
- **非本轮范围**：
  - 不搭建自定义镜像源/CDN 或修改 `gate/` 网关；
  - 不做后台静默自动下载或强制自动重启（严格采用“发现版本 + 用户点击下载”模式）；
  - 不引入 Windows 安装器（Inno Setup/Velopack）或 Apple Developer 签名公证；
  - 不新增 iOS 原生工程。

## Acceptance criteria / 验收标准

- A01：CI 工作流 `build-desktop.yml` 与 `build-android.yml` 在发布 Release 时同步产出并上传各产物的 `.sha256` 校验文件，且不破坏既有构建/发布逻辑。
- A02：PC 桌面端可查询 GitHub Releases 发现当前平台（`windows-x64` / `macos-amd64` / `macos-arm64`）的新版本 ZIP；支持手动点击下载、实时进度展示、取消下载、SHA-256 与 ZIP 结构校验；在可写打包目录支持一键「重启并更新」（退出前安全通知离线并由独立外部脚本备份替换、失败回滚）与「打开所在文件夹」，在不可写目录/App Translocation/开发态自动降级为打开下载目录并说明原因；Python 后端静态检查与单测全部通过。
- A03：Android 原生壳可查询 GitHub Releases 发现最新签名 Release APK（排除 draft/prerelease/debug APK）；支持手动点击下载到应用私有缓存、实时进度与取消、SHA-256 与包名/`versionCode` 校验；在未授予未知来源安装权限时引导系统授权并在授权返回后自动继续通过 `FileProvider` 拉起系统安装器；启动时自动清理过期缓存 APK；Android JUnit 单测与 `assembleDebug` 全部通过。
- A04：Web 前端通过统一服务 `appUpdate.ts` 兼容 PC 与 Android 双端桥接：支持启动延迟静默检查（发现新版本仅在设置/菜单入口显示非侵入红点，不弹窗打断）、手动检查更新、点击下载/取消/安装/重试及跳转 GitHub Release 兜底；在浏览器普通访问或不支持更新的旧壳下不渲染失效控件；不越权修改被控 PC 设置。
- A05：全量质量门禁与测试通过：后端 `mypy` / `ruff` / `pytest`，前端 `typecheck` / `eslint` / `prettier` / `vitest` / `pnpm build`，Android `testDebugUnitTest` / `assembleDebug`。

## Workload and decomposition / 工作量与拆分

- 当前频道仅本会话 1 位 Agent 成员，单人全栈串行完成 CI、PC 后端、Android 原生与 Web 前端全链路实现与验证，采用单一总计划（`docs/plan/20261210-github-release-auto-update.md`）+ 1 条 Conflua 频道任务跟踪，不拆分子任务文档。

## Questions and decisions / 未决问题与决定

- D01（分发源）：一期仅使用 GitHub Releases（`https://api.github.com/repos/leoninew/conflua/releases/latest`，当最新 Release 尚缺少目标平台资产时自动回退查询最近 10 条正式 Release），无需额外中心服务，对历史与未来 Release 均兼容。
- D02（交互方式）：采纳「静默发现新版本（仅轻红点提示）+ 用户显式点击下载与安装」模式，绝不静默消耗流量或强制中断正在运行的智能体会话。
- D03（校验策略）：优先使用 GitHub Release API `asset.digest`（`sha256:...`），缺失时自动拉取同 Release 下的 `.sha256` 资产；下载后除校验 SHA-256 与文件大小外，PC 端额外校验 ZIP 结构与路径安全，Android 端额外校验 APK 包名与 `versionCode`。
- D04（安全边界）：双端均限制更新请求与重定向仅允许 HTTPS 且主机处于 GitHub 官方白名单（`api.github.com`、`github.com`、`*.githubusercontent.com`）。

## Risks and review / 风险与审查记录

- **风险**：
  1. 未认证调用 GitHub Releases API 存在单 IP 60 次/小时速率限制：通过启动静默检查 6 小时冷却缓存降低频次，触发 HTTP 403/429 时展示清晰限流提示并保留“前往 GitHub Releases”兜底链接；
  2. Windows 上外部 Agent 会话可能持有旧目录 `_internal/conflua-cli.exe` 进程锁：外部更新脚本先精准检测并清理本安装目录内的残留 `conflua-cli.exe` 再交换目录，若仍被锁定则自动回滚并重启原版；
  3. macOS 未签名应用如触发 App Translocation 无法原地替换：在 `detect_install_root()` 提前识别并降级为“打开下载包所在文件夹”手动替换；
  4. 国内网络直连 GitHub 可能超时：PC 端支持继承环境代理/系统代理，双端均提供可取消下载、清晰错误提示与外部浏览器下载兜底。
- **用户授权**：Conflua 频道 `0SG25NEBM00E0` 消息 `seq: 4`（明确指示「先只考虑 GitHub release 下，Android和PC端. 采纳发现版本和点击下载的方式，Specflow记录任务和实施」）。
