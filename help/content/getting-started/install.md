# 下载与安装

所有正式安装包统一发布在 [GitHub Releases](https://github.com/leoninew/conflua/releases/latest)。

| 平台 | 下载文件 | 怎么用 |
| --- | --- | --- |
| **Windows x64** | `conflua-<version>-windows-x64-setup.exe` / `conflua-<version>-windows-x64.zip` | 推荐使用按用户安装 NSIS 安装包（免管理员权限，配 `.sig` / `latest.json` 自动更新）；亦提供免安装便携 `.zip`（配 `.sha256`，支持应用内原地自动更新） |
| **macOS（Apple Silicon / Intel）** | `conflua-<version>-macos-arm64.zip` / `conflua-<version>-macos-amd64.zip` | 解压后把 `Conflua.app` 拖进应用程序打开（配 `.sha256`） |
| **Android** | `conflua-<version>-android.apk` | 手机直接安装（配 `.sha256`），通过局域网或网关连电脑 |
| **移动 Web / PWA** | 无需下载 | 手机浏览器打开电脑地址，添加到主屏幕即可 |

## Windows 桌面版

Windows x64 统一采用 Tauri 2（Rust 外壳 + WebView2 + Python sidecar），提供**按用户安装 NSIS 安装包**（推荐）与**免安装便携 ZIP**两种正式包：

1. **安装版（推荐）**：下载并运行 `conflua-<version>-windows-x64-setup.exe` 完成按用户安装（无需管理员权限；如系统提示缺少 WebView2 Runtime，按提示安装即可）。
2. **便携版**：下载 `conflua-<version>-windows-x64.zip` 解压到可写目录后直接双击 `conflua.exe` 运行，支持应用内校验 `.sha256` 并自动原地覆盖升级。
3. 目录内的 `conflua.exe` 依赖同级 `conflua-cli.exe` 与 `_internal/`，请勿将 `conflua.exe` 单独拷走。
4. 命令行或 stdio MCP 入口为目录中的 `conflua-cli.exe`（可按需加入 `PATH`）。
5. **从旧版（`v0.228.0` / `v0.237.1`）升级说明**：`v0.239.2` 起已支持直接自动升级至当前无 `-tauri` 后缀正式版；若仍停留在早期 `v0.228.0` / `v0.237.1` PyWebView 或便携版，请先升级至 `v0.239.2` 或手动下载最新安装包。升级后旧便携目录原样保留，应用首次启动会提示手动清理（程序不会自动删除）；命令行入口由 `conflua.com` 换为 `conflua-cli.exe`（托管 MCP 会自动重同步，手工 CLI 脚本需同步调整）；`~/.conflua/` 数据自动沿用。

## macOS 桌面版

1. 按芯片选择 Apple Silicon（`arm64`）或 Intel（`amd64`）对应的 `.zip` 解压，把 `Conflua.app` 放进「应用程序」。
2. **首次打开放行**：当前版本尚未经过 Apple Developer ID 公证；首次打开若系统提示无法验证开发者，请在确认来源后右键点「打开」，或到「系统设置 → 隐私与安全性」里点「仍要打开」。若使用团队/自用固定自签证书，请一次性导入并信任对应公钥 `.cer`（见仓库 `docs/guide/macos-signing-release.md`），之后覆盖升级可保留隐私授权。
3. 桌面应用启动时会自动读取登录 shell 的 `PATH`，通常能直接找到本机装好的智能体 CLI。命令行可执行文件位于 `Conflua.app/Contents/Resources/backend/conflua-cli`。
4. **从旧版（`v0.228.0` / `v0.237.1`）升级说明**：`v0.239.2` 及以上版本可直接应用内自动升级至当前无 `-tauri` 后缀 `.zip`；仍停留在早期 `v0.228.0` / `v0.237.1` PyWebView 的设备请先升级至 `v0.239.2` 或手动下载覆盖 `Conflua.app`。共享 `~/.conflua/` 核心数据完整保留，但 WKWebView `localStorage` 彼此独立，界面缩放、消息提醒开关和未发草稿等轻量前端状态会重置一次；CLI 路径由 `Contents/MacOS/conflua` 调整为 `Contents/Resources/backend/conflua-cli`。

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
make desktop            # 构建前端并启动开发态桌面版（Tauri 2，需 Rust 1.90+）
make install            # 安装可编辑 conflua CLI（自带插件由启动时自动同步）
make uninstall          # 卸载 CLI、插件及本机市场注册
```

无界面服务模式（`make webapi` 或 `uv run --locked --no-sync python -m conflua.server`）默认监听 `http://127.0.0.1:9081`。更多命令行说明见 [CLI 命令总览](../reference/cli.md#desktop-entry)。
