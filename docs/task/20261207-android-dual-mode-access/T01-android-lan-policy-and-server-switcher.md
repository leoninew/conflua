# Task / 子任务 T01：android-lan-policy-and-server-switcher

最后修改时间: 2026-12-07 11:04:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261207-android-dual-mode-access.md`、`docs/plan/20261207-android-dual-mode-access.md`（T01，方案修订 `r1`）
- 交付与验收：在 Android 壳中落地私网明文 HTTP 白名单策略、网络安全配置、多服务器持久化书签、在线/离线原生切服覆盖层以及极简 `window.__confluaAndroidShell.openServerSwitcher()` 桥接（对应 `A01`、`A02`、`A03`）。
- 工作范围与直接依赖：
  - **直接前置**：阶段 1 `20261207-lan-direct-access`（可先基于锁定协议开发并跑单测，联调依赖阶段 1）。
  - **可写范围**：
    - `mobile/capacitor.config.ts`
    - `mobile/www/index.html`
    - `mobile/android/app/src/main/AndroidManifest.xml`
    - `mobile/android/app/src/main/res/xml/network_security_config.xml`（新增）
    - `mobile/android/app/src/main/res/values/strings.xml`
    - `mobile/android/app/src/main/java/cn/preflite/conflua/**`
    - `mobile/android/app/src/test/java/cn/preflite/conflua/**`
  - **禁止修改**：`web/**`、`src/**`、`gate/**`、`mobile/README.md`（留给 T02）。
- 技术方案与检查：
  1. 升级 `GateUrlPolicy.java`：精确允许 `https://` 与私网/回环/`.local` 的 `http://`，拒绝公网 `http://`；补充完备 `GateUrlPolicyTest.java` 覆盖 IPv4/IPv6 私网段、边界地址（如 `172.15.x.x` / `172.32.x.x` 应拒绝）、`.local` 与公网明文拒绝用例。
  2. 新增 `network_security_config.xml` 并在 `AndroidManifest.xml` 声明；升级 `GateWebViewClient.java` 确保公网 HTTPS 下禁止混合内容、私网 HTTP 下禁止未授权跨站明文，同源 `/` → `/static/` 重定向视为站内导航。
  3. 升级 `MainActivity.java` 与 `GateOfflinePage.java`（及 `mobile/www/index.html`）：支持多服务器书签持久存储（兼容旧 `gate_origin` 迁移），区分“离线报错态”与“在线主动切服态（可取消返回）”，切换目标前 `CookieManager.flush()` 并安全切换 Origin；注册最小权限 `@JavascriptInterface` 供前端触发切服覆盖层。
  4. 执行 `.\gradlew.bat testDebugUnitTest assembleDebug --no-daemon` 与 `aapt2 dump badging`。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `r1`｜分配编号 `C-S2-T01-01`｜执行者：`后端开发（0SEZCBBCC01PR）`｜频道任务 `#7`｜授权依据：频道 `0SEYT29PW0113` `#32` / `#35`
- 工作区、基线和前置版本：`D:\SourceCodes\mywork\conflua`，基线 `develop@12b87e4`（阶段 1 已验收提交）
- 回报位置与渠道：更新本文件「进展与交付」并在频道 `0SEYT29PW0113` 向 `@架构` 汇报
- 2026-12-07 后端开发按频道 #38 接收 C-S2-T01-01，已将 #7 置为 `in_progress` 并核对基线。

## Progress and submission / 进展与交付

- `C-S2-T01-01` 已在 `develop@12b87e4` 工作区完成。`GateUrlPolicy` 统一校验书签、导航和资源地址。HTTPS 支持域名、IPv4 和 IPv6，HTTP 按计划中的私网、回环及 `.local` 白名单放行。
- 主 WebView 在策略安装完成后才加载远端。两个 `WebViewClient` 请求入口与 `MIXED_CONTENT_NEVER_ALLOW` 处理站内跳转、外链和混合内容。为覆盖 WebView 请求回调看不到的子资源重定向和 WebSocket，`WebViewEgress` 使用 Chromium 代理规则，仅让当前 LAN Origin 的 HTTP/WS 与 TLS 流量直连，其余请求交进程内回环拒绝端点。该策略会覆盖 WebView 的系统代理选择，强制企业代理环境需要单独验收。
- `ServerProfiles` 将旧 `gate_origin` 迁移到 `active_origin` 和 `server_profiles`。旧站点继续使用原 Cookie 存储，其余 Origin 使用独立 WebView Profile，以隔离同主机不同端口的 Cookie。切换前 flush。当前书签切走后可删除。远端只通过 `__confluaAndroidShell.openServerSwitcher()` 请求打开面板，保存和删除操作由断网的本地资源页发起。在线取消和系统返回键直接恢复原页面。
- 对 Android 17 的私网地址按需申请本地网络权限。WebView 缺少所需的网络策略或 Profile 能力时转入可重试、可切服的离线面板。
- `cap:copy` 成功。加载 Android 环境后，`gradlew.bat testDebugUnitTest assembleDebug --no-daemon` 成功，JUnit 共 9 项，含 8 项 URL 策略测试，失败、错误和跳过均为 0。`npx tsc --noEmit --skipLibCheck --target ES2022 --module NodeNext --moduleResolution NodeNext capacitor.config.ts` 和 `git diff --check -- mobile` 均通过。
- `aapt2 dump badging` 确认 `cn.preflite.conflua`、应用名 `Conflua`、版本 `1.0 (1)`、min SDK 26、target SDK 37。`mobile/android/app/build/outputs/apk/debug/app-debug.apk` 的 SHA-256 为 `7344B2379BC84D308BD837CEA72602ECCED7A887758A49D742759DC81D355D4E`。
- 桌面 Chromium 冒烟验证同端口 HTTP 请求及 WS 握手到达，另一端口的服务收到 0 个请求。覆盖层的在线/离线按钮、当前项删除保护、切服动作均通过。`adb devices` 无已连接设备。Android 真机权限、配对、冷启动 Cookie、上传和撤销由 T03 联验。
