# Intent / 意图：capacitor-android-app

最后修改时间: 2026-12-06 16:59:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景**：用户在 Android 手机上长期通过 HTTPS Public Gate（如 `https://conflua.preflite.cn` 或自托管 Gate）使用 Conflua 远程协作，希望获得脱离浏览器的独立 APK 安装体验。
- **问题**：
  1. 国内主流 Android 机型在浏览器 PWA 入口、地址栏隐藏、返回键体验与分发安装上不一致。
  2. Conflua Gate 采用同源 `Origin` 校验与 `HttpOnly; SameSite=Lax` Grant Cookie（`conflua_grant_<instanceId>`）鉴权；若直接把 `web/dist` 本地打包进 APK 会触发跨源与 Cookie 不可用，改动面过大。
- **目标**：基于已完成就绪的轻量命令行 Android 工具链（`D:\ProgramFiles\Android`：Temurin JDK 21 + Android SDK Platform 37 + Build-Tools 37.0.0 + `adb`），以 **Capacitor 远端 Gate URL 模式** 独立构建 Conflua Android APK MVP：
  - 零改动 Gate 鉴权模型，天然复用现有多 PC 实例路由、Cookie 持久化、WebSocket 秒重连与最新方案 B 图标；
  - 补齐移动端壳必备体验：自适应图标与启动屏、沉浸式状态栏、软键盘适配、相册/图片上传、系统返回键分层治理、外链跳转系统浏览器及离线兜底重试；
  - 保持 `web/` 工程干净解耦，Capacitor 原生壳独立收口于 `mobile/` 目录。
- **约束**：
  - 本轮 MVP 不引入第三方推送 SDK（FCM/厂商通道）与离线消息数据库，留作后续二期扩展；
  - 签名 Keystore 与本机 `.env.dev` 严禁入库；
  - 本轮建档处于 `Draft` 审查阶段，待用户确认未决项与实施授权后再启动派发。

## Scope / 范围

- **本轮交付**：
  1. 独立目录 `mobile/`：Capacitor 9 工程骨架、`capacitor.config.ts`（远端 Gate HTTPS 模式）、离线/入口引导页 `mobile/www/`、生成的 `mobile/android/` Gradle 工程、方案 B 自适应图标与 Splash 屏、Debug APK 构建与 Release 签名模板。
  2. Android WebView 原生适配：`CookieManager` 持久化、文件/相册图片选择上传、系统返回键分层处理（关闭前端抽屉/弹窗 → WebView 回退 → 根页二次确认退出）、非 Gate 外链拉起系统浏览器、断网兜底与自定义 Gate URL 切换能力。
  3. 前端轻量适配（`web/`）：识别 Capacitor Android 壳（避免误判桌面 `pywebview` 或重复浏览器 SW 提示），暴露统一的抽屉/弹窗关闭钩子给 Android 返回键；补充 `mobile/README.md` 本地构建与 `adb` 调试手册。
  4. 独立构建与静态/APK 元数据验收（`aapt2 dump badging`、`web` 回归、`git diff --check`）+ Android 真机 USB `adb install` 实测清单。
- **边界外**：iOS 构建、应用商店上架、离线推送通知（FCM/厂商通道）、Gate 侧新增 Bearer Token 认证。

## Acceptance criteria / 验收标准

- A01：`mobile/` 工程与 `web/` 解耦，执行本机构建命令（使用 `D:\ProgramFiles\Android\jdk-21` 与 `D:\ProgramFiles\Android\Sdk`）可成功产出 `app-debug.apk`；`aapt2 dump badging` 核验包名、应用名 `Conflua`、`minSdkVersion >= 26`、`targetSdkVersion = 37` 与方案 B 图标资源均有效，且 `mobile/.gitignore` 正确排除构建产物、keystore 与 `local.properties`。
- A02：App 以远端 Gate HTTPS 模式启动，复用 `CookieManager` 持久化 `conflua_grant_*` HttpOnly Cookie（冷重启后免重新配对），支持无地址栏全屏沉浸式状态栏（跟随亮暗色）与软键盘布局重算。
- A03：消息区图片上传可正常唤起 Android 系统相册/文件选择器；点击非 Gate 域名外链（如 GitHub）调起外部系统浏览器而非滞留 WebView；网络不可达或 Gate 离线时展示友好离线页并支持一键重试或切换 Gate 地址。
- A04：Android 系统返回键按优先级工作：若前端存在已打开的抽屉/弹窗则先关闭（不退出页面）→ 否则回退 WebView 浏览历史 → 处于根页时双击确认退出；`web/` 既有桌面端与普通浏览器行为无回归。
- A05：全量质量门禁通过（`mobile/` debug APK 构建成功、`web/` `format`/`lint`/`typecheck`/`test`/`build` 通过、`git diff --check` 通过），产出验收记录与真机 `adb install` 实测清单。

## Workload and decomposition / 工作量与拆分

- 按目录与关注点自然拆分为 3 个实施子任务 + 1 个独立验收任务：
  - **T01**：Capacitor 工程骨架、图标/Splash 与 APK 构建流水线（`mobile/` 根配置与 Gradle 脚手架）。
  - **T02**：Android WebView 原生能力适配（`mobile/android/app/src/...` 与 `mobile/www/` 离线/入口页，依赖 T01）。
  - **T03**：前端轻量 Capacitor 壳感知与返回键钩子 + 文档（`web/src/` 与 `mobile/README.md`，可与 T02 并行）。
  - **T04**：独立验收（APK 构建 + `aapt2` 检查 + `web` 回归 + 真机测试清单，依赖 T01/T02/T03）。

## Questions and decisions / 未决问题与决定

- Q1（Android 包名 `appId`）：已确认采用 **`cn.preflite.conflua`**（频道 `0SDZVDPWM030V` `#316`）。
- Q2（默认 Gate 地址与切换方式）：已确认默认指向 **`https://conflua.preflite.cn`**，并保留离线页/入口支持自托管用户切换自定义 Gate URL（`#316`）。
- Q3（离线推送通知归属）：已确认本轮 MVP 聚焦可装机主力 APK（不含 FCM/厂商推送），通知提醒归入二期独立演进（`#316`）。

## Risks and review / 风险与审查记录

- **授权来源**：频道 `0SDZVDPWM030V` 用户 `#303`（工具链准备与 SpecFlow 建档）、`#316`（确认 Q1–Q3 决策并授权 Lead 推进实现）。

- **本机前置工具链已就绪**：
  - `D:\ProgramFiles\Android\jdk-21`：Eclipse Temurin `21.0.13.1+2-LTS`（绕过原 `vfox` `21.0.2+13` 崩溃问题，并保留 `D:\ProgramFiles\Android\use-android-env.ps1` 环境脚本）；
  - `D:\ProgramFiles\Android\Sdk`：`cmdline-tools/latest` (`24.0.0`)、`platform-tools` (`37.0.3` / `adb 1.0.41`)、`platforms/android-37.0`、`build-tools/37.0.0`、`licenses/android-sdk-license`；User 级 `ANDROID_HOME` / `ANDROID_SDK_ROOT` / `PATH` 已配置。
- **剩余风险**：首次运行 Gradle 构建时需经代理 `http://127.0.0.1:7890` 下载 Gradle Wrapper 与 Maven 依赖，需在 `mobile/README.md` 与构建脚本里明确代理传参方式；真机相册上传、返回手势与沉浸式状态栏需在 Android 真机 `adb install` 后实测确认。
- **待用户授权**：请确认 Q1–Q3 及本意图/计划后，授权进入 Implementation 阶段派发。
