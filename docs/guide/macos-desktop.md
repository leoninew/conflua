# macOS 桌面使用与开发指南

下载和启动 macOS 桌面应用所需的环境见帮助站点：[桌面版入口](https://leoninew.github.io/conflua/reference/cli.html#desktop-entry)。

从源码构建发布包的步骤见[桌面发布指南](./releases.md)。

## 发行形态与目录布局

macOS（`amd64` / `arm64`）仅发布 **Tauri 2** 正式版（GitHub Release 已停止发布 PyWebView 版，且已在 `v0.239.2` 过渡版发布后统一移除 `-tauri` 资产名后缀）：

| 维度 | 说明 |
| --- | --- |
| Release 资产（4 项必填） | `conflua-<ver>-macos-amd64.zip` + `.sha256`、`conflua-<ver>-macos-arm64.zip` + `.sha256`（按架构原生构建，非 universal2） |
| 本地构建输出 | `dist/Conflua.app` |
| `.app` 目录布局 | `Contents/MacOS/conflua`（Tauri Rust 外壳）、`Contents/Resources/backend/conflua-cli`（默认 Rust 后端 sidecar）+ `_internal/resources/`（前端与静态资源，兼容存量 Python 更新器布局校验）、`Contents/Resources/conflua-macos.icns`、`Contents/Info.plist` |
| 命令行 / MCP 入口 | `Conflua.app/Contents/Resources/backend/conflua-cli` |
| 托盘、菜单与窗口行为 | 菜单栏托盘（`icon_as_template(false)` 保留彩色图标与橙色未读红点）+ macOS 原生应用菜单栏（`MacosAppMenu`）+ `RunEvent::Reopen` Dock 点击置前主窗口 |
| 应用内更新 | `desktop_update` 双匹配 `conflua-<ver>-macos-{amd64,arm64}.zip`（优先）与 `conflua-<ver>-macos-{amd64,arm64}-tauri.zip`（回退）及对应 `.sha256`，自动识别外层 `Conflua.app` 并原地替换 |
| 分发与签名状态 | 随 GitHub Draft Release 发布，GitHub CI 强制使用固定自签 `.p12` 临时钥匙串签名不回退；仅本地未配置证书且非严格模式时回退规范 `ad-hoc`，详见 [macos-signing-release.md](./macos-signing-release.md)；尚未接入 Apple Developer ID 公证与 DMG |

## 源码结构

- `src/conflua/bootstrap/desktop/host/`：桌面宿主层（本地服务生命周期、单实例锁、窗口状态、系统菜单动作、本地化消息、启动参数、退出编排、托盘协议、应用更新、`/local/desktop/*` 路由与安全校验、SSE 事件总线与 `sidecar.py` 无窗口宿主入口），禁止导入 `webview`、`clr`、`System`、`AppKit` 或已退役的 `pywebview` 子包。
- `desktop/`：Tauri 2 Rust 桌面外壳工程（见 [desktop/README.md](../../desktop/README.md)），macOS 上优先定位 `Contents/Resources/backend/conflua-cli`，回退同目录与 `CONFLUA_DESKTOP_HOST_CMD`。
- `web/src/services/shell/`：前端外壳适配层，统一平台判定（`shellKind()` 仅识别 `window.__confluaDesktopShell`）、桌面桥接（`desktopBridge.ts` 返回 `tauriAdapter.ts`）与 `desktopEvents.ts` SSE 桥。
- `packaging/tauri/`：Tauri 2 Python sidecar 打包配置（`backend.spec`，保留 `webview` 与 PyObjC/Cocoa 绑定防回归排除项）。

## `.app` 组装、运行差异与签名说明

- **`.app` 组装结构**：`make desktop-build` 默认使用 Rust 后端 sidecar（`conflua-cli`），先运行前端构建、Rust `cargo build --release -p conflua-cli` 与桌面外壳 `cargo build --release`，再组装 `dist/Conflua.app`（`Contents/MacOS/conflua`、`Contents/Resources/backend/{conflua-cli,_internal/resources}`、`Contents/Resources/conflua-macos.icns`、`Contents/Info.plist`），保留 `_internal/resources/` 目录以兼容存量 Python 桌面版的原地升级布局校验（无 Python 运行时与 wheels）。可通过 `make desktop-build sidecar=python`（或环境变量 `CONFLUA_DESKTOP_SIDECAR=python`）应急回退至 PyInstaller（`packaging/tauri/backend.spec`）。构建过程通过 `/usr/bin/lipo -archs` 同时核验 Rust 外壳与 `conflua-cli` 的目标架构，由内而外执行代码签名与严格校验，最后用 `ditto` 打包为版本化 `.zip` 与 `.sha256`。
- **进程生命周期**：macOS 无 Windows Job Object，优雅退出时由外壳发送 `POST /local/desktop/shutdown` 并关闭 sidecar stdin；若外壳异常崩溃，sidecar 的 1 秒 `--parent-pid` 看门狗会自动回收退出。sidecar 启动期保留 `hydrate_macos_shell_environment` 以补齐 Finder 启动时的 PATH 与环境。
- **从旧版（`v0.228.0` / `v0.237.1`）跨壳升级**：
  - `v0.239.2` 为最后一个保留 `-tauri.zip` 后缀的过渡版，已升级至 `v0.239.2` 的 macOS 客户端会通过双匹配自动升级至当前无后缀 `.zip`；仍停留在 `v0.228.0` / `v0.237.1` 的旧版请先升级到 `v0.239.2` 或手动下载最新 `.zip` 覆盖 `Conflua.app`。
  - `~/.conflua/` 核心数据（项目、频道、消息、任务、设备身份与偏好设置）完整保留；因 WKWebView 使用独立存储容器，浏览器 `localStorage` 内的轻量前端态（界面缩放、消息提醒开关、未发草稿）会重置一次。
  - 命令行 / MCP 可执行路径由旧版 `Conflua.app/Contents/MacOS/conflua` 调整为 `Conflua.app/Contents/Resources/backend/conflua-cli`。
- **`desktop_update` 原地替换**：在 macOS 上从 `Contents/Resources/backend/conflua-cli` 向上识别外层 `Conflua.app`（同步保留 App Translocation 与目录可写性检测），下载校验后整包替换 `Conflua.app` 并重新拉起。
- **代码签名与 Gatekeeper 提示**：使用 [macOS 签名与发布指南](./macos-signing-release.md) 中的固定自签 `.p12` 临时钥匙串签名链（GitHub CI 强制要求 `.p12` 不回退；本地未配置证书且非严格模式时回退规范 `ad-hoc`，显式 `--identifier io.github.leoninew.conflua`）。已导入并信任公钥 `.cer` 的自用 Mac 可在更新后延续 TCC 授权；尚未经 Apple Developer ID 公证，陌生电脑首次下载触发 Gatekeeper 拦截时需右键打开或在「系统设置 → 隐私与安全性 → 仍要打开」放行。

## 本地开发与构建

```bash
# 需 Rust 1.90+ 工具链，在原生 x86_64 或 arm64 Python 环境下运行
make desktop
make desktop-build                  # 默认构建 Rust sidecar 版 dist/Conflua.app 并归档 ZIP
make desktop-build restart=1        # 构建并校验 dist/Conflua.app 后关闭旧实例、原子替换 /Applications/Conflua.app（不可写时回退 ~/Applications/Conflua.app，可用 target=PATH 指定）并重启；加 fast=1 跳过 ZIP 归档仅做冒烟
make desktop-build sidecar=python   # 应急回退至 PyInstaller Python sidecar（等价于 CONFLUA_DESKTOP_SIDECAR=python）
make desktop-smoke
```

- 在 `macos-15-intel`（`amd64`）上构建需使用静态 OpenSSL 链接 `cryptography`（参考 `.github/workflows/build-desktop.yml` 中的 `build-macos-tauri` 步骤）。
- 调试时可通过独立 `HOME` 与 `CONFLUA_SERVER__PORT=0` 隔离数据目录，避免影响本机日常使用的 `~/.conflua/`。
