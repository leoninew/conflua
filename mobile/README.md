# Conflua Android (Capacitor)

`mobile/` 是独立的 Capacitor 9 Android 外壳工程，与 `web/` 依赖解耦：

- 应用标识：`cn.preflite.conflua`（显示名称 `Conflua`）
- 运行模式：默认直连远端 HTTPS Gate（`https://conflua.preflite.cn`），复用同源 `HttpOnly` Grant Cookie 与 WebSocket 通道；`mobile/www/` 提供离线兜底与入口页。
- 前端适配钩子：
  - `web/src/services/pwa.ts` 通过 `isCapacitorNative()` 识别原生壳并跳过浏览器 `/sw.js` 注册；
  - `web/src/services/mobileBack.ts` 暴露 `window.__confluaHandleBack?.(): boolean`（LIFO 栈），供 Android 原生返回键按顺序先关闭前端打开的浮层（模态弹窗、成员终端抽屉、右侧详情/队列抽屉、左侧导航抽屉、展开的搜索框），忙碌态模态弹窗会消费返回事件但不关闭也不穿透；全部未消费时返回 `false` 交还原生 `webView.goBack()` 或根页双击退出。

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
3. 在目标设备下方找到 `cn.preflite.conflua` 对应的 WebView 条目，点击 **inspect** 即可检查 DOM、Console、Network、Cookie（`conflua_grant_*`）以及验证 `window.__confluaHandleBack()` 返回键消费逻辑。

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
