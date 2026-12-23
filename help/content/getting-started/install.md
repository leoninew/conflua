# 下载与安装

所有正式安装包统一发布在 [GitHub Releases](https://github.com/leoninew/conflua/releases/latest)。

| 平台 | 下载文件 | 怎么用 |
| --- | --- | --- |
| **Windows x64（PyWebView）** | `conflua-<version>-windows-x64.zip` | 解压后双击 `conflua.exe`（需 WebView2 Runtime） |
| **Windows x64（Tauri 2，并行版）** | `conflua-<version>-windows-x64-tauri.zip` | 解压后双击 `conflua.exe`（需 WebView2 Runtime；Rust 外壳 + Python sidecar） |
| **macOS（Apple Silicon / Intel）** | `macos-arm64.zip` / `macos-amd64.zip` | 解压后把 `Conflua.app` 拖进应用程序打开 |
| **Android** | `conflua-<version>-android.apk` | 手机直接安装，通过局域网或网关连电脑 |
| **移动 Web / PWA** | 无需下载 | 手机浏览器打开电脑地址，添加到主屏幕即可 |

## Windows 桌面版

Windows x64 提供 **PyWebView** 与 **Tauri 2** 两种并行版本，核心功能一致，均共用 `~/.conflua/` 数据目录（配置、数据库、窗口状态与单实例锁，同一时刻只运行一个实例），按需择一解压使用：

1. 下载并解压 `conflua-<version>-windows-x64.zip`（PyWebView）或 `conflua-<version>-windows-x64-tauri.zip`（Tauri 2）到固定目录。
2. 保留同目录下的 `_internal/` 文件夹（Tauri 版还需保留同级 `conflua-cli.exe`），不要把 `conflua.exe` 单独拷走。
3. 双击 `conflua.exe` 启动；如果系统提示缺少 WebView2 Runtime，按提示安装即可。
4. 想在终端用命令行或 stdio MCP：PyWebView 版运行解压目录里的 `conflua.exe`（内部由 `conflua.com` 转发），Tauri 版运行同目录里的 `conflua-cli.exe`（也可将该目录加入 `PATH`）。
5. 两个版本的应用内更新相互独立：PyWebView 版只升级到后续 PyWebView 制品，Tauri 版只升级到后续 Tauri 制品；切换版本时只需关闭旧版后启动新版，本地数据自动沿用。

## macOS 桌面版

1. 按芯片选择 `macos-arm64.zip`（M 系列）或 `macos-amd64.zip`（Intel）解压，把 `Conflua.app` 放进「应用程序」。
2. 首次打开如果系统提示无法验证开发者，到「系统设置 → 隐私与安全性」里点「仍要打开」。
3. 桌面应用启动时会自动读取登录 shell 的 `PATH`，通常能直接找到本机装好的智能体 CLI。命令行可执行文件在 `Conflua.app/Contents/MacOS/conflua`。

## Android App

1. 下载并安装 `conflua-<version>-android.apk`（按系统提示允许安装未知来源应用）。
2. 打开后直接进入本地「连接管理」，点「添加设备」粘贴目标电脑的局域网或网关地址即可开始配对。详细步骤见 [手机端（Android App 与 PWA）](../multi-device/mobile.md)。

> 开发者自己编译的调试版使用独立名称 `Conflua Debug`，可以和正式版装在同一台手机上互不干扰。

## 手机浏览器 / PWA（含 iOS）

在手机浏览器打开目标电脑的局域网或网关地址后，可以像 App 一样加到主屏幕：

- **iOS Safari**：点底部分享按钮 → 「添加到主屏幕」。
- **Android Chrome**：点右上角菜单 → 「安装应用」或「添加到主屏幕」。

## 从源码启动

```bash
make deps               # 安装依赖
make desktop-dev        # 构建前端并启动开发态桌面版（PyWebView）
make desktop-tauri-dev  # 构建前端并启动开发态桌面版（Tauri 2，需 Rust 1.90+）
make install            # 安装可编辑 conflua CLI（自带插件由启动时自动同步）
make uninstall          # 卸载 CLI、插件及本机市场注册
```

无界面服务模式（`make webapi` 或 `uv run --locked --no-sync python -m conflua.server`）默认监听 `http://127.0.0.1:9081`。更多命令行说明见 [CLI 命令总览](../reference/cli.md#desktop-entry)。
