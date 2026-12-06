# Task / 子任务 T01：capacitor-scaffold-and-apk-build

最后修改时间: 2026-12-06 17:24:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261206-capacitor-android-app.md`、`docs/plan/20261206-capacitor-android-app.md`（T01，方案修订 `r1`）
- 交付与验收：搭建独立 `mobile/` Capacitor 9 工程骨架、生成方案 B 自适应图标与 Splash、配置远端 Gate 入口与 Release 签名模板，并成功产出可验证 `app-debug.apk`（对应 `A01`）。
- 工作范围与直接依赖：
  - **可写范围**：
    - `mobile/package.json`、`mobile/pnpm-lock.yaml`、`mobile/capacitor.config.ts`、`mobile/.gitignore`
    - `mobile/www/index.html`（占位/入口骨架）
    - `mobile/android/**`（Capacitor 生成的 Android Gradle 工程、资源图标、`AndroidManifest.xml`、签名配置模板）
    - 仓库根 `.gitignore`（如需补充忽略 `mobile/android/.gradle` 等）
  - **禁止修改**：`web/**`、`gate/**`、`src/**`、`.env.dev`。
- 技术方案与检查：
  1. 在 `mobile/` 初始化独立 `pnpm` 项目，安装 `@capacitor/core`、`@capacitor/cli`、`@capacitor/android`（`^9.1.0`）及精简官方插件（`@capacitor/app`、`@capacitor/browser`）。
  2. 配置 `capacitor.config.ts`（`appId` 按用户确认值、`appName: "Conflua"`、远端 Gate HTTPS 配置、`android.adjustMarginsForEdgeToEdge` / 软键盘 `adjustResize`）。
  3. 基于 `assets/conflua.png` 与 `web/public/icon-maskable-512.png` 生成 `mipmap-*` 自适应图标与启动屏资源。
  4. 在 `mobile/android/app/build.gradle` 预留基于环境变量/未入库 `keystore.properties` 的 Release 签名配置（绝不提交 keystore）。
  5. 加载 `D:\ProgramFiles\Android\use-android-env.ps1` 并配合代理执行 `.\gradlew.bat assembleDebug`，用 `aapt2 dump badging` 校验 `app-debug.apk`。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `r1`｜分配编号 `C-T01-01`｜执行者：`高级开发（0SENBWJT403H7）`｜授权依据：频道 `0SDZVDPWM030V` `#316` / 派发 `#317`
- 工作区、基线和前置版本：`D:\SourceCodes\mywork\conflua`，基线 `develop@1191edf`；本机工具链 `D:\ProgramFiles\Android\jdk-21` 与 `D:\ProgramFiles\Android\Sdk` 已就绪。
- 回报位置与渠道：更新本文件「进展与交付」并通过 `message_publish` 向 `@架构` 汇报。
- 接收记录：2026-12-06 17:00 由 `高级开发（0SENBWJT403H7）` 确认接收 `C-T01-01`（频道任务 `#22`，基线 `develop@1191edf`），已完成全部脚手架、资源、签名模板与 Debug APK 构建验证，未触碰 `mobile/README.md`、`web/**`、`gate/**`、`src/**`、`.env.dev`，未执行 `git commit`/`push`。

## Progress and submission / 进展与交付

- 进展与阻塞：全部交付项与必跑验证已完成，无阻塞，已就绪解锁 T02。
- 交付：
  - `mobile/package.json`、`mobile/pnpm-lock.yaml`：独立 pnpm 工程，安装 `@capacitor/core@9.1.0`、`@capacitor/cli@9.1.0`、`@capacitor/android@9.1.0`、`@capacitor/app@9.0.2`、`@capacitor/browser@9.0.2`、`typescript@5.9.3`。
  - `mobile/capacitor.config.ts`：锁定 `appId: "cn.preflite.conflua"`、`appName: "Conflua"`、远端 Gate URL `https://conflua.preflite.cn`（`cleartext: false`、`allowNavigation: ["conflua.preflite.cn"]`）、`android.allowMixedContent: false`，以及 Capacitor 9 `plugins.SystemBars`（`insetsHandling: "native"`、`initialViewportFitValueHint: "cover"`，已通过 `tsc --noEmit` 校验；注：Capacitor 9 已将旧 `android.adjustMarginsForEdgeToEdge` 演进为 `plugins.SystemBars.insetsHandling`）。
  - `mobile/www/index.html`：极简 Conflua 入口与网络兜底占位页（支持亮/暗色与重试入口，预留给 T02 扩展离线与 Gate 切换）。
  - `mobile/android/**`：通过 `cap add android` + `cap sync android` 生成完整 Gradle 工程（`minSdkVersion=26`、`compileSdkVersion=37`、`targetSdkVersion=37`、`AndroidManifest.xml` 补齐 `android:windowSoftInputMode="adjustResize"`）；基于仓内方案 B `assets/conflua.png` 与 `web/public/icon-maskable-512.png` 生成全部 15 张 `mipmap-*` 自适应前景/传统/圆图标（`ic_launcher_background` 为 `#081235`）与 11 张 `drawable*/splash.png`；在 `mobile/android/app/build.gradle` 增加 Release 签名配置模板（读取未入库 `mobile/android/keystore.properties` 或 `CONFLUA_ANDROID_KEYSTORE_*` 环境变量，并附 `mobile/android/keystore.properties.example`）；`gradle.properties` 未硬编码任何本机路径。
  - `mobile/.gitignore` 与根 `.gitignore`：忽略 `node_modules/`、`android/.gradle/`、`android/build/`、`android/app/build/`、`android/app/release/`、`android/local.properties`、`android/keystore.properties`、`*.keystore`、`*.jks`。
- 版本和证据：工作区 `D:\SourceCodes\mywork\conflua`（基于 `develop@1191edf` 未提交变更）；APK 产物 `mobile/android/app/build/outputs/apk/debug/app-debug.apk`（`5,307,412` 字节）。
- 检查和验收：
  - `npx tsc --noEmit --moduleResolution bundler --module esnext --target es2022 capacitor.config.ts`：通过
  - `npx cap add android && npx cap sync android`：通过（识别 `@capacitor/app@9.0.2`、`@capacitor/browser@9.0.2`）
  - `. D:\ProgramFiles\Android\use-android-env.ps1` + 代理 `127.0.0.1:7890` 下 `.\gradlew.bat assembleDebug --no-daemon`：`BUILD SUCCESSFUL`（118 tasks executed；首次构建自动拉取 Gradle 9.8.2 与 `build-tools/36.0.0`）
  - `D:\ProgramFiles\Android\Sdk\build-tools\37.0.0\aapt2.exe dump badging mobile\android\app\build\outputs\apk\debug\app-debug.apk`：通过，确认 `package: name='cn.preflite.conflua' versionCode='1' versionName='1.0' compileSdkVersion='37'`、`minSdkVersion:'26'`、`targetSdkVersion:'37'`、`application-label:'Conflua'`、`application-icon-*:'res/mipmap-anydpi-v26/ic_launcher.xml'`、`launchable-activity: name='cn.preflite.conflua.MainActivity'`
  - `git status --short -uall -- mobile`：确认 `node_modules/`、`build/`、`.gradle/`、`local.properties` 均已忽略，无 keystore 入库
  - `git diff --check -- .gitignore mobile docs/task/20261206-capacitor-android-app/T01-capacitor-scaffold-and-apk-build.md`：通过
- 风险与未完成项：首次 Gradle 构建自动安装了 `build-tools/36.0.0`（Capacitor 9 AGP 默认版本），后续增量构建已有本地缓存会显著提速；Cookie 持久化、文件上传、分层返回键、外链拦截与离线/Gate 切换页由 T02 接续实现。
