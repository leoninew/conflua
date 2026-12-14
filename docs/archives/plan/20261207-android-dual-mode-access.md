# Plan / 计划：android-dual-mode-access

最后修改时间: 2026-12-07 10:44:20

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261207-android-dual-mode-access.md`（Accepted，关联三阶段全景第 2 阶段，前置阶段 `20261207-lan-direct-access` 已提交 `develop@12b87e4`）
- 验收编号：`A01`–`A04`
- 仓库基线：`develop@12b87e4`

## Technical decisions / 技术设计与决策

1. **双模 URL 安全策略（`GateUrlPolicy.java`）**：
   - 将 `normalize(String value)` 扩展为严格白名单校验：
     - `https://`：允许任意合法主机名、IPv4 与 IPv6（规范化默认端口 `443`）；
     - `http://`：**仅允许** RFC1918 私网 IPv4（`10.0.0.0/8`、`172.16.0.0/12`、`192.168.0.0/16`）、IPv4 回环（`127.0.0.0/8`）、私网/链路本地/回环 IPv6（`fc00::/7`、`fe80::/10`、`::1`）、`localhost` 及 `.local` 局域网域名（规范化默认端口 `80`）；公网域名与公网 IP 使用 `http://` 一律返回 `null`（拒绝）。
   - 提供 `isPrivateLanOrigin(String origin)` 辅助方法，便于 UI 标注 `LAN` / `Gate` 徽章与 `GateWebViewClient` 执行安全拦截。
   - `classify(url, activeOrigin)` 保持仅同 Origin（scheme + host + port 完全一致）归类为 `GATE`（当前活动站内导航，自动兼容 `/` 重定向 `/static/`），其他合法外链归类为 `EXTERNAL` 交系统浏览器，非法或混合公网明文拦截为 `BLOCKED`。

2. **Android 明文流量最小化收口**：
   - 新增 `mobile/android/app/src/main/res/xml/network_security_config.xml` 并在 `AndroidManifest.xml` 绑定 `android:networkSecurityConfig="@xml/network_security_config"`，同时在 `mobile/capacitor.config.ts` 允许私网可控加载并保持 `allowMixedContent: false`。
   - 在 `GateWebViewClient` 覆盖 `shouldInterceptRequest` / `shouldOverrideUrlLoading`：若目标站点为 `https://`，拒绝任何 `http://` 子资源/导航；若目标站点为私网 `http://`，严格拒绝向非当前私网 Origin 发起的明文 `http://` 主帧或接口请求。

3. **多服务器书签与原生常驻切服面板**：
   - `MainActivity` 在 `SharedPreferences` 中持久化 `server_profiles`（JSON 数组：`{ id, label, origin, kind: "gate" | "lan", lastUsedAt }`）与 `active_origin`（兼容旧 `gate_origin` 键平滑迁移）。
   - 扩展沙箱化本地覆盖层（升级 `GateOfflinePage` → 通用原生面板 `ServerSwitcherOverlay` 或复用同沙箱 `mobile/www/index.html`），支持两种打开模式：
     - **离线模式**（加载失败自动弹出）：展示错误原因、重试按钮与完整服务器列表/新增表单；
     - **在线切服模式**（用户主动呼出）：展示当前已保存服务器列表（标注 Gate / LAN）、快速切换、新增/删除、恢复默认 Gate 及取消返回当前页（不销毁已加载的 WebView）。
   - 切换目标 Origin 时先 `CookieManager.getInstance().flush()` 再加载新 Origin（或 `recreate()` 重置 Capacitor `CapConfig.serverUrl`），保障各 Origin Cookie 持久保留互不干扰。

4. **Web ↔ Android 极简切服桥接契约（供 T01 与 T02 并行开发锁定）**：
   - 原生侧在 `MainActivity` 注册极简 `@JavascriptInterface`（仅暴露零参数方法 `openServerSwitcher()`，例如挂载在 `window.__confluaAndroidShell.openServerSwitcher()`，且调用前校验主线程与 Activity 状态，不暴露任何配置读写或敏感权限）。
   - 前端侧在 `web/src/services/capacitorShell.ts`（或 `pwa.ts`）封装 `canOpenAndroidServerSwitcher()` 与 `openAndroidServerSwitcher()`；`AppMenu.vue` 仅在 `canOpenAndroidServerSwitcher()` 为 `true` 时渲染「切换服务器」菜单项。

## Implementation steps / 实施步骤

1. **T01（Android 原生双模策略与多服务器切换）**：升级 `GateUrlPolicy.java`（含完备 JUnit 单测）、`network_security_config.xml`、`GateWebViewClient.java`、`MainActivity.java`、`mobile/www/index.html` 与 `capacitor.config.ts`，验证 Debug APK 编译。
2. **T02（前端 Capacitor 切服入口与文档，可与 T01 并行）**：在 `web/src/` 接入 `window.__confluaAndroidShell?.openServerSwitcher()` 检测与 `AppMenu.vue` 入口、补齐双语 i18n 与 Vitest 单测，更新 `mobile/README.md`。
3. **T03（独立验收，依赖 T01/T02）**：合流审查 diff，实跑 Android JUnit + `gradlew assembleDebug` + `aapt2 dump badging`、`web` 全量门禁、`git diff --check`，回填验证文档与双模真机实测清单。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：`r1`，`D:\SourceCodes\mywork\conflua`（待阶段 1 合流后更新实际基线），主责 `架构（0SEYTC8PC006C）`
- 阶段授权：频道 `0SEYT29PW0113` 用户 `#7`（授权建档与拆任务；待阶段 1 验收与用户授权后进入实施）。

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01 | `docs/task/20261207-android-dual-mode-access/T01-android-lan-policy-and-server-switcher.md` | 阶段 1 `20261207-lan-direct-access` 验收完成（开发可提前基于约定推进） | 双模 `GateUrlPolicy` + 单测、私网明文配置、多服务器持久化与原生切服面板、`__confluaAndroidShell` 桥（A01, A02, A03） |
| T02 | `docs/task/20261207-android-dual-mode-access/T02-web-capacitor-server-switch-hook-and-docs.md` | 无（桥接契约已在总计划锁定，与 T01 文件严格互斥，可并行） | `web/` 常驻切服菜单项与单测、`mobile/README.md` 双模构建与调试指南（A03, A04） |
| T03 | `docs/task/20261207-android-dual-mode-access/T03-android-dual-mode-verification.md` | T01, T02（及阶段 1 合流基线） | Gradle 构建与 JUnit 验收、`aapt2` 检查、`web` 回归与双模真机测试清单（A01–A04） |

- 依赖图：`阶段 1 → T01 → T03`；`T02 → T03`（T01 与 T02 文件零重叠可并行）。
- 动态负责人与状态维护在 Conflua 频道 `0SEYT29PW0113` 任务板中。

## Checks and review / 检查与审查记录

- Android 检查：加载 `D:\ProgramFiles\Android\use-android-env.ps1` 后执行 `.\gradlew.bat testDebugUnitTest assembleDebug --no-daemon` 与 `aapt2 dump badging`。
- 前端检查：`web/` 下 `corepack.cmd pnpm run format`、`lint`、`typecheck`、`test`、`build`。
- 卫生检查：`git diff --check`。
