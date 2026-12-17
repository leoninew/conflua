# Android ADB 连接、安装与真机调试指南

本文档覆盖 `adb` 环境准备、USB / 无线 / 模拟器连接、APK 安装、端口转发、日志与 WebView 调试、双模真机验收及常见问题排查。工程构建入口见 [mobile/README.md](../../mobile/README.md)，签名与升级验证见 [android-signing-release.md](./android-signing-release.md)。

## 1. 安装并确认 `adb`

按系统安装 Android SDK Platform-Tools：

- **Windows（winget）**：`winget install Google.PlatformTools`
- **Windows（已有 Android SDK）**：将 `$ANDROID_HOME/platform-tools` 加入 `PATH`
- **macOS（Homebrew）**：`brew install --cask android-platform-tools`
- **Linux（Debian / Ubuntu）**：`sudo apt-get update && sudo apt-get install -y adb`
- **离线压缩包**：下载 [SDK Platform-Tools](https://developer.android.com/tools/releases/platform-tools) 并把 `platform-tools` 加入 `PATH`

确认可执行：

```bash
adb version
```

## 2. 连接设备并查看序列号

### 2.1 USB 真机

1. 在手机「设置 → 关于手机」连续点击版本号开启「开发者选项」。
2. 在「开发者选项」开启「USB 调试」，连接数据线并在手机弹窗中点击允许。

### 2.2 Android 11+ 无线调试

手机与电脑接入同一局域网后，在手机「开发者选项 → 无线调试」开启开关：

1. **已通过 USB 授权过本机（免配对码）**：直接用 mDNS 发现端口并连接：
   ```bash
   adb mdns services
   adb connect <phone-ip>:<connect-port>
   adb devices -l
   ```
2. **首次纯无线配对**：进入手机「无线调试 → 使用配对码配对设备」，保持弹窗打开执行配对，再连接主页面或 `adb mdns services` 显示的连接端口（注意配对端口与连接端口不同）：
   ```bash
   adb pair <phone-ip>:<pair-port>
   adb connect <phone-ip>:<connect-port>
   adb devices -l
   ```
3. **端口变化重连**：切 Wi-Fi、息屏休眠或重新开关无线调试后连接端口通常会变，无需重新配对，重跑 `adb mdns services` + `adb connect` 即可。
4. **备选（插线临时切无线）**：插线状态执行 `adb tcpip 5555`，拔线后 `adb connect <phone-ip>:5555`（手机重启失效）。

### 2.3 本机模拟器（如 BlueStacks）

在模拟器设置开启 **Android 调试桥（ADB）** 后连接其监听端口：

```bash
adb connect 127.0.0.1:5555
```

### 2.4 设备状态判定

```bash
adb devices -l
```

首列为设备序列号 `<serial>`，第二列状态含义：

| 状态 | 含义与处理 |
| --- | --- |
| `device` | 已就绪，可执行安装与调试命令。 |
| `unauthorized` | 尚未确认授权；解锁屏幕允许 USB 调试，或重新插拔数据线。 |
| `offline` | 连接断开或无响应；执行 `adb reconnect` 或重新连接。 |

列表为空时确认数据线支持传输且驱动正常，必要时重启服务：`adb kill-server && adb start-server && adb devices -l`。

## 3. 安装 APK

> **多设备必读**：`adb devices -l` 存在多台设备时，必须通过 `serial=<serial>` 或 `adb -s <serial>` 指定目标设备，否则会报 `more than one device/emulator`。仅一台设备时可省略。

正式版（`cn.preflite.conflua` / `Conflua`）与调试版（`cn.preflite.conflua.debug` / `Conflua Debug`）已分包隔离、可同机并存（详见 [mobile/README.md](../../mobile/README.md#应用标识与双版本隔离)）。

### 3.1 编译并安装（推荐）

```bash
make android-install                                  # 单设备编译并安装 Debug APK
make android-install serial=<serial>                  # 多设备指定序列号
make android-install variant=release serial=<serial>  # 安装签名 Release APK（需先配置签名）
```

### 3.2 直接安装已有 APK 与签名冲突处理

`-r` 会保留同包名数据、Keystore 身份与已保存设备列表：

```bash
adb -s <serial> install -r mobile/android/app/build/outputs/apk/debug/app-debug.apk
adb -s <serial> install -r mobile/android/app/build/outputs/apk/release/app-release.apk
```

仅在同一包名更换签名密钥导致 `INSTALL_FAILED_UPDATE_INCOMPATIBLE` 时，才需要先卸载再安装（**会清空该包内 Cookie、Keystore 身份与已保存设备列表**）：

```bash
adb -s <serial> uninstall cn.preflite.conflua.debug
adb -s <serial> install mobile/android/app/build/outputs/apk/debug/app-debug.apk
```

端到端验证应用内覆盖升级（低版本号正式包安装）见 [android-signing-release.md](./android-signing-release.md#4-验证-github-release-应用内覆盖升级)。

## 4. 端口转发、日志与常用调试

### 4.1 `adb reverse` 直连本机服务

USB 连接时可将手机回环端口转发到开发机，无需局域网互通：

```bash
# 转发 LAN 端口（默认 9082）；在 App 内添加 http://127.0.0.1:9082
adb -s <serial> reverse tcp:9082 tcp:9082

# 联调 Vite 前端热更新（需同时运行 make webapi 与 make web）
adb -s <serial> reverse tcp:9080 tcp:9080

# 查看或清理转发规则
adb -s <serial> reverse --list
adb -s <serial> reverse --remove-all
```

模拟器不配置 `adb reverse` 时，也可在 App 中连接 `http://10.0.2.2:9082` 或 `http://<pc-lan-ip>:9082`。

### 4.2 日志、进程控制与 WebView 检查

```bash
# 查看 Capacitor 与 WebView 日志
adb -s <serial> logcat -s Capacitor Chromium

# 强行停止应用（验证冷启动与持久化；正式版包名为 cn.preflite.conflua）
adb -s <serial> shell am force-stop cn.preflite.conflua.debug
```

WebView 页面与网络排查：在电脑 Chrome 打开 `chrome://inspect/#devices`，点击目标设备下 `cn.preflite.conflua.debug`（或 `cn.preflite.conflua`）的 **inspect**。可在 Network 检查探活与 WebSocket，在 Application 检查 `conflua_grant_*` / `conflua_lan_grant`，在 Console 核验 `window.__confluaAndroidShell?.getShellInfo()` 与返回键消费逻辑。

### 4.3 手机截屏

- **通用方式（跨终端安全，不损坏 PNG）**：
  ```bash
  adb -s <serial> shell screencap -p /sdcard/screen.png
  adb -s <serial> pull /sdcard/screen.png ./screen.png
  adb -s <serial> shell rm /sdcard/screen.png
  ```
- **直出到电脑（Git Bash / macOS / Linux）**：
  ```bash
  adb -s <serial> exec-out screencap -p > screen.png
  ```
  > Windows PowerShell 禁止直接用 `>`（会按文本重编码损坏 PNG），需改用 `cmd /c "adb -s <serial> exec-out screencap -p > screen.png"`。

## 5. 双模真机验证清单

1. **准备 PC 端**：启动包含当前前端构建的 Conflua，在 PC「设置 → 连接」确认「局域网」监听（默认 `9082`，防火墙放行专用网络）与「网关」（默认 `https://conflua.preflite.cn`）状态；先在手机浏览器打开直连链接确认可达配对页。
2. **添加设备与多通道聚合**：在 Android「连接管理」先后添加同一台 PC 的网关地址（`https://conflua.preflite.cn/?instance=<id>`）与局域网地址（`http://<pc-lan-ip>:9082`）：
   - 纯 HTTPS 无 `?instance=` 提示缺失设备标识；有效但离线地址立即留存列表；
   - 同一 `instanceId` 自动合并为单张设备卡片并显示 `局域网` / `网关` 标签；
   - 发起配对并在 PC「设置 → 连接 → 授权管理」核对 6 位确认码（有效上限 3 分钟），批准后验证 WebSocket 实时更新、相册发图、图片预览与返回键逐层关闭浮层。
3. **选路、切源与冷启动**：局域网可达时点击设备优先走局域网；通过设备菜单切至网关确认直达聊天室且本地外观/语言/设备名不被重置；关闭 Wi-Fi 走蜂窝网络自动回落网关；`am force-stop` 后重开验证冷启动直达最近设备，断网或超时落回本地「连接管理」错误条与重试入口。
4. **撤销与安全边界**：在 PC 撤销 LAN 授权确认断流退回配对页；验证公网明文 HTTP 被拒绝、允许的 HTTPS 外链由系统浏览器打开。若手机浏览器也打不开 LAN 地址，排查 VPN / 虚拟网卡、Wi-Fi 客户端隔离与防火墙规则。

## 6. 常见问题排查

### 6.1 `error: more than one device/emulator`

运行 `adb devices -l` 获取目标 `<serial>`，随后使用 `adb -s <serial>` 或 `make android-install serial=<serial>`。

### 6.2 BlueStacks 5 安装报错：`adb.exe: connect error for write: closed`

较新 Platform-Tools（如 `37.x`）与 BlueStacks 5 内置旧版 `adbd` 存在同步协议兼容问题，可任选其一绕过：

1. 直接将 `app-debug.apk` 拖入 BlueStacks 窗口（或右侧边栏「安装 APK」），安装后连 `http://<pc-lan-ip>:9082` 或 `http://10.0.2.2:9082`。
2. 停掉原 `adb` 后改用 BlueStacks 自带 `HD-Adb.exe`：
   ```bash
   adb kill-server
   "<BlueStacks安装目录>/HD-Adb.exe" connect 127.0.0.1:5555
   "<BlueStacks安装目录>/HD-Adb.exe" -s 127.0.0.1:5555 install -r mobile/android/app/build/outputs/apk/debug/app-debug.apk
   ```

### 6.3 已配对的无线设备在 `adb devices` 中看不到

配对仅授予调试信任，不维持连接；切网、休眠或重开无线调试会改变连接端口。无需重新 `adb pair`，执行 `adb mdns services` 获取新端口后 `adb connect <phone-ip>:<connect-port>`；若 `mdns` 无输出，排查组播代理/防火墙并直接查看手机无线调试主页面的「IP 地址和端口」。

### 6.4 `adb pair` 报 `protocol fault (couldn't read status message)` 或无响应

按顺序核对：① 输入的 IP 网段与电脑当前局域网一致（可用 `adb mdns services` 校验）；② `adb pair` 使用的是「使用配对码配对设备」弹窗里的配对端口而非主页面的连接端口，且配对期间保持弹窗打开；③ 已配对过的设备不要重复 `adb pair`，直接执行 `adb connect`。
