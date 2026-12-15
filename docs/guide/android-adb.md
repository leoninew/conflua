# Android ADB 设备连接与安装指南

本指南用于准备 `adb`（Android SDK Platform-Tools）、列出已连接设备，以及将 Conflua Android APK 安装到真机或模拟器。完整的 Capacitor 构建、签名与双模验证说明见 [mobile/README.md](../../mobile/README.md)。

## 1. 安装并确认 `adb`

`adb` 包含在 Android SDK Platform-Tools 中，按系统任选一种方式安装：

- **Windows（winget）**：
  ```bash
  winget install Google.PlatformTools
  ```
- **Windows（已有 Android SDK）**：将 `<ANDROID_HOME>/platform-tools` 加入 `PATH`；若使用本机默认路径，可直接配置 `ANDROID_HOME="D:/ProgramFiles/Android/Sdk"`（仓库 `Makefile` 在 Windows 下也会自动探测该路径）。
- **macOS（Homebrew）**：
  ```bash
  brew install --cask android-platform-tools
  ```
- **Linux（Debian / Ubuntu）**：
  ```bash
  sudo apt-get update && sudo apt-get install -y adb
  ```
- **离线压缩包**：从 Google 官方页面下载 [SDK Platform-Tools](https://developer.android.com/tools/releases/platform-tools)，解压后把 `platform-tools` 目录加入 `PATH`。

确认 `adb` 可执行：

```bash
adb version
```

输出应包含 `Android Debug Bridge version` 与 `Installed as ...`。

## 2. 连接设备并列出序列号

### 2.1 USB 真机

1. 在手机「设置 → 关于手机」连续点击版本号开启「开发者选项」。
2. 在「开发者选项」开启「USB 调试」，用数据线连接电脑。
3. 手机弹出「允许 USB 调试吗」时点击允许（可勾选一律允许此计算机）。

### 2.2 Android 11+ 无线调试

手机与电脑接入同一局域网后，在手机「开发者选项 → 无线调试」开启开关，可按场景选择以下连接方式：

1. **已通过 USB 授权过本机（最省事，免配对码）**：开启「无线调试」后，直接用 mDNS 发现手机的连接端口并直连：
   ```bash
   # 自动发现局域网内已开启无线调试的设备（查找 _adb-tls-connect._tcp 条目）
   adb mdns services

   # 使用输出的 <phone-ip>:<connect-port> 直接连接
   adb connect <phone-ip>:<connect-port>
   adb devices -l
   ```
2. **首次无线配对（未插线授权过本机）**：在手机进入「无线调试 → 使用配对码配对设备」，使用页面显示的配对端口与 6 位配对码完成一次配对，再连接「无线调试」主页面显示的连接端口（或通过 `adb mdns services` 查看）：
   ```bash
   # 1. 首次配对（使用「使用配对码配对设备」页面显示的 IP、配对端口与 6 位配对码）
   adb pair <phone-ip>:<pair-port>

   # 2. 连接无线调试端口（与配对端口不同；可用 adb mdns services 自动查询）
   adb connect <phone-ip>:<connect-port>
   adb devices -l
   ```
3. **重连与端口变化**：手机切换 Wi-Fi、息屏休眠或重新开关「无线调试」后，连接端口通常会变化。无需重新配对，在电脑执行 `adb mdns services` 获取新的 `<phone-ip>:<connect-port>` 后重新 `adb connect` 即可。
4. **备选（插线临时切无线）**：数据线已连接时，也可执行 `adb tcpip 5555`，拔线后 `adb connect <phone-ip>:5555`（手机重启后会恢复为有线模式，日常建议优先使用 Android 11+ 原生无线调试）。

### 2.3 本机模拟器（如 BlueStacks）

在模拟器设置中开启 **Android 调试桥（ADB）** 后，连接其监听端口（例如默认 `5555`）：

```bash
adb connect 127.0.0.1:5555
```

### 2.4 列出设备与状态判定

```bash
adb devices -l
```

常见输出示例：

```text
List of devices attached
10AF791XT30030Y        device product:... model:V2507A transport_id:1
emulator-5554          device product:... model:NE2211 transport_id:2
```

首列为设备序列号（`<serial>`），第二列状态含义如下：

| 状态 | 含义与处理 |
| --- | --- |
| `device` | 已就绪，可执行安装与调试命令。 |
| `unauthorized` | 手机尚未确认授权；解锁屏幕并在弹窗中允许 USB 调试，或重新插拔数据线。 |
| `offline` | 连接已断开或无响应；执行 `adb reconnect` 或重新连接数据线 / 无线端口。 |

若列表为空，确认数据线支持数据传输、手机已开启 USB 调试，并在 Windows 设备管理器检查驱动是否正常；必要时重启 `adb` 服务：

```bash
adb kill-server
adb start-server
adb devices -l
```

## 3. 安装 Conflua APK

> **多设备必读**：当 `adb devices -l` 中同时存在多台设备（例如真机 + 模拟器）时，直接运行不带目标参数的 `adb` 或 `make android-install` 会因 `more than one device/emulator` 失败，必须显式指定序列号。

Conflua Android 区分两套独立包名，支持在**同一台设备并存安装、数据与 Keystore 身份完全隔离**：

| 构建变体 | 包名（`applicationId`） | 桌面显示名 | 用途 |
| --- | --- | --- | --- |
| `debug`（默认） | `cn.preflite.conflua.debug` | `Conflua Debug` | 日常 `adb` 开发调试，可随时覆盖安装且不影响正式版 |
| `release` | `cn.preflite.conflua` | `Conflua` | 正式签名包与 GitHub Release 应用内覆盖升级测试 |

### 3.1 编译并安装（推荐）

在仓库根目录执行 `Makefile` 目标（默认 `variant=debug`，会自动先同步 Capacitor 资源并编译 APK）：

```bash
# 仅连接一台设备时（安装 Conflua Debug）
make android-install

# 多台设备在线时，通过 serial=<serial> 指定目标设备
make android-install serial=<serial>

# 安装 Release APK（安装 Conflua，需先完成签名配置，与 Debug 版并存）
make android-install variant=release serial=<serial>
```

### 3.2 直接安装已有 APK（不重新编译）

若本地 APK 已是最新，可跳过编译直接覆盖安装（`-r` 保留同包名应用数据、Keystore 身份与已保存设备列表）：

```bash
# Debug APK（cn.preflite.conflua.debug / Conflua Debug）
adb -s <serial> install -r mobile/android/app/build/outputs/apk/debug/app-debug.apk

# Release APK（cn.preflite.conflua / Conflua）
adb -s <serial> install -r mobile/android/app/build/outputs/apk/release/app-release.apk
```

仅有一台设备在线时可省略 `-s <serial>`。Debug 与 Release 已分包共存，互相安装不会再冲突；仅在同一包名更换签名密钥（例如换了一台开发机的 debug keystore 或替换 release keystore）导致 `INSTALL_FAILED_UPDATE_INCOMPATIBLE` 时，才需要先卸载对应包再安装（**注意：卸载会清空该包内的登录 Cookie、Keystore 身份与已保存设备列表**）：

```bash
# 仅按需卸载冲突的包（Debug 为 cn.preflite.conflua.debug，Release 为 cn.preflite.conflua）
adb -s <serial> uninstall cn.preflite.conflua.debug
adb -s <serial> install mobile/android/app/build/outputs/apk/debug/app-debug.apk
```

### 3.3 测试 GitHub Release 应用内覆盖升级

Android 覆盖升级要求**同包名 + 同签名证书 + 更高 `versionCode`**，因此无法用 Debug 签名包（`cn.preflite.conflua.debug`）原地升级为 GitHub Release 正式包。可在保留手机上 `Conflua Debug` 的同时，为正式包 `cn.preflite.conflua` 注入较低版本号编译并安装签名 Release APK：

```bash
CONFLUA_ANDROID_VERSION_NAME=0.1.0 CONFLUA_ANDROID_VERSION_CODE=1000 \
  make android-install variant=release serial=<serial>
```

安装后打开桌面上的 **Conflua**（正式版）进入「客户端设置 → 关于」，即可端到端验证检查更新、下载、SHA-256 / 包名 / `versionCode` 校验与系统安装器覆盖升级。

## 4. 端口转发与常用调试命令

### 4.1 通过 `adb reverse` 直连本机服务

使用 USB 连接真机或模拟器时，可将手机端回环端口转发到开发机，无需依赖局域网互通：

```bash
# 转发 LAN 访问端口（默认 9082）；配好后在 App 内添加网关 http://127.0.0.1:9082
adb -s <serial> reverse tcp:9082 tcp:9082

# 如需联调 Vite 前端热更新（9080，需同时运行 make webapi 与 make web）
adb -s <serial> reverse tcp:9080 tcp:9080

# 查看或清理当前端口转发规则
adb -s <serial> reverse --list
adb -s <serial> reverse --remove-all
```

在 Android 模拟器中，若不配置 `adb reverse`，也可在 App 内直接连接 `http://10.0.2.2:9082` 或开发机局域网地址 `http://<pc-lan-ip>:9082`。

### 4.2 日志与进程控制

```bash
# 查看 Capacitor 与 WebView 日志
adb -s <serial> logcat -s Capacitor Chromium

# 强行停止应用（用于验证冷启动与持久化恢复；Release 正式版包名为 cn.preflite.conflua）
adb -s <serial> shell am force-stop cn.preflite.conflua.debug
```

WebView 页面与网络排查可在电脑 Chrome 打开 `chrome://inspect/#devices`，在目标设备下找到 `cn.preflite.conflua.debug`（Release 正式版为 `cn.preflite.conflua`）后点击 **inspect**。

### 4.3 手机截屏

仅连接一台设备时可省略 `-s <serial>`。

- **通用方式（Windows PowerShell / Git Bash / macOS / Linux 均安全）**：先截屏到手机临时文件再拉回本地并清理，避免终端重定向损坏 PNG 二进制流：

```bash
adb -s <serial> shell screencap -p /sdcard/screen.png
adb -s <serial> pull /sdcard/screen.png ./screen.png
adb -s <serial> shell rm /sdcard/screen.png
```

- **一步直出到电脑（不写手机存储）**：
  - CMD / Git Bash / macOS / Linux：
    ```bash
    adb -s <serial> exec-out screencap -p > screen.png
    ```
  - **Windows PowerShell 注意**：不能直接用 `>`（PowerShell 会按文本重新编码导致 PNG 损坏），需套一层 `cmd /c`：
    ```powershell
    cmd /c "adb -s <serial> exec-out screencap -p > screen.png"
    ```

*(若当前屏幕处于受系统 `FLAG_SECURE` 保护的隐私页面，截屏会返回黑图或被拒绝；Conflua 正常页面均可直接截取。)*

## 5. 常见问题排查

### 5.1 多设备报错：`error: more than one device/emulator`

运行 `adb devices -l` 获取目标 `<serial>`，随后在所有命令中补充 `-s <serial>`，或使用 `make android-install serial=<serial>`。

### 5.2 BlueStacks 5 安装报错：`adb.exe: connect error for write: closed`

较新版本的 Android SDK Platform-Tools（如 `37.x`）与 BlueStacks 5 内置的旧版 `adbd` 可能存在文件同步协议不兼容，导致 `adb install` 断开连接。可按以下任一方式绕过：

1. **窗口拖放安装（最简单）**：将 `mobile/android/app/build/outputs/apk/debug/app-debug.apk` 直接拖进 BlueStacks 窗口（或点击右侧边栏「安装 APK」）。安装完成后直接在 App 中连接 `http://<pc-lan-ip>:9082` 或 `http://10.0.2.2:9082`，无需 `adb reverse`。
2. **改用 BlueStacks 自带 `HD-Adb.exe`**：先关闭原 `adb` 守护进程（避免 `5037` 端口冲突），再通过模拟器自带版本连接并安装：

```bash
adb kill-server
"C:/Program Files/BlueStacks_nxt/HD-Adb.exe" connect 127.0.0.1:5555
"C:/Program Files/BlueStacks_nxt/HD-Adb.exe" -s 127.0.0.1:5555 install -r mobile/android/app/build/outputs/apk/debug/app-debug.apk
```

（若 BlueStacks 安装在其他盘符，替换上述 `HD-Adb.exe` 路径即可。）

### 5.3 已配对的无线设备在 `adb devices` 中看不到

完成配对只表示电脑已获得该手机的调试授权，不会自动建立连接；手机切 Wi-Fi、息屏休眠或重新开关「无线调试」后，连接端口也会随机变化。无需重新执行 `adb pair`，按下面步骤重新连接即可：

```bash
# 1. 发现局域网内当前广播的无线调试地址（查看 _adb-tls-connect._tcp 条目）
adb mdns services

# 2. 使用输出的 <phone-ip>:<connect-port> 建立连接并确认状态为 device
adb connect <phone-ip>:<connect-port>
adb devices -l
```

若 `adb mdns services` 无输出，确认手机「无线调试」开关处于开启状态、手机与电脑接入同一局域网，且未开启会阻断局域网组播的代理或防火墙隔离；也可直接查看手机「无线调试」主页面的「IP 地址和端口」后手动执行 `adb connect`。

### 5.4 `adb pair` 报 `error: protocol fault (couldn't read status message)` 或无响应

该报错通常表示目标 `IP:端口` 不可达、端口类型用错或配对弹窗已失效，按顺序核对：

1. **核对 IP 网段与拼写**：确认输入的 IP 与电脑当前局域网网段一致（例如 `192.168.31.x` 误输为 `192.168.21.x` 会导致连接超时报错）。可先执行 `adb mdns services` 核对手机在局域网中的真实 IP。
2. **区分「配对端口」与「连接端口」**：`adb pair` 必须使用手机「无线调试 → 使用配对码配对设备」弹窗中显示的临时配对端口与 6 位配对码，且配对过程中保持该弹窗打开；配对完成后再改用「无线调试」主页面显示的连接端口执行 `adb connect`。
3. **避免重复配对**：若该电脑此前已成功配对过此手机，直接按第 `5.3` 节执行 `adb mdns services` 与 `adb connect` 即可，无需反复 `adb pair`。
