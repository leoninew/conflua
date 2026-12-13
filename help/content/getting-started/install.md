# 下载与安装

Conflua 提供桌面应用、Android 原生应用与移动 Web / PWA 三种终端形态。所有正式安装包及 `.sha256` 校验文件统一发布在 [GitHub Releases](https://github.com/leoninew/conflua/releases/latest)。

## 平台与安装包一览

| 端 | 资产文件名 | 适用角色 | 系统要求 |
| --- | --- | --- | --- |
| **Windows x64** | `conflua-<version>-windows-x64.zip` | 宿主开发机 / 多 PC 控制端 / CLI | Windows 10/11 x64，需 Microsoft Edge WebView2 Runtime |
| **macOS Apple Silicon** | `conflua-<version>-macos-arm64.zip` | 宿主开发机 / 多 PC 控制端 / CLI | Apple Silicon (M 系列) macOS |
| **macOS Intel** | `conflua-<version>-macos-amd64.zip` | 宿主开发机 / 多 PC 控制端 / CLI | x86_64 Intel macOS |
| **Android 原生应用** | `conflua-<version>-android.apk` | 移动端多设备控制端（本地 Hub + TTS） | Android 设备（需允许安装未知来源应用） |
| **移动 Web / PWA** | 无需单独下载 | 手机或异地浏览器快速接入 | 现代浏览器（Chrome / Safari 等） |

> 每个发布包均附带同名 `.sha256` 文件，桌面端与 Android 应用内更新会自动完成 SHA-256 校验。

## Windows 桌面版

1. 下载 `conflua-<version>-windows-x64.zip` 并解压到固定目录。
2. 保持 `conflua.exe` 与同级 `_internal/` 目录完整，不要单独移动 `conflua.exe`。
3. 双击 `conflua.exe` 启动桌面应用；若系统缺少 WebView2 Runtime，请先安装 Microsoft Edge WebView2 Runtime。
4. 如需在终端使用 CLI，直接调用解压目录中的 `conflua.exe`（可将该目录加入 `PATH`）。

## macOS 桌面版

1. 按芯片架构下载 `macos-arm64.zip`（Apple Silicon）或 `macos-amd64.zip`（Intel）并解压。
2. 将 `Conflua.app` 拖入「应用程序」目录后打开。
   - 当前 macOS 打包版采用 ad-hoc 签名，未含公证与 DMG 安装器；首次打开若被系统拦截，可在「系统设置 → 隐私与安全性」中选择「仍要打开」。
3. 桌面端启动时会自动从登录 shell 补全 `PATH` 与常用环境变量，以便定位本机安装的智能体 CLI 与 Node 环境；如需在终端调用 CLI，可执行 `Conflua.app/Contents/MacOS/conflua`。

## Android 原生应用

1. 在手机下载 `conflua-<version>-android.apk` 并安装（按系统提示授予安装未知应用权限）。
2. 首次打开会 **0ms 直接进入本地「连接管理」Hub**，无需先访问远端服务器。
3. 点击「添加设备」粘贴目标 PC 的局域网（LAN）或网关（GATE）地址即可开始配对。详见 [手机端（Android App 与 PWA）](../multi-device/mobile.md)。

> **正式版与 Debug 版共存**：开发者自编译的 Debug APK 使用独立包名 `cn.preflite.conflua.debug`、应用名 `Conflua Debug` 与独立设备标识，可与正式版 `cn.preflite.conflua` 安装在同一台手机上互不冲突。

## 移动 Web / PWA

如果你使用 iOS 设备或暂不安装 Android APK，可以直接用手机浏览器访问目标 PC 的局域网地址或公网网关地址，并通过浏览器添加到主屏幕：

- **Android Chrome**：菜单 → 「安装应用」或「添加到主屏幕」。
- **iOS Safari**：底部分享按钮 → 「添加到主屏幕」。

以独立主屏应用打开时，Conflua 会适配顶部安全区并在前后台切换时自动重连实时消息流。

## 源码运行与 CLI 安装

如果你在仓库本地开发或希望仅使用无界面服务模式：

```bash
make deps      # 安装锁定依赖
make desktop   # 构建前端并启动本地桌面壳
make install   # 安装 conflua CLI 并同步插件至本机客户端
```

纯 Web 服务端（`conflua serve` 或 `make webapi`）默认监听 `http://127.0.0.1:9081`。桌面版与 CLI 完整入口说明见 [CLI 命令总览](../reference/cli.md#desktop-entry)。
