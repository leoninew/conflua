# Conflua Android (Capacitor)

`mobile/` 是独立的 Capacitor 9 Android 外壳工程，与 `web/` 依赖解耦：

- 应用标识：`cn.preflite.conflua`（显示名称 `Conflua`）
- 双模接入支持公网 HTTPS Gate 和局域网 HTTP 直连。默认 Gate 为 `https://conflua.preflite.cn`。
- 前端适配钩子：
  - `web/src/services/pwa.ts` 通过 `isCapacitorNative()` 识别原生壳并跳过浏览器 `/sw.js` 注册；
  - `window.__confluaAndroidShell`（V3 纯网关契约）提供：`getShellInfo()`（返回 `defaultGatewayOrigin`、`activeGateway`、`gateways` 纯地址列表、`gatewayCount`、`Conflua Android from <设备名>` 设备标识与 `canScanQr: false`，**零 `instanceId`**）、内联同步管理方法（`addGateway(origin, label, connectNow)`、`selectGateway(id)`、`renameGateway(id, label)`、`removeGateway(id)`、`restoreDefaultGateway(connectNow)`，统一返回 `{ ok, error?, gateway?, shellInfo? }` 供 Web「设置 → 连接 → 网关管理」直接内联管理）、`openGatewayManager("list" | "add")`（呼出原生「网关管理」界面，旧版 `openHostManager` / `openServerSwitcher` 保留兼容转发）、`syncAppearance(theme, locale)`（同步应用内深浅色与中英双语到原生面板及系统状态栏）、`reportHostLabel(label)`（仅当前为局域网网关且未自定义名称时自动回填设备名）；
  - `web/src/services/mobileBack.ts` 暴露 `window.__confluaHandleBack?.(): boolean`（LIFO 栈），供 Android 原生返回键按顺序先关闭前端打开的浮层（图片预览/模态弹窗、成员终端抽屉、项目 Bottom Sheet/展开搜索框、右侧详情/左侧导航抽屉），忙碌态模态弹窗会消费返回事件但不关闭也不穿透；全部未消费时返回 `false` 交还原生面板栈、`webView.goBack()` 或根页双击退出。

## 网关与设备两层分离

| 层级 | 概念与入口 | 规则 |
| --- | --- | --- |
| **网关（Gateway）** | 连接通路地址：公网 HTTPS 网关（默认 `https://conflua.preflite.cn`）或局域网直连网关（如 `http://192.168.1.20:9082`） | 由 Android 原生壳维护纯地址列表（`{ id, label, origin }`），**不存也不展示实例标记，无配对过程**；右上角齿轮 →「网关」、原生离线兜底页与「设置 → 连接 → 网关管理」共享同一份列表。 |
| **设备（Device）** | 运行 Python WebView 的具体 PC / Mac 设备 | 进入网关后在 Web 层完成 6 位码配对与多设备切换（公网网关下点击左侧栏底部当前设备卡直接弹出 Web 设备切换窗，并在「设置 → 连接 → 已连接设备」管理列表）。 |

原生壳按协议、主机和端口隔离 WebView Profile 与出站代理策略。明文 `http://` 仅允许 RFC 1918 IPv4（`10/8`、`172.16/12`、`192.168/16`）、IPv6 私网和链路本地（`fc00::/7`、`fe80::/10`）、回环地址（`127/8`、`::1`、`localhost`）和手机能解析的 `.local` 主机名。Android 网络配置允许壳发起明文连接，原生 URL 策略和 WebView 限制实际目标。公网明文 HTTP、带账号凭据的 URL、HTTPS 页面中的 HTTP 混合内容、非当前站点的明文接口请求均被拒绝。允许的外站链接交给系统浏览器打开。请在可信 Wi-Fi 上使用明文 LAN。

## 添加、切换与管理网关

1. **右上角齿轮 →「网关」 / 离线兜底页**：打开原生「网关管理」界面，点击已保存网关即可切换（自动隔离 `WebViewProfile` 与 Cookie）；支持添加纯网关地址、重命名、二次确认删除（当前使用中的网关不可删除）与恢复默认公网网关。主文档加载超过 10 秒自动触发超时逃生页。
2. **「设置 → 连接」**：卡片 1「网关管理」通过 `__confluaAndroidShell` 内联复用同一份网关列表；卡片 2「已连接设备」在公网网关下管理当前网关内的 PC/Mac 设备（LAN 模式下仅展示当前直连设备）。
3. **跨源隔离与持久化**：应用保存最近使用的网关，跨 Origin 切换自动持久化并隔离各自 WebView Cookie。首次访问具体设备时按页面提示完成配对（目标 PC 审批列表以 `Conflua Android from <设备名>` 标识）。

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
3. 在目标设备下方找到 `cn.preflite.conflua` 对应的 WebView 条目，点击 **inspect**。在 Network 检查访问探测和 WebSocket，在 Application 检查 Gate 的 `conflua_grant_*` 或 LAN 的 `conflua_lan_grant`，也可在 Console 检查 `typeof window.__confluaAndroidShell?.openServerSwitcher` 与返回键消费逻辑。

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

1. 使用包含当前 Web 构建的被控端 PC。开启「设置 → 连接 → 网关管理 → 局域网（LAN）」，确认监听状态、网卡 IPv4 和端口（默认 `9082`）。在 PC 防火墙上允许专用网络访问该 TCP 端口。手机和 PC 接入相互可达的同一局域网，先在手机浏览器打开直连链接，确认能抵达配对页。
2. 在 Android 应用右上角齿轮 →「网关」中分别保存公网 HTTPS 网关（如 `https://conflua.preflite.cn`）和 PC 的 LAN 网关地址（如 `http://192.168.1.20:9082`）。切换至 LAN 网关后确认根路径跳转到 `/static/` 并自动回填设备名；申请配对并在 PC「设置 → 连接 → 已授权设备」核对六位码（来源显示 `Conflua Android from <设备名>`）。批准后发消息，检查 WebSocket 实时更新、相册发图、图片点击轻量预览和系统「返回」逐层关闭面板的行为。
3. 切回公网网关后点击左侧抽屉底部的当前设备卡，确认直接弹出 Web 设备切换窗在当前网关内切换不同设备；再切回 LAN 网关，确认两边已有授权仍可用。用 `adb shell am force-stop cn.preflite.conflua` 停止应用，再从手机启动器打开，确认恢复最近网关和会话。连接失败或超过 10 秒超时时检查离线页的重试与网关切换入口。
4. 在 PC 撤销该手机的 LAN 设备授权，确认应用断流并退回配对页。验证添加公网 HTTP 地址会被拒绝，并检查允许的 HTTPS 外链由系统浏览器打开。
5. 若手机浏览器也无法打开 LAN 地址，检查是否选中了 VPN 或虚拟网卡、Wi-Fi 是否隔离客户端，以及防火墙是否放行了配置的端口。

## 6. GitHub Actions 自动打包与 Keystore Secrets 配置

仓库已配置 [.github/workflows/build-android.yml](../.github/workflows/build-android.yml)：

- 推送到 `develop` 或手动触发（不填 `tag`）：自动构建并上传 Debug APK Artifact（配置了 Keystore Secrets 时也会同步构建签名 Release APK Artifact）；
- 推送 `v*` Tag 或手动触发并填写 `tag`：自动按 Tag 计算 `versionName` 与 `versionCode`，在 4 个 Keystore Secrets 均已配置时构建签名 Release APK（`conflua-<version>-android.apk`）并用 `apksigner` 校验后自动上传到对应 GitHub Release；若未配置 Secrets，则仅产出 Debug APK Artifact 并在 Job Summary 中提示跳过 Release 上传。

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
