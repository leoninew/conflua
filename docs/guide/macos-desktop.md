# macOS 桌面使用与开发指南

下载和启动 macOS 桌面应用所需的环境见帮助站点：[桌面版入口](https://leoninew.github.io/conflua/reference/cli.html#desktop-entry)。

从源码构建发布包的步骤见[桌面发布指南](./releases.md)。

## 并行版本对比（PyWebView vs Tauri 2）

macOS（`amd64` / `arm64`）同时支持 **PyWebView** 与 **Tauri 2** 两种桌面发行形态，共用 `~/.conflua/` 数据目录（单实例锁 `desktop.lock` 跨版本生效，同一时刻仅运行一个实例）：

| 维度 | PyWebView 版 | Tauri 2 版（未签名预览） |
| --- | --- | --- |
| 产物命名 | `conflua-<ver>-macos-{amd64,arm64}.zip` | `conflua-<ver>-macos-{amd64,arm64}-tauri.zip` + `.sha256` |
| `.app` 目录布局 | `Contents/MacOS/conflua`（GUI/CLI 一体）、`Contents/Frameworks/` | `Contents/MacOS/conflua`（Rust 外壳）、`Contents/Resources/backend/conflua-cli` + `_internal/` |
| 命令行 / MCP 入口 | `Conflua.app/Contents/MacOS/conflua` | `Conflua.app/Contents/Resources/backend/conflua-cli` |
| 托盘与窗口行为 | PyWebView Cocoa 托盘与窗口 | Tauri 菜单栏托盘（`icon_as_template(false)` 保留彩色图标与橙色未读红点）+ `RunEvent::Reopen` Dock 点击置前主窗口 |
| 应用内更新 | 匹配 `macos-{amd64,arm64}.zip` | 匹配 `macos-{amd64,arm64}-tauri.zip`，自动识别外层 `Conflua.app` 并整包替换 |
| 分发与签名状态 | ad-hoc 签名，随 GitHub Release 发布 | 当前未签名，仅作为 CI workflow artifact 保存供抽查，**不进入 Draft Release**（Developer ID 签名、公证与 DMG/updater 见 `macos-tauri-signing` 计划） |

## 源码结构

- `src/conflua/bootstrap/desktop/host/`：外壳无关的桌面宿主层（本地服务生命周期、单实例锁、窗口状态、系统菜单动作、本地化消息、启动参数、退出编排、托盘协议、应用更新、`/local/desktop/*` 路由与安全校验、SSE 事件总线与 `sidecar.py` 无窗口宿主入口），禁止导入 `webview`、`clr`、`System`、`AppKit` 或 `pywebview` 子包。
- `src/conflua/bootstrap/desktop/pywebview/`：PyWebView 外壳适配器（`app.py`、`bridge.py`、`window.py`、`launch.py`、`tray.py`），依赖方向严格为 `pywebview → host → application / infrastructure`。
- `desktop/`：Tauri 2 Rust 桌面外壳工程（见 [desktop/README.md](../../desktop/README.md)），macOS 上优先定位 `Contents/Resources/backend/conflua-cli`，回退同目录与 `CONFLUA_DESKTOP_HOST_CMD`。
- `web/src/services/shell/`：前端外壳适配层，统一三态平台判定（`shellKind()`）与桌面桥接访问（Tauri 走 `tauriAdapter.ts` + SSE 桥；PyWebView 走 `pywebviewAdapter.ts`）。
- `packaging/pywebview/`：PyWebView 打包配置（`conflua.spec`）；`packaging/tauri/`：Tauri 2 Python sidecar 打包配置（`backend.spec`，排除 `webview` 与 PyObjC/Cocoa 绑定）。

## Tauri 2 `.app` 组装、WKWebView 差异与未签名说明

- **`.app` 组装结构**：`make desktop-tauri-build` 先运行前端构建、PyInstaller（`packaging/tauri/backend.spec`）与 `cargo build --release`，再组装 `dist/tauri/Conflua.app`（`Contents/MacOS/conflua`、`Contents/Resources/backend/{conflua-cli,_internal}`、`Contents/Resources/conflua-macos.icns`、`Contents/Info.plist`），并通过 `/usr/bin/lipo -archs` 同时核验 Rust 外壳与 `conflua-cli` 的目标架构，最后用 `ditto` 打包为版本化 ZIP 与 `.sha256`。
- **进程生命周期**：macOS 无 Windows Job Object，优雅退出时由外壳发送 `POST /local/desktop/shutdown` 并关闭 sidecar stdin；若外壳异常崩溃，sidecar 的 1 秒 `--parent-pid` 看门狗会自动回收退出。sidecar 启动期同样保留 `hydrate_macos_shell_environment` 以补齐 Finder 启动时的 PATH 与环境。
- **WKWebView 与 PyWebView 差异**：
  - Tauri 2 使用系统 WKWebView 并遵循 `tauri.conf.json` 能力边界；前端本地存储（`localStorage` / `IndexedDB`）位于应用 WebView 数据目录，与 PyWebView 各自独立，而聊天室数据库、偏好设置、窗口状态与远程访问配置全部持久化在共享的 `~/.conflua/` 中，跨版本切换数据无缝保留。
  - `desktop_update` 在 macOS Tauri 下从 `Contents/Resources/backend/conflua-cli` 向上识别外层 `Conflua.app`（同步保留 App Translocation 与目录可写性检测），下载校验后整包替换 `Conflua.app` 并重新拉起。
- **未签名与 Gatekeeper 提示**：当前 macOS Tauri 产物未经过 Apple Developer ID 签名与公证（仅用于开发与 CI 抽查）。从 CI artifact 下载并在本机试用时，如触发 Gatekeeper 拦截，需在确认来源后右键打开或在「系统设置 → 隐私与安全性」放行；正式签名的 `.app` / DMG 与签名公证流水线将在 `macos-tauri-signing` 计划中落地。

## 本地开发与构建

```bash
# PyWebView 版
make desktop-dev
make desktop-build
make desktop-smoke

# Tauri 2 版（需 Rust 1.90+ 工具链，在原生 x86_64 或 arm64 Python 环境下运行）
make desktop-tauri-dev
make desktop-tauri-build
make desktop-tauri-smoke
```

- 在 `macos-15-intel`（`amd64`）上构建需使用静态 OpenSSL 链接 `cryptography`（参考 `.github/workflows/build-desktop.yml` 中的 `build-macos-tauri` 步骤）。
- 调试时可通过独立 `HOME` 与 `CONFLUA_SERVER__PORT=0` 隔离数据目录，避免影响本机日常使用的 `~/.conflua/`。
