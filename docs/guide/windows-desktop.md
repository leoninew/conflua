# Windows 桌面使用与开发指南

下载和启动 Windows 桌面应用所需的环境见帮助站点：[桌面版入口](https://leoninew.github.io/conflua/reference/cli.html#desktop-entry)。

从源码构建发布包的步骤见[桌面发布指南](./releases.md)。

## 发行形态与目录布局

Windows x64 发布 **Tauri 2 单进程原生版**，同时提供**按用户安装 NSIS 安装包**与**免安装便携 ZIP**（便携 ZIP 更新器保持无后缀 `.zip` 优先、`-tauri.zip` 回退双匹配）：

| 维度 | 说明 |
| --- | --- |
| Release 资产（7 项必填） | `conflua-<ver>-windows-x64-setup.exe`（按用户安装 NSIS，免管理员权限）、`.sha256`、`.sig`、`latest.json`、`latest.json.sha256`；以及便携包 `conflua-<ver>-windows-x64.zip`、`.sha256` |
| 目录布局（安装版 / 便携 ZIP / 本地 `dist/conflua/`） | `conflua.exe`（Tauri 2 单进程主程序，内嵌 Rust 业务后端）、`conflua-cli.exe`（极薄 Rust CLI / stdio MCP 二进制）、`_internal/resources/`（前端、插件与静态资源，兼容存量桌面版原地升级校验）；NSIS 安装目录另含 `uninstall.exe` |
| 命令行 / MCP 入口 | `conflua-cli.exe` |
| 控制面与事件通道 | Tauri 2 原生 `#[tauri::command]`（22 条命令）+ 原生 Event 推送（零 `/local/desktop/*` HTTP/SSE、零随机 token 注入） |
| 应用内更新 | 安装版（目录含 `uninstall.exe` 且内置生产 minisign 公钥）自动运行 `updaterMode: "tauri"`，走 `tauri-plugin-updater` + `latest.json` 签名校验；便携 ZIP 版（目录无 `uninstall.exe`）自动运行 `updaterMode: "bridge"`，走内置 `desktop_update` 双匹配 Windows ZIP（优先无后缀 `.zip`、回退 `-tauri.zip`），经断点续传下载、`.sha256` 强制校验、包布局校验后，由外部 PowerShell 脚本等待主进程退出并原子备份替换（失败自动回滚） |

### 从旧版（`v0.228.0` / `v0.237.1`）升级与迁移说明

- `v0.239.2` 为最后一个保留 `-tauri` 后缀的过渡版；`v0.239.2` 及以上版本的 NSIS 安装版与便携 ZIP 均可自动升级至当前无后缀正式版；仍停留在 `v0.228.0` / `v0.237.1` 的旧版用户请先升级到 `v0.239.2`（或从 GitHub Releases 直接下载最新安装包）。
- 从便携 ZIP 迁入 NSIS 安装版后，旧便携目录原样保留（绝不自动删除）；新安装版首次启动时桌面控制面状态（`desktop_shell_get_state`）通过 `portableMigration` 返回旧目录路径供用户手动清理（调用 `desktop_shell_dismiss_portable_migration` 可消除提示）。
- 命令行入口为 `conflua-cli.exe`（托管 MCP 启动时自动重同步，手工 CLI 脚本直接调用 `conflua-cli.exe`）；`~/.conflua/` 数据目录完整保留。

## 源码结构

- `crates/conflua-desktop-runtime/` 与 `crates/conflua-desktop-host/`：无 GUI 的 Rust 嵌入式桌面后端装配层与桌面宿主领域服务（配置加载、滚动文件日志、端口回退、数据库迁移、智能体运行时、远程访问、托盘图标渲染、窗口状态、退出编排、桥接更新器与无头 `--smoke-embedded` 校验）。
- `crates/conflua-cli/`：极薄 Rust CLI / stdio MCP 二进制（无服务端依赖，保留客户端命令、57 工具 stdio MCP、离线 `migrate`、`worktree`、`codex`/`agy` 代理与 Claude `SessionStart` Hook）。
- `desktop/`：Tauri 2 单进程桌面应用工程（见 [desktop/README.md](../../desktop/README.md)），直接调用 `conflua-desktop-runtime` 启动内嵌后端。
- `web/src/services/shell/`：前端外壳适配层，统一平台判定（`shellKind()` 识别 `window.__confluaDesktopShell`，`apiVersion: 2`）、原生命令桥（`tauriAdapter.ts` 全部通过 Tauri `invoke` 调用）、原生事件桥（`desktopEvents.ts` 使用 `@tauri-apps/api/event`）与原生更新器封装（`tauriUpdater.ts`）；`web/dist` 为桌面、浏览器远程与 Android 三端共用的单一前端产物。

## 单进程运行架构与安全模型

1. **进程生命周期（零 sidecar / 零 Job Object）**：
   - `conflua.exe` 启动时由 `tauri_plugin_single_instance` 首位接管单实例激活，并在 Tauri 共享 Tokio 运行时内直接调用 `conflua_desktop_runtime::start_embedded_desktop` 拉起本地业务服务（Axum HTTP/WebSocket、数据库、智能体运行时、远程访问与桥接更新器）。
   - 因为业务后端与 GUI 运行在同一进程，无需拉起外部后端子进程、无需 stdout JSON Lines 协议，也不再需要 Windows Job Object；由运行时显式拉起的外部终端窗口或智能体 CLI 进程保持独立生命周期。
   - 正常退出或更新安装前，主进程通过 `EmbeddedDesktopHandle::shutdown_blocking` 依次完成 HTTP 排空、可选离线通知、远程访问/运行时/数据库连接池关闭，并清理 `runtime.json` 与 `desktop.lock`。
2. **原生控制面 IPC 与最小化权限**：
   - **零桌面 HTTP 控制面与零 token**：嵌入式后端不再挂载任何 `/local/desktop/*` HTTP/SSE 路由（直接返回 `404`），也不再生成或向页面注入 `desktopToken`。业务 API（`/api/*`）与远程访问控制面（`/local/remote-access/*`、`/local/remote-peers/*`、`/local/remote-proxy/*`）保持不变。
   - **同源冻结注入**：Tauri 初始化脚本仅在嵌入式后端精确同源下注入不可覆写的 `Object.freeze({ kind: "tauri", apiVersion: 2, updaterMode })`（挂于 `window.__confluaDesktopShell`）。
   - **最小化导航与动态 Capability**：`on_navigation`（及 `on_new_window`）仅放行实际绑定的精确 loopback origin，外部 `http/https` 链接交由系统浏览器打开，非 `http/https` 协议一律拒绝；静态 `capabilities/main.json` 保持 `local: false` 且 `permissions: []`，运行期由 `CapabilityBuilder` 仅向该精确 origin 授予 `dialog:allow-{open,message,confirm}`、`updater:allow-{check,download,install,download-and-install}`、`process:allow-restart`、`core:resources:allow-close`、`core:event:allow-{listen,unlisten}` 与 `build.rs` `AppManifest` 声明的 22 条应用命令权限。

## 本地开发、构建与排障

```bash
# 需 Rust 1.90+ MSVC 工具链
make desktop
make desktop-build                    # 构建单进程 dist/conflua 目录与极薄 conflua-cli.exe，归档 dist/conflua-<ver>-windows-x64.zip 与 .sha256
make desktop-build restart=1          # 停止 dist/conflua 进程、重建并重启（不执行应用目录复制，支持 fast=1/skip_web=1/detach=1/delay=N）
make desktop-bundle                   # 读取 .env.release / 环境变量；已配私钥出签名 5 件套，本地无私钥自动回退未签名 NSIS（严格模式设 CONFLUA_WINDOWS_REQUIRE_SIGNED=1）
make desktop-smoke                    # 校验目录与 PE 子系统，并执行 --smoke-embedded + CLI + stdio MCP 冒烟
```

- **排查启动失败**：优先查看 `~/.conflua/logs/conflua.log`（或原生错误弹窗中的日志路径）。端口被占用时可确认 `~/.conflua/.env` 中的 `CONFLUA_SERVER__PORT`；缺少 WebView2 Runtime 时按系统提示安装。
- **排查单实例冲突**：若已有 Conflua 实例在后台托盘运行，再次启动会激活现有实例并静默退出，可在系统托盘右键打开或退出。
- **排查旧便携版迁移提示**：从旧便携版升级至 NSIS 安装版后，旧便携目录仍保留在原路径；确认新安装版工作正常后可手动删除旧目录，并通过界面提示按钮消除首次启动提醒。
- **隔离调试**：测试或开发时避免污染真实数据目录，可临时设置独立的 `USERPROFILE` / `HOME` 环境变量与空闲 `CONFLUA_SERVER__PORT`。
