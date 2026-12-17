# Android 原生壳架构与桥接契约

本文档面向修改 `mobile/` 原生壳、Local Hub 或 `web/` Capacitor 适配代码的开发者，说明统一设备模型、启动与页面流转、网络与隔离安全边界，以及前端桥接契约。快速构建入口见 [mobile/README.md](../../mobile/README.md)。

## 1. 统一设备与多通道聚合模型

Android 壳支持公网 HTTPS Gate 与局域网 HTTP 直连，面向用户统一抽象为**设备 + 多通道**模型：

| 概念 | 说明 | 核心规则 |
| --- | --- | --- |
| **设备（Device）** | 运行 Conflua 的具体 PC / Mac，是唯一面向用户的顶层对象 | 用户在「连接管理」（`/connections`）或本地 Hub 通过单一输入框添加 LAN 或 GATE 地址后**立即持久化留存**（无论当前在线还是已配对）；同一 `instanceId` 下的局域网通道与网关通道自动聚合为同一设备卡片并展示 `局域网` / `网关` 标签。 |
| **通道（Endpoint）** | 抵达同一台设备的底层网络通路：`lan`（`http://<私网 IP/主机>:<端口>`）或 `gate`（`https://<网关>/?instance=<id>`） | 点击设备时并行探测全部通道（LAN 超时 `2.5s` / GATE 超时 `4.0s`），按 `LAN(已授权) > GATE(已授权) > LAN(在线) > GATE(在线)` 自动选路；菜单支持按指定通道连接/配对或删除单条非活跃通道。会话进行中绝不自动切源重载。 |

## 2. 启动流程、本地 Hub 与权限边界

Android 本地壳内置唯一本地 Hub（`mobile/www/index.html` / `LocalHubPage`），承载「连接管理」与「客户端设置」两项本地视图；远端 WebView 仅加载已确认在线目标设备的聊天室与在线配对页。

1. **冷启动**：
   - **零设备**：不发起任何网络请求，0ms 直接打开本地「连接管理」（右上角可直达「客户端设置」）。
   - **已有设备**：在原生开屏页期间并行探测活跃设备的全部通道，按选路优先级直达聊天室或 `/remote/pair`；若全部通道离线、超时、不可达或缺少权限，直接落回同一个本地「连接管理」并展示顶部错误条与「重试连接」入口（不再存在独立异形离线页）。
2. **连接管理浮层与配对边界**：
   - 聊天室顶栏右上角常驻「连接管理」图标，点击后在聊天室之上叠起本地「连接管理」（无 Logo 纯标题顶栏，右上角「← 返回」秒回聊天室不重载）。
   - 点击设备时，仅在目标在线且未配对/授权被撤销时进入 `/remote/pair`；离线、不存在或超时留在连接管理并提示，不破坏当前聊天室。
   - 设备操作菜单支持按通道（局域网 / 公网）连接或配对、刷新当前设备、整设备重命名、删除单条非活跃通道与删除整台设备。
3. **本地客户端设置边界**：
   - 移动端隐藏 PC 端系统设置（`/preferences`）；顶栏齿轮入口统一打开本地「客户端设置」，管理外观、语言、自动朗读、默认设备名称、应用更新、GitHub 与关于信息。
   - 以上设置持久化在原生 `clientPreferences` 中并实时回推底层 WebView，跨 LAN / 公网切换不重置、不被目标设备覆盖，且**绝不写回目标设备**。

## 3. WebView 隔离与网络安全策略

原生壳按协议、主机和端口隔离 `WebViewProfile`、Cookie 与出站策略，保持远端静态前端随目标通道动态加载的安全模型：

- **允许的明文 `http://` 目标**：仅限 RFC 1918 IPv4（`10/8`、`172.16/12`、`192.168/16`）、IPv6 私网与链路本地（`fc00::/7`、`fe80::/10`）、回环地址（`127/8`、`::1`、`localhost`）及手机可解析的 `.local` 主机名（请在可信 Wi-Fi 上使用明文 LAN）。
- **强制拒绝的目标**：公网明文 HTTP、纯 HTTPS 且缺少 `?instance=` 的地址（返回 `missing_instance_id`）、带账号凭据的 URL、HTTPS 页面中的 HTTP 混合内容、非当前站点的明文接口请求。
- **外站链接**：允许的外站链接交由系统浏览器打开。

## 4. 前端适配与原生桥接契约

- **PWA 识别**：`web/src/services/pwa.ts` 通过 `isCapacitorNative()` 识别原生壳并跳过浏览器 `/sw.js` 注册。
- **返回键消费链**：`web/src/services/mobileBack.ts` 暴露 `window.__confluaHandleBack?.(): boolean`（LIFO 栈），原生返回键按顺序先关闭前端浮层（图片预览/模态弹窗、成员终端抽屉、项目 Bottom Sheet/展开搜索框、右侧详情/左侧导航抽屉）。忙碌态模态弹窗消费返回事件但不关闭也不穿透；全部未消费时返回 `false` 交还原生本地 Hub、`webView.goBack()` 或根页双击退出。
- **原生桥接对象**：`window.__confluaAndroidShell`（V5 契约，向后兼容 V4 方法，启动时保留一次性旧 SharedPreferences 迁移）：

| 能力域 | 方法 | 异步回传事件 / 说明 |
| --- | --- | --- |
| 壳信息查询 | `getShellInfo()` | 返回 JSON 字符串，含 `apiVersion: 5`、`platform: "android"`、`appVersion`、`deviceLabel`、`defaultBootstrapOrigin`（默认 `https://conflua.preflite.cn`）、`activeDeviceId`、`activeEndpointId`、`devices`（含 `endpoints[]` 与 `authState`）、`deviceCount`、`clientPreferences`、`canScanQr: false`。 |
| 本地 Hub 与设置 | `openConnections()`、`openConnectionsWithNotice(deviceId, errorCode, message)`、`openClientSettings()` | 唤起本地连接管理/客户端设置；本地修改偏好后刷新系统栏并派发 `conflua-client-preferences-changed`。 |
| 统一设备与选路（`DeviceConnectionController`） | `addDeviceAddress(rawAddress, label, connectNow)`、`connectDevice(deviceId)`、`connectDeviceEndpoint(deviceId, endpointId)`、`renameDevice(deviceId, label)`、`removeDevice(deviceId)`、`removeDeviceEndpoint(deviceId, endpointId)`、`syncDeviceEndpointState(mode, origin, instanceId, remoteLabel, authState)`、`reloadActiveDevice()` | 异步派发 `conflua-device-action-result`（含 `requestId`、`action`、`ok`、`reachable`、`sameOrigin`、`error`、`message`、`device`、`endpoint`、`shellInfo`）。 |
| 偏好与首屏生命周期 | `syncAppearance(theme, locale)`、`syncClientPreferences(theme, language, locale, autoReadAloud, deviceLabel)`、`notifyAppReady()` | 跨源持久化偏好并同步原生系统状态栏/导航栏；`notifyAppReady()` 收起冷启动开屏页。 |
| 本地语音朗读 | `speakText(utteranceId, text, lang)`、`stopSpeaking()` | 懒初始化系统 `android.speech.tts.TextToSpeech`，通过 `conflua-tts-state` 回传状态。 |
| 应用内更新 | `getAppUpdateState()`、`checkForAppUpdate(manual)`、`downloadAppUpdate()`、`cancelAppUpdateDownload()`、`installAppUpdate()` | 查询 GitHub Releases，私有缓存下载并校验 SHA-256、包名与 `versionCode`，经 `FileProvider` 拉起系统安装器；通过 `conflua-app-update-state` 回传状态与进度。 |
