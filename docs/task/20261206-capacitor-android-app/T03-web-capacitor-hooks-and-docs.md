# Task / 子任务 T03：web-capacitor-hooks-and-docs

最后修改时间: 2026-12-06 17:05:30

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261206-capacitor-android-app.md`、`docs/plan/20261206-capacitor-android-app.md`（T03，方案修订 `r1`）
- 交付与验收：为 `web/` 补充轻量的 Capacitor Android 壳识别与返回键浮层关闭钩子（含单元测试），并编写 `mobile/README.md` 本地构建/代理/`adb` 调试手册（对应 `A04`、`A05`）。
- 工作范围与直接依赖：
  - **可写范围（与 T01/T02 严格互斥）**：
    - `web/src/services/pwa.ts`、`web/tests/services/pwa.test.ts`（在 Capacitor 原生壳中跳过浏览器 SW 注册）
    - `web/src/services/mobileBack.ts`（新建轻量返回键处理栈，挂载 `window.__confluaHandleBack`）及对应单元测试 `web/tests/services/mobileBack.test.ts`
    - `web/src/domains/room/RoomPage.vue`（或 `RoomWorkbench.vue` / `useRoomPanel.ts`：注册移动端抽屉、搜索栏、终端抽屉关闭处理）
    - `mobile/README.md`（工具链路径、`use-android-env.ps1`、代理参数、`gradlew assembleDebug`、`adb install` 与 `chrome://inspect` 调试步骤）
  - **禁止修改**：`mobile/android/**`、`mobile/package.json`、`mobile/capacitor.config.ts`、`gate/**`、`src/**`、`.env.dev`。
- 技术方案与检查：
  1. 在 `pwa.ts` 增加 `isCapacitorNative()` 检测（`Boolean((window as { Capacitor?: { isNativePlatform?: () => boolean } }).Capacitor?.isNativePlatform?.())`），原生壳内跳过 `/sw.js` 注册，不影响普通浏览器与桌面 `pywebview`。
  2. 新增 `mobileBack.ts` 提供 `registerBackHandler(handler: () => boolean): () => void`（LIFO 栈），并向 `window.__confluaHandleBack` 暴露统一入口：按最近注册优先调用，首个返回 `true` 即消费返回事件；全部未消费返回 `false` 交给 Android 原生层处理。
  3. 接入移动端常见浮层关闭（左导航抽屉、右详情/队列抽屉、成员终端抽屉、展开的搜索框），并补充 Vitest 单测覆盖注册、LIFO 优先级与组件卸载清理。
  4. 必跑检查：`web/` 下 `corepack.cmd pnpm run format`、`lint`、`typecheck`、`test`、`build`。

## Handoff and reception / 交接与接收

- 分配与授权：频道 `0SDZVDPWM030V` `#318`（授权来源 `#316`），频道任务 `#23`，分配编号 `C-T03-01`，由 `@架构` 派发给 `@主力开发`（Wave 1，与 T01 并行）。
- 工作区、基线和前置版本：`D:\SourceCodes\mywork\conflua`，基线 `develop@1191edf`。
- 回报位置与渠道：更新本文件「进展与交付」并通过 `message_publish` 向 `@架构` 汇报。
- 接收记录：`2026-12-06 17:00` 由 `主力开发（0SEAVHA34030F）` 接收 `C-T03-01`，确认可写范围严格限定于 `web/src/services/pwa.ts`、`web/tests/services/pwa.test.ts`、`web/src/services/mobileBack.ts`、`web/tests/services/mobileBack.test.ts`、`web/src/domains/room/RoomWorkbench.vue`、`web/src/domains/room/RoomPage.vue`、`mobile/README.md` 及本任务文档。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全部编码、单测与构建文档，无阻塞。
- 交付：
  1. `web/src/services/pwa.ts` & `web/tests/services/pwa.test.ts`：新增 `isCapacitorNative()` 检测（检查 `window.Capacitor?.isNativePlatform?.()` 并防御桥接异常），在 Capacitor 原生壳内跳过 `/sw.js` 注册；保留普通安全浏览器、Capacitor 非原生 Web 模式与桌面 `pywebview` 既有行为，补齐 9 条单测。
  2. `web/src/services/mobileBack.ts` & `web/tests/services/mobileBack.test.ts`：新增 LIFO 返回键处理栈 `registerBackHandler(handler: () => boolean): () => void`、`handleMobileBack()`、`installMobileBackBridge()` 与 Vue 响应式封装 `useBackHandler(isActive, onBack)`，挂载 `window.__confluaHandleBack = (): boolean => handleMobileBack()`；单测覆盖空栈、LIFO 消费优先、`false` 穿透、异常隔离、幂等反注册及 `effectScope` 卸载清理（6 条单测）。
  3. `web/src/domains/room/RoomWorkbench.vue` & `web/src/domains/room/RoomPage.vue`：通过 `useBackHandler` 按实际打开顺序（LIFO）接入移动端浮层关闭——成员终端抽屉（`terminalMember`）、右侧详情/队列抽屉（`compact && detailsOpen`）、左侧导航抽屉（`mobile && mobileNavigationOpen`）与展开的搜索栏（`active && activeMainTab === "chat" && searchExpanded`），并在 `KeepAlive` 失活（`active === false` / `onDeactivated`）或组件卸载时自动清理，不影响桌面端与普通浏览器。
  4. `mobile/README.md`：编写独立 Android 构建与调试手册，核对并覆盖本机工具链 `D:/ProgramFiles/Android/use-android-env.ps1`（JDK 21 + SDK Platform 37 / Build-Tools 37.0.0）、`pnpm run cap:sync`、代理构建参数（`http://127.0.0.1:7890` + Gradle `-Dhttp.proxyHost/-Dhttps.proxyHost`）、`gradlew assembleDebug`、`aapt2 dump badging`、Release 签名环境变量（`CONFLUA_ANDROID_KEYSTORE_PATH` / `CONFLUA_ANDROID_KEYSTORE_PASSWORD` / `CONFLUA_ANDROID_KEY_ALIAS` / `CONFLUA_ANDROID_KEY_PASSWORD`）与未入库 `keystore.properties`、`adb install -r` 及 Chrome `chrome://inspect/#devices` 调试步骤。
- 版本和证据：基线 `develop@1191edf`（未执行 `git commit`/`push`）；所有改动文件严格位于 T03 可写范围内，未触碰 `mobile/` 下除 `mobile/README.md` 外的任何文件及 `gate/**`、`src/**`、`.env.dev`。
- 检查和验收（最后一次修改后实跑结果）：
  - `cd web && corepack.cmd pnpm exec vitest run tests/services/pwa.test.ts tests/services/mobileBack.test.ts`：`Test Files 2 passed (2)`，`Tests 15 passed (15)`
  - `cd web && corepack.cmd pnpm run format`：`prettier --check .` 通过
  - `cd web && corepack.cmd pnpm run lint`：`eslint .` 通过（0 errors / 0 warnings）
  - `cd web && corepack.cmd pnpm run typecheck`：`vue-tsc --build` 通过
  - `cd web && corepack.cmd pnpm run test`：`Test Files 73 passed (73)`，`Tests 583 passed (583)`
  - `cd web && corepack.cmd pnpm run build`：`vite v6.4.3 building for prod...` 通过（`5.55s`）
  - `git diff --check -- web mobile/README.md docs`：通过
- 风险与未完成项：无阻塞项；`window.__confluaHandleBack()` 与 Android 原生返回键（`webView.goBack()` / 根页双击退出）的端到端联动待 T02 在 `MainActivity` 接入并在 T04/真机实测验收。
