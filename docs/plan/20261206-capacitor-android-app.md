# Plan / 计划：capacitor-android-app

最后修改时间: 2026-12-06 19:02:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261206-capacitor-android-app.md`（Accepted，Q1–Q3 均已按 `#316` 锁定：`appId = cn.preflite.conflua`、默认 Gate `https://conflua.preflite.cn` + 自定义 Gate 切换、MVP 不含推送）
- 验收编号：`A01`–`A05`。
- 仓库基线：`develop@1191edf`（已包含方案 B 新图标 `01885ba`、PWA 壳 `dec41cd`、WS 秒重连与视口锁 `79a9f14`）。

## Technical decisions / 技术设计与决策

1. **目录与依赖边界（独立 `mobile/`，不污染 `web/`）**：
   - 在仓库根新建 `mobile/` 目录（独立 `package.json`、`pnpm-lock.yaml`、`capacitor.config.ts`、`www/`、`android/`），不将 Capacitor/Android 依赖混入 `web/package.json` 或 `gate/Dockerfile` 构建上下文。
   - `mobile/package.json` 固定使用 `@capacitor/core`、`@capacitor/cli`、`@capacitor/android`（`^9.1.0`，匹配已安装的 Android SDK Platform 37 / Build-Tools 37.0.0 / JDK 21）与少量精简官方插件（`@capacitor/app` 返回键、`@capacitor/status-bar` 状态栏或原生 `WindowInsetsController`、`@capacitor/browser` 外链拉起）。
2. **远端 Gate URL 模式（零改动 Gate 鉴权）**：
   - Capacitor 配置通过 `server.url`（或原生启动页读取已保存的 Gate Origin 后加载）直接进入 Gate HTTPS 页面，确保页面始终位于真实 Gate Origin 下，`OriginAllowed` 与 `HttpOnly; SameSite=Lax` Grant Cookie 原生可用。
   - 限制 `server.allowNavigation` 为当前 Gate Host，拦截其他外部域名（如 `github.com`）交由系统浏览器打开，防止用户跳出 Conflua 无法返回。
   - `mobile/www/` 放置极简无依赖本地静态页（用于首次未配置 Gate URL、或网络/Gate 不可达时的离线兜底页，提供一键重试与切换 Gate 地址）。
3. **本机工具链与 Gradle 稳定构建**：
   - 使用已落盘的 `D:\ProgramFiles\Android\jdk-21`（Temurin `21.0.13.1+2-LTS`）与 `D:\ProgramFiles\Android\Sdk`（`ANDROID_HOME`）。
   - `mobile/README.md` 与辅助脚本显式说明如何通过 `D:\ProgramFiles\Android\use-android-env.ps1` 与代理 `http://127.0.0.1:7890` 执行 `./gradlew assembleDebug`，并在 `mobile/android/gradle.properties` 中仅保留非机器相关的通用配置（不硬编码开发者本机绝对路径，本机路径走 `ANDROID_HOME` / `JAVA_HOME` / `local.properties`）。
   - Release 签名通过环境变量或未入库的 `keystore.properties` 注入，严禁将 `.jks` / `.keystore` 提交到 Git。
4. **品牌图标与启动屏**：
   - 直接复用仓内已定稿的方案 B 源图（`assets/conflua.png` 与 `web/public/icon-maskable-512.png`）生成 Android `mipmap-mdpi/hdpi/xhdpi/xxhdpi/xxxhdpi` 自适应前景/背景图标与 `drawable` 启动屏，保持桌面、Web、PWA 与 Android APK 视觉完全一致。
5. **Android 返回键与前端协作契约**：
   - 在 `web/src/` 定义轻量的返回键消费契约（例如 `window.__confluaHandleBack?.(): boolean`）：当移动端抽屉（左导航/右详情/终端抽屉）或对话框处于打开状态时，返回 `true` 并关闭当前浮层；返回 `false` 时交还 Android 壳执行 `webView.goBack()` 或根页“再按一次退出”。
   - 在 `web/src/services/pwa.ts` / `remoteContext.ts` 正确识别 Capacitor 原生壳，跳过无意义的浏览器 Service Worker 注册或浏览器安装提示。

## Implementation steps / 实施步骤

1. **T01（基础设施脚手架）**：搭建 `mobile/` Capacitor 9 工程、配置远端 Gate 入口与图标/Splash、跑通 `gradlew assembleDebug` 产出可验证 Debug APK。
2. **T02（原生 WebView 增强，依赖 T01）**：在 `mobile/android/` 与 `mobile/www/` 实现 Cookie 持久化核验、相册/文件上传、分层返回键、外链跳转系统浏览器、离线兜底页与 Gate URL 切换。
3. **T03（前端轻量钩子与文档，可与 T02 并行）**：在 `web/src/` 接入 Capacitor 壳识别与 `__confluaHandleBack` 抽屉/弹窗关闭钩子（附单测），并编写 `mobile/README.md`。
4. **T04（独立验收，依赖 T01/T02/T03）**：核对全部 diff，实跑 `mobile/` APK 构建 + `aapt2 dump badging`、`web/` 全套门禁、`git diff --check`，回填验证文档并准备真机 `adb install` 实测。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：`r1`，`D:\SourceCodes\mywork\conflua`（基线 `develop@1191edf`），主责 `架构（0SDZVJ3KM00S2）`
- 阶段授权：频道 `0SDZVDPWM030V` 用户 `#303`（建档）、`#316`（采纳 Q1–Q3 建议并授权 Lead 推进实现；不擅自 `git commit`/`push`）。

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01 | `docs/task/20261206-capacitor-android-app/T01-capacitor-scaffold-and-apk-build.md` | 无（依赖已就绪的 `D:\ProgramFiles\Android` 工具链，基线 `develop@1191edf`） | `mobile/` Capacitor 9 骨架、图标/Splash、Release 签名模板、可编译 `app-debug.apk`（A01） |
| T02 | `docs/task/20261206-capacitor-android-app/T02-android-webview-bridge-and-navigation.md` | T01（`mobile/android/` 生成完成） | Cookie 持久化、文件/相册上传、分层返回键、外链拦截、离线兜底与 Gate 地址切换（A02, A03, A04） |
| T03 | `docs/task/20261206-capacitor-android-app/T03-web-capacitor-hooks-and-docs.md` | 无（契约已在总计划锁定，可与 T01/T02 并行，与 T01/T02 文件严格互斥） | `web/src/` Capacitor 壳识别与 `__confluaHandleBack` 钩子及单测 + `mobile/README.md`（A04, A05） |
| T04 | 频道任务 `#25` + `docs/verification/20261206-capacitor-android-app.md` | T01 (`#22`), T02 (`#24`), T03 (`#23`) | 独立 diff 审查 + Debug APK 构建与 `aapt2` 校验 + `web` 全量门禁 + 真机实测清单（A01–A05） |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | done（父 `#21` / 子 `#22`） | 高级开发 (`0SENBWJT403H7`) | C-T01-01 | `develop@1191edf` 共享工作区 | 主责已审 diff 通过：`mobile/` Capacitor 9 骨架、方案 B 图标/Splash、Release 签名模板与 `app-debug.apk`（5.3 MB，`aapt2` 验证通过）就绪 |
| T02 | done（父 `#21` / 子 `#24`） | 协同开发 (`0SEAVHB9M0308`) | C-T02-01 | `develop@1191edf` 共享工作区 | 主责已审全部 Java/HTML 源码通过：独立沙箱离线 WebView、Cookie 刷盘、分层返回键、GateUrlPolicy 5/5 JUnit 单测与 Debug APK 均通过 |
| T03 | done（父 `#21` / 子 `#23`） | 主力开发 (`0SEAVHA34030F`) | C-T03-01 | `develop@1191edf` 共享工作区 | 主责已审 diff 通过：`pwa.ts`、`mobileBack.ts` LIFO 栈、`RoomPage`/`RoomWorkbench` 接入、`mobile/README.md` 与 `web` 73/583 测试全绿 |
| T04 | done（父 `#21` / 子 `#25`） | 测试 (`0SEAVHCFG02MF`) | C-T04-01 | `develop@1191edf` 合流工作区 | 主机全量独立复验通过（`#327`，含 Chrome 390×844 普通/叠加/忙碌弹窗返回实测、Gradle 157 项、APK `aapt2` 校验），详见 `docs/verification/20261206-capacitor-android-app.md` |

- 集成顺序与责任：T01–T04 全部闭环并通过独立复验，父任务 `#21` 标记 `done`；APK 产物已就绪，Android 真机 `adb install` 系统手势/授权冷启/选图实测待连机执行。
- 分配历史：
  - `2026-12-06 16:43` 完成 `D:\ProgramFiles\Android` 轻量工具链安装验证，建立 SpecFlow 意图、计划、子任务与验证草稿。
  - `2026-12-06 16:46` 在频道 `0SDZVDPWM030V` 登记父任务 `#21` 及子任务 `#22`（T01）、`#23`（T03）、`#24`（T02，依赖 `#22`）、`#25`（T04，依赖 `#22`/`#24`/`#23`）。
  - `2026-12-06 16:59` 收到用户 `#316` 确认 Q1–Q3 与实施授权，文档转 `Accepted`，启动 Wave 1 并行派发 T01（`@高级开发`）与 T03（`@主力开发`）。
  - `2026-12-06 17:06` T03（`#23`）交付并审阅通过；`17:24` T01（`#22`）交付并审阅通过；`17:26` 解锁并派发 Wave 2 T02（`#24` → `@协同开发`）。
  - `2026-12-06 18:19` T02（`#24`）交付并完成主责源码审查；`18:21` 标记 `#24` 为 `done`，解锁并派发 Wave 3 T04（`#25` → `@测试`）独立验收。
  - `2026-12-06 18:45` 收到 T04 阻塞回报（`#325`：`AppDialog` 未接返回栈、`README` PowerShell `-D` 引号、`ExampleInstrumentedTest` 旧包名）；`18:50` 主责完成 3 项修复与复建并派发复验（`#326`）。
  - `2026-12-06 19:00` 收到 T04 复验通过回报（`#327`），`#25` 与父任务 `#21` 标记 `done`，全轮闭环待用户授权提交与真机装包。

## Checks and review / 检查与审查记录

- Android 构建检查：`D:\ProgramFiles\Android\use-android-env.ps1` 加载后在 `mobile/android` 执行 `.\gradlew.bat assembleDebug`，并用 `aapt2 dump badging` 校验产出 APK。
- 前端检查：`web/` 下 `corepack.cmd pnpm run format`、`lint`、`typecheck`、`test`、`build`。
- 卫生检查：`git diff --check`（排除 `.env.dev`，确认未误入 `local.properties` / `*.keystore` / `build/`）。
