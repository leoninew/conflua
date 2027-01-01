# Conflua Desktop (Tauri 2)

本目录存放 **Tauri 2 单进程桌面应用**（支持 Windows x64 与 macOS amd64/arm64），与 `crates/`、`mobile/`、`web/`、`gate/` 并列。桌面应用通过 `crates/conflua-desktop-runtime` 将 Rust 业务后端（Axum HTTP/WebSocket、SQLite/PostgreSQL、智能体运行时、远程访问、托盘与更新器）直接嵌入 Tauri 2 主进程，不再拉起独立后端 sidecar；包内同行的 `conflua-cli` 为极薄客户端与 stdio MCP 二进制。

## 目录结构

```text
desktop/
  Cargo.toml                # 继承根 Cargo.toml [workspace.package].version，依赖 conflua-desktop-runtime / conflua-desktop-host
  build.rs                  # 通过 AppManifest::commands 生成 22 条应用命令的最小化权限表
  tauri.conf.json           # Tauri 2 基础配置与生产 minisign updater 公钥/端点
  capabilities/main.json    # 静态零权限占位（local: false, permissions: []）
  icons/                    # 从仓库根目录 assets/ 复制，不修改 assets/
  src/
    main.rs                 # 启动入口（含 --smoke-embedded 无头冒烟）、Tauri 窗口、事件连线、退出编排
    capabilities.rs         # 运行时按实际绑定 loopback origin 构造动态 Capability（无通配端口与 core:default）
    close_flow.rs           # 关闭与退出决策状态机（含原生事件确认与超时兜底）
    commands.rs             # 22 条 Tauri 原生控制面 IPC 命令（阻塞操作统一走 spawn_blocking）
    geometry/               # 窗口几何子模块（mod.rs / bounds.rs / debouncer.rs）
    messages.rs             # 本地化文案与 63 字符托盘提示截断
    native_dialog.rs        # 原生错误框 / 退出确认兜底（Windows MessageBoxW + macOS osascript）
    navigation.rs           # 嵌入式服务同源导航白名单
    shell_scripts.rs        # 同源初始化脚本（注入 window.__confluaDesktopShell，apiVersion: 2，零 token）
    startup.rs              # 剥离宿主终端隔离环境变量、安装目录工作目录解绑
    tray.rs                 # 系统托盘、进程内 PNG 未读图标渲染、语言同步与 macOS 原生应用菜单（MacosAppMenu）
    updater.rs              # updaterMode 判定（tauri/bridge）与 prepare_update_install 安装前收尾编排
    window_ops.rs           # 背景色解析、隐藏启动显现、Win32 置前激活
```

## 前端契约与原生控制面 IPC

- **同源冻结注入**：初始化脚本仅在嵌入式后端精确同源下注入不可覆写的 `window.__confluaDesktopShell = { kind: "tauri", apiVersion: 2, updaterMode }`（`updaterMode` 为 `"tauri"` 或 `"bridge"`，不再生成或注入 `desktopToken`）。
- **22 条原生 IPC 命令**：
  - 壳层与退出：`exit_app`、`cancel_exit`、`shell_set_unread`、`shell_sync_language`、`shell_info`、`prepare_update_install`、`desktop_exit_close_sessions`、`desktop_exit_notify_offline`、`desktop_exit_ack`；
  - 桌面状态与迁移：`desktop_shell_get_state`、`desktop_shell_set_close_behavior`、`desktop_shell_dismiss_portable_migration`；
  - 应用更新：`desktop_update_get_state`、`desktop_update_check`、`desktop_update_download`、`desktop_update_cancel`、`desktop_update_install`、`desktop_update_open_download`；
  - 工作区操作：`desktop_open_workspace_explorer`、`desktop_open_workspace_terminal`、`desktop_open_workspace_editor`、`desktop_resolve_initial_directory`。
- **原生事件推送（零 SSE / 零 `window.eval`）**：
  - 后端更新状态、远程访问状态变更与退出确认请求分别通过 Tauri 原生事件 `conflua-app-update-state`、`conflua-remote-access-updated`、`conflua-request-desktop-exit` 推送至前端 `@tauri-apps/api/event` 监听器；
  - 有活跃会话或处于询问模式关闭时触发 `conflua-request-desktop-exit`，前端应答 `desktop_exit_ack`；页面未就绪或短超时未应答时自动回退原生确认框。
- **权限最小化**：静态 `capabilities/main.json` 保持 `local: false`、`permissions: []`；主进程绑定精确 loopback 端口后，通过 `Manager::add_capability` + `CapabilityBuilder` 仅向该精确 origin（`http://127.0.0.1:<port>/**`）授予 `dialog:allow-{open,message,confirm}`、`updater:allow-{check,download,install,download-and-install}`、`process:allow-restart`、`core:resources:allow-close`、`core:event:allow-{listen,unlisten}` 及 `build.rs` 自动生成的 22 条 `allow-*` 命令权限。

## 开发与验证

工作区统一使用根目录 `Cargo.lock` 锁定依赖（Rust 1.90+，`tauri ~2.12.7`、`tauri-build ~2.7.6`、`tauri-plugin-dialog ~2.8.4`、`tauri-plugin-opener ~2.7.3`、`tauri-plugin-process ~2.4.0`、`tauri-plugin-single-instance ~2.5.5`、`tauri-plugin-updater ~2.14.1`）。

通过仓库根目录 `Makefile` 运行统一桌面入口（本地打包产物位于 `dist/conflua/` 或 `dist/Conflua.app`）：

```bash
# 开发、构建、打包、冒烟与重启（仓库根目录）
make desktop                        # 构建前端并启动单进程 Tauri 2 桌面应用
make desktop-build                  # 构建单进程桌面包与极薄 conflua-cli：Windows dist/conflua/ + windows-x64.zip；macOS dist/Conflua.app + macos-{arm64,amd64}.zip
make desktop-build restart=1        # 构建后关闭运行中的 Conflua 并重启（macOS 自动原子替换至 /Applications/Conflua.app，支持 fast=1/skip_web=1/detach=1/target=PATH；Windows 就地重建 dist/conflua 并重启）
make desktop-bundle                 # Windows NSIS 安装包（读取 .env.release / env：有私钥签 5 件套，本地无私钥自动回退未签名 NSIS）
make desktop-smoke                  # 校验产物并执行单进程 --smoke-embedded + 极薄 CLI + stdio MCP 冒烟

# Rust 质量检查与单元测试（仓库根目录）
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p conflua-desktop -p conflua-desktop-runtime --locked
cargo build --manifest-path desktop/Cargo.toml --locked
```

可选环境变量：

- `CONFLUA_TAURI_UPDATER_MODE`：覆盖 `updaterMode`（`tauri` / `bridge`，用于开发和测试；默认在存在非空 `plugins.updater.pubkey` 且存在 NSIS `uninstall.exe` 时为 `tauri`，否则为 `bridge`）。
- `CONFLUA_SERVER__PORT` / `CONFLUA_DESKTOP__PORT_FALLBACK_SPAN`：覆盖嵌入式本地服务首选端口（默认 `9081`）及冲突时的回退探测跨度（默认 `20`）。

### 无头嵌入式冒烟（`--smoke-embedded`）

桌面主二进制内置隐藏参数 `--smoke-embedded`（位于 `main.rs` 顶部，早于 GUI 窗口构造与 `tauri_plugin_single_instance` 注册），供 `make desktop-smoke` 与 CI 在隔离 `HOME` / `USERPROFILE` 下无头验证单进程启动链路：

- 启动 `conflua-desktop-runtime` 嵌入式后端（`port=0`），实证检查 `GET /healthz == 200`、`GET /static/ == 200`、`GET /local/desktop/shell == 404`、托盘 PNG 渲染与包内 `conflua-cli` 路径解析；
- 输出单行 JSON（`status`、`version`、`url`、`cliExecutable`、`readyMs`、`rssMib`），优雅停服并确认 `runtime.json` 清理、`desktop-exited` 落盘与 `logs/conflua.log` 写入后退出 `0`。

## macOS 布局与平台行为

- **升级兼容包布局**：macOS `.app` 将单进程主二进制放入 `Conflua.app/Contents/MacOS/conflua`，同时将极薄 `conflua-cli` 与前端/插件静态资源 `_internal/resources/` 保留在 `Conflua.app/Contents/Resources/backend/`，确保与存量桌面端原地升级归档校验 100% 兼容。
- **Dock 唤起**：`main.rs` 监听 `#[cfg(target_os = "macos")] RunEvent::Reopen`，点击 Dock 图标时还原并置前主窗口。
- **菜单栏托盘与原生菜单**：`conflua-desktop-host` 在进程内直接渲染彩色 `conflua.png` 与橙色未读红点，因此 `tray.rs` 显式设置 `icon_as_template(false)` 避免 AppKit 抹平颜色；`main.rs` / `tray.rs` 同步挂载并本地化 macOS 应用菜单栏（`MacosAppMenu`）。
- **原生对话框兜底**：`native_dialog.rs` 在 macOS 上通过参数化调用 `/usr/bin/osascript`（`display alert`）展示错误与退出确认框，避免命令注入。
- **进程生命周期**：业务后端运行在主进程同一 Tokio 运行时内，无需外部 sidecar 进程管理或父进程看门狗；正常退出通过 `EmbeddedDesktopHandle::shutdown_blocking` 依次完成 HTTP 排空、可选离线通知、远程访问/运行时/数据库连接池关闭以及 `runtime.json` 与 `desktop.lock` 清理。
- **基础配置与外部签名**：`tauri.conf.json` 声明 `bundle.macOS.minimumSystemVersion: "11.0"`、`bundle.targets: ["nsis"]`（`installMode: "currentUser"`）以及生产 minisign `plugins.updater.pubkey` / `endpoints`；`desktop/icons/conflua-macos.png` 自 `assets/` 复制供 macOS 打包复用；静态配置不写 `bundle.resources` 以保持本地 `cargo build` 与双端打包脚本无冲突。macOS 代码签名（固定 `.p12` 临时钥匙串或规范 `ad-hoc`）由 `scripts/desktop_build.py` 在组装 `dist/Conflua.app` 时外部执行，详见 [`docs/guide/macos-signing-release.md`](../docs/guide/macos-signing-release.md)；Apple Developer ID 公证与 DMG 尚未启用。
