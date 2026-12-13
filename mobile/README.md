# Conflua Android (Capacitor)

`mobile/` 是独立的 Capacitor 9 Android 外壳工程，与 `web/` 依赖解耦：

- 应用标识（支持正式版与调试版同机并存，SharedPreferences、WebView Profile 与 Android Keystore 身份完全隔离）：
  - **Release 正式版**：包名 `cn.preflite.conflua`，显示名称 `Conflua`（GitHub Release 分发与应用内覆盖升级目标）；
  - **Debug 调试版**：包名 `cn.preflite.conflua.debug`，显示名称 `Conflua Debug`，版本号自动附加 `-debug` 后缀（由 `buildTypes.debug` 与 `src/debug/res/values*/strings.xml` 注入，专供日常 `adb` 安装调试，不与正式版冲突）。
- 双模接入支持公网 HTTPS Gate 和局域网 HTTP 直连，面向用户统一抽象为**设备 + 多通道**模型；Android 本地壳内置**唯一「连接管理 + 客户端设置」本地 Hub**（`mobile/www/index.html` / `LocalHubPage`），零设备与离线场景零网络依赖 0ms 打开，远端 WebView 仅加载已确认在线目标设备的聊天室与在线配对页。
- 前端适配钩子：
  - `web/src/services/pwa.ts` 通过 `isCapacitorNative()` 识别原生壳并跳过浏览器 `/sw.js` 注册；
  - `window.__confluaAndroidShell`（V5 统一设备、本地 Hub 与多通道契约，向后兼容 V4 方法，启动时保留一次性旧 SharedPreferences 迁移）提供以下桥接能力：
    - `getShellInfo()`：返回 JSON 字符串，包含 `apiVersion: 5`、`platform: "android"`、`appVersion`、`deviceLabel`（正式版默认 `Conflua Android from <设备名>`，Debug 调试版默认 `Conflua Android from <设备名> (Debug)`）、`defaultBootstrapOrigin`（默认 `https://conflua.preflite.cn`）、`activeDeviceId`、`activeEndpointId`、`devices`（按 `instanceId` 聚合的多通道设备列表，每台设备含 `endpoints[]` 与持久化 `authState`）、`deviceCount`、`clientPreferences`（跨源本地偏好同步快照）与 `canScanQr: false`；
    - 本地 Hub 唤起与偏好回推：`openConnections()`（在聊天室之上叠起唯一本地「连接管理」，返回秒回不重载）、`openConnectionsWithNotice(deviceId, errorCode, message)`（将离线/不存在/超时等无法配对状态统一落回本地「连接管理」并展示顶部错误条与重试）、`openClientSettings()`（叠起本地「客户端设置」）；用户在本地 Hub 修改主题、语言、自动朗读或默认设备名后，原生立即刷新系统栏并通过 `conflua-client-preferences-changed` 事件实时同步底层 WebView；
    - 统一设备管理与智能选路（由独立 `DeviceConnectionController` 承载）：`addDeviceAddress(rawAddress, label, connectNow)`、`connectDevice(deviceId)`、`connectDeviceEndpoint(deviceId, endpointId)`、`renameDevice(deviceId, label)`、`removeDevice(deviceId)`、`removeDeviceEndpoint(deviceId, endpointId)`、`syncDeviceEndpointState(mode, origin, instanceId, remoteLabel, authState)`、`reloadActiveDevice()`。输入地址自动识别 LAN（`http://<私网 IP/主机>[:端口][/static]`）或 Gate（`https://<域名>[:端口][/(remote/pair|static)]?instance=<id>`，纯 HTTPS 无 `instance` 返回 `missing_instance_id`）；添加后立即持久化设备（即使当前离线或未配对也不丢失），并行探测各通道后按 `LAN(已授权) > Gate(已授权) > LAN(在线) > Gate(在线)` 选路，并通过 `conflua-device-action-result` 事件异步回传结果（含 `requestId`、`action`、`ok`、`reachable`、`sameOrigin`、`error`、`message`、`device`、`endpoint` 与最新 `shellInfo`）；
    - 客户端偏好与生命周期同步：`syncAppearance(theme, locale)`、`syncClientPreferences(theme, language, locale, autoReadAloud, deviceLabel)`（跨源持久化客户端主题、语言、自动朗读与默认设备名，同步到原生离线页及系统状态栏/导航栏）与 `notifyAppReady()`（通知原生壳首屏就绪并收起冷启动开屏页）；
    - 本地语音朗读：`speakText(utteranceId, text, lang)` / `stopSpeaking()`（按需懒初始化系统 `android.speech.tts.TextToSpeech` 朗读文本并停止播报，状态通过 `conflua-tts-state` 事件异步回传前端）；
    - GitHub Release 应用更新：`getAppUpdateState()`、`checkForAppUpdate(manual)`、`downloadAppUpdate()`、`cancelAppUpdateDownload()`、`installAppUpdate()`（基于 GitHub Releases 发现最新签名 APK，用户点击下载后在应用私有缓存完成 SHA-256 与包名/`versionCode` 校验，引导未知来源安装权限并通过 `FileProvider` 拉起系统安装器覆盖升级；状态与进度通过 `conflua-app-update-state` 事件异步回传前端）；
  - `web/src/services/mobileBack.ts` 暴露 `window.__confluaHandleBack?.(): boolean`（LIFO 栈），供 Android 原生返回键按顺序先关闭前端打开的浮层（图片预览/模态弹窗、成员终端抽屉、项目 Bottom Sheet/展开搜索框、右侧详情/左侧导航抽屉），忙碌态模态弹窗会消费返回事件但不关闭也不穿透；全部未消费时返回 `false` 交还原生离线页、`webView.goBack()` 或根页双击退出。

## 统一设备与多通道聚合

| 概念 | 说明 | 规则 |
| --- | --- | --- |
| **设备（Device）** | 运行 Conflua 的具体 PC / Mac，是唯一面向用户的顶层对象 | 用户在「连接管理」（`/connections`）或离线兜底页通过单一输入框添加 LAN 或 GATE 地址后**立即留存**（无论当前是否在线或已配对）；同一 `instanceId` 下的局域网通道与网关通道自动聚合为同一设备卡片并展示通道标签（`局域网` / `网关`）。 |
| **通道（Endpoint）** | 抵达同一台设备的底层网络通路：`lan`（`http://<私网 IP>:<端口>`）或 `gate`（`https://<网关>/?instance=<id>`） | 点击设备时原生壳并行探测各通道（LAN 2.5s / GATE 4.0s），按 `LAN(已授权) > GATE(已授权) > LAN(在线) > GATE(在线)` 自动选路；菜单中也可显式按指定通道连接/配对或删除单条非活跃通道。会话进行中绝不自动切源重载。 |

原生壳按协议、主机和端口隔离 WebView Profile 与出站代理策略。明文 `http://` 仅允许 RFC 1918 IPv4（`10/8`、`172.16/12`、`192.168/16`）、IPv6 私网和链路本地（`fc00::/7`、`fe80::/10`）、回环地址（`127/8`、`::1`、`localhost`）和手机能解析的 `.local` 主机名。Android 网络配置允许壳发起明文连接，原生 URL 策略和 WebView 限制实际目标。公网明文 HTTP、纯 HTTPS 无 `?instance=` 地址、带账号凭据的 URL、HTTPS 页面中的 HTTP 混合内容、非当前站点的明文接口请求均被拒绝。允许的外站链接交给系统浏览器打开。请在可信 Wi-Fi 上使用明文 LAN。

## 启动流程、连接管理与客户端设置

1. **零设备 0ms 本地直开，有设备冷启动并行探活**：
   - 尚未保存任何设备时，冷启动不发起任何网络请求，0ms 直接打开本地「连接管理」引导添加局域网或网关设备（右上角可直接进入本地「客户端设置」）。
   - 存在已保存设备时，冷启动在原生开屏页期间并行探测活跃设备的全部通道（LAN 2.5s / Gate 4.0s），按 `LAN(已授权) > Gate(已授权) > LAN(在线) > Gate(在线)` 自动选路直达聊天室或在线配对页（`/remote/pair`）；若全部通道离线/超时/不可达/缺权限，则直接落回同一个本地「连接管理」并在顶部展示紧凑错误条与「重试连接」入口。
2. **唯一本地连接管理与配对边界**：
   - 聊天室顶栏右上角常驻「连接管理」图标，点击后在聊天室之上叠起本地「连接管理」浮层（无 Logo 纯标题顶栏，右上角显示「← 返回」，按返回秒回聊天室不重载）；
   - **点击设备**：自动按最优通道直达目标设备聊天室（仅在线且未配对/被撤销时进入 `/remote/pair`；离线、不存在或超时留在连接管理并给出提示，不破坏当前聊天室，也不误入配对页）；
   - **设备操作菜单**：支持按具体通道（局域网 / 公网）连接或配对、刷新当前设备、整设备重命名、删除单条非活跃通道或删除整台设备。
3. **本地客户端设置与权限边界**：移动端移除 PC 端系统设置（`/preferences`）展示；Android 端在聊天室或无会话连接管理顶栏点击设置齿轮均直接进入本地「客户端设置」视图，统一管理外观、语言、自动朗读、默认设备名称、应用更新检查/下载/安装、GitHub 与关于信息（持久化于原生 `clientPreferences`，实时回推底层 WebView，跨 LAN / 公网切换不重置，不被目标设备覆盖，**绝不写回目标设备**）。
4. **跨源隔离与断网容错**：远端会话仍按 Origin 隔离 `WebViewProfile` 与 Cookie，保持远端静态前端随目标通道动态加载的安全模型；无论断网、超时还是目标离线，均统一收敛到本地「连接管理」顶部错误条与设备列表，不再存在独立异形离线页。首次配对时，目标设备审批列表以 `Conflua Android from <设备名>`（或客户端设置中自定义的设备名称）标识。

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

- `corepack pnpm run typecheck:hub`：对 `mobile/hub/` 本地 Hub TypeScript 源码执行类型检查
- `corepack pnpm run build:hub`：使用 `esbuild` 将 `mobile/hub/` 源码与样式打包生成单文件 `mobile/www/index.html`
- `corepack pnpm run cap:copy`：先执行 `build:hub`，再复制 `mobile/www/` 与 `capacitor.config.ts` 到 `android/`
- `corepack pnpm run cap:sync`：先执行 `build:hub`，再同步 Web 资源与原生插件依赖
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

使用 `aapt2` 核验 APK 包名、应用名与 SDK 版本（Debug 产出应显示 `cn.preflite.conflua.debug`、`Conflua Debug` 与 `<version>-debug`）：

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

产出路径：`mobile/android/app/build/outputs/apk/release/app-release.apk`（包名 `cn.preflite.conflua`，显示名称 `Conflua`）。

### 测试 GitHub Release 应用内覆盖升级

Android 覆盖升级要求**同包名 + 同签名密钥 + 更高 `versionCode`**，因此 Debug 签名包（`cn.preflite.conflua.debug`）只能验证版本发现与下载校验，无法原地升级为 GitHub Release 正式包。端到端验证应用内升级时，可在保留手机上 `Conflua Debug` 的同时，使用正式 Keystore 注入一个低于最新 Release 的版本号构建并安装旧版 `Conflua`：

```powershell
. D:\ProgramFiles\Android\use-android-env.ps1

$env:CONFLUA_ANDROID_VERSION_NAME = "0.1.0"
$env:CONFLUA_ANDROID_VERSION_CODE = "1000"
# 并配置上方 Release Keystore 环境变量或 keystore.properties

cd mobile\android
.\gradlew.bat assembleRelease
adb install -r app\build\outputs\apk\release\app-release.apk
```

打开手机上的 `Conflua`（非 `Conflua Debug`）进入「客户端设置 → 关于」，即可完整实测检查更新、下载、SHA-256 与包名/`versionCode` 校验以及拉起系统安装器覆盖升级。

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
3. 在目标设备下方找到 `cn.preflite.conflua.debug`（Debug 调试版；Release 正式版为 `cn.preflite.conflua`）对应的 WebView 条目，点击 **inspect**。在 Network 检查访问探测和 WebSocket，在 Application 检查 Gate 的 `conflua_grant_*` 或 LAN 的 `conflua_lan_grant`，也可在 Console 检查 `window.__confluaAndroidShell?.getShellInfo()` 与返回键消费逻辑。

### Android 11 及以上的无线调试

将手机和开发电脑接入同一 Wi-Fi，在手机「开发者选项 → 无线调试」开启开关：

- **若手机此前已通过 USB 授权过本机**：无需配对码，直接用 `adb mdns services` 查看 `_adb-tls-connect._tcp` 对应的 `IP:端口` 并执行 `adb connect` 即可；
- **若为首次纯无线连接**：先进入「使用配对码配对设备」执行一次 `adb pair`，再连接无线调试主页面（或 `adb mdns services`）显示的连接端口（手机切网或开关无线调试后端口变化时，只需重新 `adb mdns services` + `adb connect`）。

```powershell
# 自动发现局域网内的无线调试端口（_adb-tls-connect._tcp）
adb mdns services

# 仅首次未授权设备需要配对
adb pair 192.168.1.30:37123

# 连接无线调试端口（与配对端口不同）
adb connect 192.168.1.30:39745
adb devices -l
adb -s 192.168.1.30:39745 install -r mobile\android\app\build\outputs\apk\debug\app-debug.apk
adb -s 192.168.1.30:39745 logcat -s Capacitor Chromium
```

### 双模真机验证

1. 使用包含当前 Web 构建的被控端 PC。在 PC 端「设置 → 连接」开启「局域网」并确认监听状态、网卡 IPv4 和端口（默认 `9082`），同时确认「网关」（默认 `https://conflua.preflite.cn`）状态。在 PC 防火墙上允许专用网络访问该 TCP 端口。手机和 PC 接入相互可达的同一局域网，先在手机浏览器打开直连链接，确认能抵达配对页。
2. 在 Android 应用打开「连接管理」（`/connections`），通过统一「添加设备」输入框先后添加同一台 PC 的网关地址（`https://conflua.preflite.cn/?instance=<id>`）与局域网地址（`http://192.168.1.20:9082`）：
   - 验证纯 HTTPS 无 `?instance=` 地址会被提示缺失设备标识，离线的有效地址也会立即留存列表而不丢失；
   - 验证同一 `instanceId` 的局域网与网关通道自动合并为同一张设备卡片并同时显示 `局域网` / `网关` 通道标签；
   - 在配对页发起配对并在 PC「设置 → 连接 → 授权管理」核对 6 位确认码（正式版来源显示 `Conflua Android from <设备名>`，Debug 调试版显示 `Conflua Android from <设备名> (Debug)`，有效时间上限 3 分钟）；批准后发消息，检查 WebSocket 实时更新、相册发图、图片点击轻量预览和系统「返回」逐层关闭面板的行为。
3. 在「连接管理」中验证通道切换与智能选路：局域网可达时点击设备优先走局域网通道；通过设备菜单手动切换网关通道确认跨源重载直达该设备聊天室（不再停留在 `/connections`），且外观、语言与设备名称保持一致不被重置；关闭 Wi-Fi 走蜂窝网络时再次点击该设备自动回落网关通道。用 `adb shell am force-stop cn.preflite.conflua.debug`（Release 正式版为 `cn.preflite.conflua`）停止应用后重开，确认冷启动直达最近设备与聊天室；断网或超过 10 秒超时时检查原生离线兜底页的统一设备列表、单通道切换、添加设备与重试入口。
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
