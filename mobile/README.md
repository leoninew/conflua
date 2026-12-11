# Conflua Android (Capacitor)

`mobile/` 是独立的 Capacitor 9 Android 外壳工程，与 `web/` 依赖解耦：

- 应用标识：`cn.preflite.conflua`（显示名称 `Conflua`）
- 双模接入支持公网 HTTPS Gate 和局域网 HTTP 直连。默认 Gate 为 `https://conflua.preflite.cn`。
- 前端适配钩子：
  - `web/src/services/pwa.ts` 通过 `isCapacitorNative()` 识别原生壳并跳过浏览器 `/sw.js` 注册；
  - `window.__confluaAndroidShell`（V3 纯网关契约）提供以下桥接方法：
    - `getShellInfo()`：返回 JSON 字符串，包含 `apiVersion: 3`、`platform: "android"`、`appVersion`、`deviceLabel`（默认 `Conflua Android from <设备名>`）、`defaultGatewayOrigin`、`activeGateway`、`gateways` 纯地址列表（**零 `instanceId`**）、`gatewayCount` 与 `canScanQr: false`；
    - 网关内联管理与切换：`addGateway(origin, label, connectNow)`、`addGatewayAndStayOnConnections(origin, label, connectNow)`、`selectGateway(id)`、`selectGatewayAndStayOnConnections(id)`、`reloadGateway()`、`renameGateway(id, label)`、`removeGateway(id)`、`restoreDefaultGateway(connectNow)`。除 `reloadGateway()` 无返回值外，其余方法统一返回 `{ ok, error?, pending?, requestId?, gateway?, shellInfo? }` 供 Web 端「连接管理」直接操作；新增非当前活跃网关与跨 Origin 切换前均先做可达性预检，不可达时不写入网关列表并通过 `conflua-gateway-switch-result` 事件异步通知前端；
    - 外观与生命周期同步：`syncAppearance(theme, locale)`（同步应用内深浅色与中英双语到原生离线页及系统状态栏/导航栏）、`consumePendingConnectionsLanding()`（跨源重载后一次性消费「落回连接管理页」标记）、`notifyAppReady()`（通知原生壳首屏就绪并收起冷启动开屏页）；
    - 本地语音朗读：`speakText(utteranceId, text, lang)` / `stopSpeaking()`（按需懒初始化系统 `android.speech.tts.TextToSpeech` 朗读文本并停止播报，状态通过 `conflua-tts-state` 事件异步回传前端）；
    - GitHub Release 应用更新：`getAppUpdateState()`、`checkForAppUpdate(manual)`、`downloadAppUpdate()`、`cancelAppUpdateDownload()`、`installAppUpdate()`（基于 GitHub Releases 发现最新签名 APK，用户点击下载后在应用私有缓存完成 SHA-256 与包名/`versionCode` 校验，引导未知来源安装权限并通过 `FileProvider` 拉起系统安装器覆盖升级；状态与进度通过 `conflua-app-update-state` 事件异步回传前端）；
  - `web/src/services/mobileBack.ts` 暴露 `window.__confluaHandleBack?.(): boolean`（LIFO 栈），供 Android 原生返回键按顺序先关闭前端打开的浮层（图片预览/模态弹窗、成员终端抽屉、项目 Bottom Sheet/展开搜索框、右侧详情/左侧导航抽屉），忙碌态模态弹窗会消费返回事件但不关闭也不穿透；全部未消费时返回 `false` 交还原生离线页、`webView.goBack()` 或根页双击退出。

## 网关与设备两层分离

| 层级 | 概念与入口 | 规则 |
| --- | --- | --- |
| **网关（Gateway）** | 连接通路地址：公网 HTTPS 网关（默认 `https://conflua.preflite.cn`）或局域网直连网关（如 `http://192.168.1.20:9082`） | 由 Android 原生壳维护纯地址列表（`{ id, label, origin }`），**不存也不展示实例标记，无配对过程**；聊天室顶栏右上角「连接管理」（`/connections`）上半部分与原生离线兜底页共享同一份列表。 |
| **设备（Device）** | 运行 Conflua 的具体 PC / Mac 设备 | 在「连接管理」（`/connections`）下半部分「已连接设备」按当前激活网关过滤展示；仅配对授权完成后的设备会列入已连接设备，首次接入在 Web 配对页完成 6 位确认码配对。 |

原生壳按协议、主机和端口隔离 WebView Profile 与出站代理策略。明文 `http://` 仅允许 RFC 1918 IPv4（`10/8`、`172.16/12`、`192.168/16`）、IPv6 私网和链路本地（`fc00::/7`、`fe80::/10`）、回环地址（`127/8`、`::1`、`localhost`）和手机能解析的 `.local` 主机名。Android 网络配置允许壳发起明文连接，原生 URL 策略和 WebView 限制实际目标。公网明文 HTTP、带账号凭据的 URL、HTTPS 页面中的 HTTP 混合内容、非当前站点的明文接口请求均被拒绝。允许的外站链接交给系统浏览器打开。请在可信 Wi-Fi 上使用明文 LAN。

## 启动流程、连接管理与客户端设置

1. **冷启动直达聊天室**：冷启动经原生开屏页加载上次激活网关，Web 首屏就绪调用 `notifyAppReady()` 后直接进入上次聊天室，不再强制跳转选设备页。
2. **连接管理（`/connections`）**：聊天室顶栏右上角常驻「连接管理」图标。页面上半部分为「网关」（支持添加、切换、刷新、重命名、删除非激活网关与恢复默认公网网关），下半部分为「已连接设备」（按当前激活网关过滤）：
   - **切换局域网（LAN）网关**：一步直达该设备聊天室（未配对时进入配对页）；
   - **切换公网（Gate）网关**：两步切换，切源重载后通过 `consumePendingConnectionsLanding()` 落回「连接管理」页，再在下方选择或添加具体设备。
3. **客户端设置（`/client-settings`）与聊天室齿轮边界**：移动端移除 PC 端系统设置（`/preferences`）展示与「连接管理」页顶栏设置按钮；在聊天室顶栏右上角点击齿轮直接进入移动端独立客户端设置页，仅管理客户端本地的外观、语言、自动朗读、默认设备名称、GitHub 与关于（默认跟随移动端自身系统主题色与语言，不被被控 PC 覆盖，**绝不写回被控 PC**）。
4. **跨源隔离与离线兜底**：应用持久化最近使用的网关并按 Origin 隔离 `WebViewProfile` 与 Cookie。主文档加载超过 10 秒超时或断网失败时自动拉起原生离线兜底页，提供重试与原生网关切换入口。首次配对时，目标 PC 审批列表以 `Conflua Android from <设备名>`（或客户端设置中自定义的设备名称）标识。

## 1. 本机工具链准备（Windows）

本机轻量命令行 Android 工具链位于 `D:/ProgramFiles/Android`：

- JDK：`D:/ProgramFiles/Android/jdk-21`（Eclipse Temurin JDK 21）
- Android SDK：`D:/ProgramFiles/Android/Sdk`（含 `platforms/android-37.0`、`build-tools/37.0.0`、`platform-tools` / `adb`、`cmdline-tools/latest`）

在当前 PowerShell 会话中加载环境变量（不要将本机绝对路径硬编码到 `mobile/android/gradle.properties`，也不要提交 `mobile/android/local.properties`）：

```powershell
. D:\ProgramFiles\Android\use-android-env.ps1
java -version
adb version
```

`use-android-env.ps1` 会设置 `JAVA_HOME`、`ANDROID_HOME`、`ANDROID_SDK_ROOT` 并将 JDK、`platform-tools` 与 `cmdline-tools/latest/bin` 加入 `PATH`。

## 2. 安装依赖与同步 Capacitor 工程

```bash
cd mobile
corepack pnpm install
corepack pnpm run cap:sync
```

常用维护命令：

- `corepack pnpm run cap:copy`：仅复制 `mobile/www/` 与 `capacitor.config.ts` 到 `android/`
- `corepack pnpm run cap:sync`：同步 Web 资源与原生插件依赖
- `corepack pnpm run cap:doctor`：检查 Capacitor Android 环境状态

## 3. 构建 Debug APK（含本地代理）

首次构建或拉取 Maven / Gradle Wrapper 依赖时，如网络需要本地代理（例如 `http://127.0.0.1:7890`），在加载环境脚本后显式传入环境变量与 Gradle JVM 代理参数：

```powershell
. D:\ProgramFiles\Android\use-android-env.ps1

$env:HTTP_PROXY = "http://127.0.0.1:7890"
$env:HTTPS_PROXY = "http://127.0.0.1:7890"

cd mobile\android
.\gradlew.bat assembleDebug `
  "-Dhttp.proxyHost=127.0.0.1" "-Dhttp.proxyPort=7890" `
  "-Dhttps.proxyHost=127.0.0.1" "-Dhttps.proxyPort=7890"
```

如需在 Git Bash 中执行，等价命令如下：

```bash
export JAVA_HOME="D:/ProgramFiles/Android/jdk-21"
export ANDROID_HOME="D:/ProgramFiles/Android/Sdk"
export ANDROID_SDK_ROOT="$ANDROID_HOME"
export PATH="$JAVA_HOME/bin:$ANDROID_HOME/platform-tools:$ANDROID_HOME/cmdline-tools/latest/bin:$PATH"
export HTTP_PROXY="http://127.0.0.1:7890"
export HTTPS_PROXY="http://127.0.0.1:7890"

cd mobile/android
./gradlew assembleDebug \
  -Dhttp.proxyHost=127.0.0.1 -Dhttp.proxyPort=7890 \
  -Dhttps.proxyHost=127.0.0.1 -Dhttps.proxyPort=7890
```

产出路径：`mobile/android/app/build/outputs/apk/debug/app-debug.apk`。

使用 `aapt2` 核验 APK 包名、应用名与 SDK 版本：

```powershell
& "$env:ANDROID_HOME\build-tools\37.0.0\aapt2.exe" dump badging mobile\android\app\build\outputs\apk\debug\app-debug.apk | Select-String "package:|application-label:|sdkVersion:|targetSdkVersion:"
```

## 4. 构建签名 Release APK

`mobile/android/app/build.gradle` 支持两种 Release 签名注入方式（`keystore.properties` 优先级高于环境变量）；**严禁将 `.jks` / `.keystore` 文件或 `keystore.properties` 提交到 Git**。

### 方式 A：通过环境变量（推荐用于 CI 或临时打包）

```powershell
. D:\ProgramFiles\Android\use-android-env.ps1

$env:CONFLUA_ANDROID_KEYSTORE_PATH = "D:\secrets\conflua-release.jks"
$env:CONFLUA_ANDROID_KEYSTORE_PASSWORD = "<keystore-password>"
$env:CONFLUA_ANDROID_KEY_ALIAS = "<key-alias>"
$env:CONFLUA_ANDROID_KEY_PASSWORD = "<key-password>"

cd mobile\android
.\gradlew.bat assembleRelease `
  "-Dhttp.proxyHost=127.0.0.1" "-Dhttp.proxyPort=7890" `
  "-Dhttps.proxyHost=127.0.0.1" "-Dhttps.proxyPort=7890"
```

### 方式 B：本地未入库的 `mobile/android/keystore.properties`

在 `mobile/android/keystore.properties` 填写（已由 `.gitignore` 排除）：

```properties
storeFile=D:/secrets/conflua-release.jks
storePassword=<keystore-password>
keyAlias=<key-alias>
keyPassword=<key-password>
```

产出路径：`mobile/android/app/build/outputs/apk/release/app-release.apk`。

## 5. 真机安装与调试

### 通过 `adb` 安装

1. 在 Android 手机「开发者选项」开启「USB 调试」，通过 USB 连接电脑并允许调试授权。
2. 确认设备已识别并覆盖安装 Debug APK：

```powershell
. D:\ProgramFiles\Android\use-android-env.ps1
adb devices
adb install -r mobile\android\app\build\outputs\apk\debug\app-debug.apk
```

查看运行日志：

```powershell
adb logcat -s Capacitor Chromium
```

### Chrome DevTools 调试 WebView

1. 确认手机已通过 USB 连接且 `adb devices` 显示为 `device`。
2. 在电脑 Chrome 地址栏打开 `chrome://inspect/#devices`。
3. 在目标设备下方找到 `cn.preflite.conflua` 对应的 WebView 条目，点击 **inspect**。在 Network 检查访问探测和 WebSocket，在 Application 检查 Gate 的 `conflua_grant_*` 或 LAN 的 `conflua_lan_grant`，也可在 Console 检查 `window.__confluaAndroidShell?.getShellInfo()` 与返回键消费逻辑。

### Android 11 及以上的无线调试

将手机和开发电脑接入同一 Wi-Fi，在手机「开发者选项 → 无线调试 → 使用配对码配对设备」取得地址和配对码。用系统实际显示的地址和端口替换下列示例，`adb connect` 使用无线调试主页面显示的端口。

```powershell
adb pair 192.168.1.30:37123
adb connect 192.168.1.30:39745
adb devices -l
adb -s 192.168.1.30:39745 install -r mobile\android\app\build\outputs\apk\debug\app-debug.apk
adb -s 192.168.1.30:39745 logcat -s Capacitor Chromium
```

### 双模真机验证

1. 使用包含当前 Web 构建的被控端 PC。开启「设置 → 连接 → 局域网」，确认监听状态、网卡 IPv4 和端口（默认 `9082`）。在 PC 防火墙上允许专用网络访问该 TCP 端口。手机和 PC 接入相互可达的同一局域网，先在手机浏览器打开直连链接，确认能抵达配对页。
2. 在 Android 应用顶栏右上角点击「连接管理」（`/connections`），在「网关」中分别保存公网 HTTPS 网关（如 `https://conflua.preflite.cn`）和 PC 的 LAN 网关地址（如 `http://192.168.1.20:9082`，未命名时默认以 `192.168.1.20:9082` 作为网关名称）。切换至 LAN 网关后确认根路径跳转到 `/static/` 并一步直达配对页或聊天室（已连接设备显示目标计算机名）；申请配对并在 PC「设置 → 连接 → 已授权设备」核对 6 位确认码（来源显示 `Conflua Android from <设备名>`，有效时间上限 3 分钟）。批准后发消息，检查 WebSocket 实时更新、相册发图、图片点击轻量预览和系统「返回」逐层关闭面板的行为。
3. 在「连接管理」切回公网网关，确认切源重载后落回「连接管理」（顶栏不再显示设置按钮）并在下方「已连接设备」中选择具体设备进入聊天室；验证聊天室顶栏右上角齿轮直接打开 `/client-settings`（客户端本地外观、语言、自动朗读、设备名称、GitHub 与关于，默认跟随移动端自身系统主题色与语言，不被 PC 设置覆盖），点击返回可回到聊天室。再切回 LAN 网关，确认两边已有授权仍可用。用 `adb shell am force-stop cn.preflite.conflua` 停止应用，再从手机启动器打开，确认经开屏页直接恢复最近网关与聊天室。连接失败或超过 10 秒超时时检查原生离线兜底页的重试与网关切换入口。
4. 在 PC 撤销该手机的 LAN 设备授权，确认应用断流并退回配对页。验证添加公网 HTTP 地址会被拒绝，并检查允许的 HTTPS 外链由系统浏览器打开。
5. 若手机浏览器也无法打开 LAN 地址，检查是否选中了 VPN 或虚拟网卡、Wi-Fi 是否隔离客户端，以及防火墙是否放行了配置的端口。

## 6. GitHub Actions 自动打包与 Keystore Secrets 配置

仓库已配置 [.github/workflows/build-android.yml](../.github/workflows/build-android.yml)：

- 推送到 `develop` 或手动触发（不填 `tag`）：自动构建并上传 Debug APK Artifact（配置了 Keystore Secrets 时也会同步构建签名 Release APK Artifact）；
- 推送 `v*` Tag 或手动触发并填写 `tag`：自动按 Tag 计算 `versionName` 与 `versionCode`，在 4 个 Keystore Secrets 均已配置时构建签名 Release APK（`conflua-<version>-android.apk`）并用 `apksigner` 校验、生成 `conflua-<version>-android.apk.sha256` 后一并上传到对应 GitHub Release；若未配置 Secrets，则仅产出 Debug APK Artifact 并在 Job Summary 中提示跳过 Release 上传。

### 第一步：生成签名 Keystore（仅需执行一次，离线妥善备份）

```powershell
. D:\ProgramFiles\Android\use-android-env.ps1
keytool -genkeypair -v `
  -keystore D:\secrets\conflua-release.jks `
  -storetype PKCS12 `
  -keyalg RSA -keysize 2048 -validity 10000 `
  -alias conflua-release
```

按提示设置 Keystore 密码、Key 密码与证书信息；**务必离线备份 `conflua-release.jks` 与密码，切勿提交到仓库**（后续覆盖升级必须使用同一签名密钥）。

### 第二步：将 Keystore 转为单行 Base64

```powershell
[Convert]::ToBase64String([IO.File]::ReadAllBytes("D:\secrets\conflua-release.jks")) | Set-Clipboard
```

（Linux / macOS / Git Bash 可用 `base64 -w 0 conflua-release.jks` 或 `base64 -i conflua-release.jks | tr -d '\n'`。）

### 第三步：写入 GitHub Repository Secrets

进入仓库 **Settings → Secrets and variables → Actions → New repository secret**，新增以下 4 项（或使用 `gh secret set`）：

| Secret 名称 | 内容 |
| --- | --- |
| `ANDROID_KEYSTORE_BASE64` | 第二步生成的单行 Base64 字符串 |
| `ANDROID_KEYSTORE_PASSWORD` | Keystore 密码（`-storepass`） |
| `ANDROID_KEY_ALIAS` | 密钥别名（例如 `conflua-release`） |
| `ANDROID_KEY_PASSWORD` | Key 密码（PKCS12 通常与 Keystore 密码相同） |

使用 `gh` CLI 一次性写入示例（PowerShell）：

```powershell
[Convert]::ToBase64String([IO.File]::ReadAllBytes("D:\secrets\conflua-release.jks")) | gh secret set ANDROID_KEYSTORE_BASE64
gh secret set ANDROID_KEYSTORE_PASSWORD
gh secret set ANDROID_KEY_ALIAS --body "conflua-release"
gh secret set ANDROID_KEY_PASSWORD
```
