# macOS 桌面使用与开发指南

下载和启动 macOS 桌面应用所需的环境见帮助站点：[桌面版入口](https://leoninew.github.io/conflua/reference/cli.html#desktop-entry)。

从源码构建发布包的步骤见[桌面发布指南](./releases.md)。

## 发行形态与目录布局

macOS（`amd64` / `arm64`）发布 **Tauri 2 单进程原生版**（Rust 业务后端直接嵌入主进程，包内另附极薄 `conflua-cli` 供终端命令与 Agent stdio MCP 调用）：

| 维度 | 说明 |
| --- | --- |
| Release 资产（4 项必填） | `conflua-<ver>-macos-amd64.zip` + `.sha256`、`conflua-<ver>-macos-arm64.zip` + `.sha256`（按架构原生构建，非 universal2） |
| 本地构建输出 | `dist/Conflua.app` |
| `.app` 目录布局 | `Contents/MacOS/conflua`（Tauri 2 单进程主程序，内嵌 Rust 业务后端）、`Contents/Resources/backend/conflua-cli`（极薄 Rust CLI / stdio MCP 二进制）+ `_internal/resources/`（前端、插件与静态资源，兼容存量桌面版原地升级校验）、`Contents/Resources/conflua-macos.icns`、`Contents/Info.plist` |
| 命令行 / MCP 入口 | `Conflua.app/Contents/Resources/backend/conflua-cli` |
| 控制面与事件通道 | Tauri 2 原生 `#[tauri::command]`（22 条命令）+ 原生 Event 推送（零 `/local/desktop/*` HTTP/SSE、零随机 token 注入） |
| 托盘、菜单与窗口行为 | 菜单栏托盘（进程内渲染彩色图标与橙色未读红点，`icon_as_template(false)`）+ macOS 原生应用菜单栏（`MacosAppMenu`）+ `RunEvent::Reopen` Dock 点击置前主窗口 |
| 应用内更新 | `desktop_update` 双匹配 `conflua-<ver>-macos-{amd64,arm64}.zip`（优先）与 `conflua-<ver>-macos-{amd64,arm64}-tauri.zip`（回退）及对应 `.sha256`，自动识别外层 `Conflua.app` 并原地替换 |
| 分发与签名状态 | 随 GitHub Draft Release 发布，GitHub CI 强制使用固定自签 `.p12` 临时钥匙串签名不回退；仅本地未配置证书且非严格模式时回退规范 `ad-hoc`，详见 [macos-signing-release.md](./macos-signing-release.md)；尚未接入 Apple Developer ID 公证与 DMG |

## 源码结构

- `crates/conflua-desktop-runtime/` 与 `crates/conflua-desktop-host/`：无 GUI 的 Rust 嵌入式桌面后端装配层与桌面宿主领域服务（配置加载、滚动文件日志、端口回退、数据库迁移、智能体运行时、远程访问、托盘图标渲染、窗口状态、退出编排、桥接更新器与无头 `--smoke-embedded` 校验）。
- `crates/conflua-cli/`：极薄 Rust CLI / stdio MCP 二进制（无 `axum` / `conflua-http` 等服务端依赖，保留客户端命令、57 工具 stdio MCP、离线 `migrate`、`worktree`、`codex`/`agy` 代理与 Claude `SessionStart` Hook）。
- `desktop/`：Tauri 2 单进程桌面应用工程（见 [desktop/README.md](../../desktop/README.md)），直接调用 `conflua-desktop-runtime` 启动内嵌后端，经原生 IPC 与事件驱动界面。
- `web/src/services/shell/`：前端外壳适配层，统一平台判定（`shellKind()` 识别 `window.__confluaDesktopShell`，`apiVersion: 2`）、桌面控制面命令桥（`tauriAdapter.ts` 全部经 Tauri `invoke` 调用）与原生事件监听桥（`desktopEvents.ts` 使用 `@tauri-apps/api/event`）。

## `.app` 组装、运行特性与签名说明

- **`.app` 组装结构**：`make desktop-build` 先构建前端、`cargo build --release -p conflua-cli`（极薄 CLI）与 `cargo build --release --manifest-path desktop/Cargo.toml`（单进程桌面主程序），再组装 `dist/Conflua.app`（`Contents/MacOS/conflua`、`Contents/Resources/backend/{conflua-cli,_internal/resources}`、`Contents/Resources/conflua-macos.icns`、`Contents/Info.plist`），保留 `_internal/resources/` 目录以兼容存量桌面版的原地升级布局校验。构建校验对 **`Contents/MacOS/conflua` 与 `Contents/Resources/backend/conflua-cli` 双二进制**同步执行 `/usr/bin/lipo -archs` 架构核验与零外部动态 OpenSSL 链接检查，由内而外执行代码签名与严格校验，最后用 `ditto` 打包为版本化 `.zip` 与 `.sha256`。
- **单进程生命周期**：业务后端直接运行在主进程 Tokio 运行时内，无需子进程看门狗或跨进程握手协议；应用退出时主进程通过 `EmbeddedDesktopHandle::shutdown_blocking` 依次排空本地 HTTP、关闭远程访问与运行时连接池并清理 `runtime.json` 与 `desktop.lock`。
- **从旧版（`v0.228.0` / `v0.237.1`）跨壳升级**：
  - `v0.239.2` 为最后一个保留 `-tauri.zip` 后缀的过渡版，已升级至 `v0.239.2` 的 macOS 客户端会通过双匹配自动升级至当前无后缀 `.zip`；仍停留在 `v0.228.0` / `v0.237.1` 的旧版请先升级到 `v0.239.2` 或手动下载最新 `.zip` 覆盖 `Conflua.app`。
  - `~/.conflua/` 核心数据（项目、频道、消息、任务、设备身份与偏好设置）完整保留；因 WKWebView 使用独立存储容器，浏览器 `localStorage` 内的轻量前端态（界面缩放、消息提醒开关、未发草稿）会重置一次。
  - 命令行 / MCP 可执行路径保持在 `Conflua.app/Contents/Resources/backend/conflua-cli`（主进程启动运行时自动解析指向该路径）。
- **`desktop_update` 原地替换**：在 macOS 上自动识别外层 `Conflua.app`（同步保留 App Translocation 与目录可写性检测），下载校验后整包替换 `Conflua.app` 并重新拉起。
- **代码签名与 Gatekeeper 提示**：使用 [macOS 签名与发布指南](./macos-signing-release.md) 中的固定自签 `.p12` 临时钥匙串签名链（GitHub CI 强制要求 `.p12` 不回退；本地未配置证书且非严格模式时回退规范 `ad-hoc`，显式 `--identifier io.github.leoninew.conflua`）。已导入并信任公钥 `.cer` 的自用 Mac 可在更新后延续 TCC 授权；尚未经 Apple Developer ID 公证，陌生电脑首次下载触发 Gatekeeper 拦截时需右键打开或在「系统设置 → 隐私与安全性 → 仍要打开」放行。

## 本地开发与构建

```bash
# 需 Rust 1.90+ 工具链，在原生 x86_64 或 arm64 环境下运行
make desktop
make desktop-build                  # 构建单进程 dist/Conflua.app 与极薄 conflua-cli 并归档 ZIP
make desktop-build restart=1        # 构建并校验 dist/Conflua.app 后关闭旧实例、原子替换 /Applications/Conflua.app（不可写时回退 ~/Applications/Conflua.app，可用 target=PATH 指定）并重启；加 fast=1 跳过 ZIP 归档仅做冒烟
make desktop-smoke                  # 校验签名/架构/零 OpenSSL，并执行 --smoke-embedded + CLI + stdio MCP 冒烟
```

- 在 `macos-15-intel`（`amd64`）上构建时，若运行含 `cryptography` 的契约/打包脚本，需配置静态 OpenSSL（参考 `.github/workflows/build-desktop.yml` 中的 `build-macos-tauri` 步骤）。
- 调试时可通过独立 `HOME` 与 `CONFLUA_SERVER__PORT=0` 隔离数据目录，避免影响本机日常使用的 `~/.conflua/`。
