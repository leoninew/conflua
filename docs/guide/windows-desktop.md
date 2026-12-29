# Windows 桌面使用与开发指南

下载和启动 Windows 桌面应用所需的环境见帮助站点：[桌面版入口](https://leoninew.github.io/conflua/reference/cli.html#desktop-entry)。

从源码构建发布包的步骤见[桌面发布指南](./releases.md)。

## 发行形态与目录布局

Windows x64 发布 **Tauri 2** 正式版，同时提供**按用户安装 NSIS 安装包**与**免安装便携 ZIP**（GitHub Release 已停止发布 PyWebView，且已在完成 `v0.239.2` 过渡版发布后统一移除 `-tauri` 资产名后缀；便携 ZIP 更新器保持无后缀 `.zip` 优先、`-tauri.zip` 回退双匹配）：

| 维度 | 说明 |
| --- | --- |
| Release 资产（7 项必填） | `conflua-<ver>-windows-x64-setup.exe`（按用户安装 NSIS，免管理员权限）、`.sha256`、`.sig`、`latest.json`、`latest.json.sha256`；以及便携包 `conflua-<ver>-windows-x64.zip`、`.sha256` |
| 目录布局（安装版 / 便携 ZIP / 本地 `dist/conflua/`） | `conflua.exe`（Tauri Rust 外壳）、`conflua-cli.exe`（默认 Rust 后端 sidecar/CLI）、`_internal/resources/`（前端与静态资源，兼容存量 Python 更新器布局校验）；NSIS 安装目录另含 `uninstall.exe` |
| 命令行 / MCP 入口 | `conflua-cli.exe` |
| 外壳与桥接方式 | Rust Tauri 2 外壳 + `/local/desktop/*` HTTP/SSE + Tauri IPC |
| 应用内更新 | 安装版（目录含 `uninstall.exe` 且内置生产 minisign 公钥）自动运行 `updaterMode: "tauri"`，走 `tauri-plugin-updater` + `latest.json` 签名校验，sidecar 零 GitHub 外联；便携 ZIP 版（目录无 `uninstall.exe`）自动运行 `updaterMode: "bridge"`，走后端 `desktop_update` 双匹配 Windows ZIP（优先无后缀 `.zip`、回退 `-tauri.zip`），经断点续传下载、`.sha256` 强制校验、Tauri 目录布局校验后，由外部 PowerShell 脚本等待外壳与 sidecar 双 PID 退出并原子备份替换（失败自动回滚） |

### 从旧版（`v0.228.0` / `v0.237.1`）升级与迁移说明

- `v0.239.2` 为最后一个保留 `-tauri` 后缀的过渡版；`v0.239.2` 及以上版本的 NSIS 安装版与便携 ZIP 均可自动升级至当前无后缀正式版；仍停留在 `v0.228.0` / `v0.237.1` 的旧版用户请先升级到 `v0.239.2`（或从 GitHub Releases 直接下载最新安装包）。
- 从便携 ZIP 迁入 NSIS 安装版后，旧便携目录原样保留（绝不自动删除）；新安装版首次启动时 `GET /local/desktop/shell` 会通过 `portableMigration` 返回旧目录路径供用户手动清理（`DELETE /local/desktop/shell/portable-migration` 可消除提示）。
- 命令行入口由旧版 `conflua.com` 变为 `conflua-cli.exe`（托管 MCP 启动时自动重同步，手工 CLI 脚本需同步调整）；`~/.conflua/` 数据目录完整保留。

## 源码结构

- `src/conflua/bootstrap/desktop/host/`：桌面宿主层（本地服务生命周期、单实例锁、窗口状态、系统菜单动作、本地化消息、启动参数、退出编排、托盘协议、应用更新、`/local/desktop/*` 路由与安全校验、SSE 事件总线与 `sidecar.py` 无窗口宿主入口），禁止导入 `webview`、`clr`、`System`、`AppKit` 或已退役的 `pywebview` 子包。其中 `host/update/` 维护 Windows 便携 ZIP 与 macOS `Conflua.app` 原地替换（均支持无后缀优先、`-tauri` 回退双匹配），并保留 Windows `portable-migration.json` 读取与消除接口（`read_portable_migration_marker`、`dismiss_portable_migration_marker`、`detect_current_install_dir`）。
- `desktop/`：Tauri 2 Rust 桌面外壳工程（`Cargo.toml` 声明 `rust-version = "1.90"`、`Cargo.lock`、`build.rs`、`tauri.conf.json`、`capabilities/main.json`、`src/`，详见 [desktop/README.md](../../desktop/README.md)）。
- `web/src/services/shell/`：前端外壳适配层，统一平台判定（`shellKind()` 仅识别 `window.__confluaDesktopShell`）、桥接访问（`desktopBridge.ts` 返回 `tauriAdapter.ts`）、SSE 事件桥（`desktopEvents.ts`）与原生更新器封装（`tauriUpdater.ts`）；`web/dist` 为桌面、浏览器远程与 Android 三端共用的单一前端产物。
- `packaging/tauri/`：保留的 Python sidecar PyInstaller 回退配置（`backend.spec`，仅在 `sidecar=python` / `CONFLUA_DESKTOP_SIDECAR=python` 应急回退时使用，保留 `webview` / `clr` / `pythonnet` 等防回归排除项）。

## Tauri 2 架构与 sidecar 握手协议

1. **进程启动与生命周期**：
   - 打包版外壳 `conflua.exe` 以 `CREATE_NO_WINDOW` 启动同目录 `conflua-cli.exe desktop-host --shell tauri --parent-pid <shell_pid> [--updater-mode bridge|tauri]`（开发模式可通过 `CONFLUA_DESKTOP_HOST_CMD` 覆盖为 `uv run --locked --no-sync conflua desktop-host`，外壳会自动从子进程环境剥离外壳专用环境变量）。NSIS 安装版在 `desktop/tauri.conf.json` 已内置非空 `plugins.updater.pubkey` 且存在 `uninstall.exe` 时自动传入 `--updater-mode tauri`，sidecar 不启动内置 `desktop_update`，`/local/desktop/update/*` 返回 `status: "idle"`、`managedByShell: true`、`canApplyInPlace: false` 且不发起 GitHub 请求；本地开发态或目录版默认走 `--updater-mode bridge`。
   - 外壳将直接拉起的 sidecar 放入 Windows Job Object，同时设置 `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK`：外壳崩溃或被任务管理器强杀时系统即时回收 `conflua-cli.exe`；而由 sidecar 拉起的外部终端窗口与智能体子进程自动脱离 Job，不会被外壳退出误杀。
   - sidecar 同时运行 1 秒 `--parent-pid` 看门狗，并监听 stdin EOF 及 `POST /local/desktop/shutdown` 执行幂等优雅关闭。
2. **stdout JSON Lines 协议**：
   - `ready`：携带 `url`、`activationToken`、`desktopToken`、`userRoot`、`webviewDataDir`、`backgroundColor`、`window`（几何与最大化）、`closeBehavior`、`language`、`windowRevealTimeoutSeconds`、`messages`。
   - `error`：携带 `code`、已本地化 `message`、`logPath`，外壳弹出原生错误框后退出。
   - `activate`：已有实例收到其他进程的 `POST /local/desktop/activate` 唤起请求，外壳将主窗口取消最小化/显现并置前。
   - `stopped`：sidecar 优雅退出前输出（含更新安装主动触发退出时），外壳同步收尾退出。
   - **退出码**：`0` 正常退出；`3` 命中单实例锁且已请求已有实例唤起（外壳静默退出码 `0`）；其他非零表示启动失败。

## 安全模型与令牌机制

- **每次运行随机令牌**：sidecar 启动时生成随机 `desktopToken`，仅通过 stdout `ready` 事件交给外壳，**不写入 `runtime.json`，不落盘，不打印日志**。
- **同源冻结注入**：Tauri 初始化脚本仅在 `window.location.origin === ready.url` 时向页面注入不可覆写的 `Object.freeze({ kind: "tauri", apiVersion: 1, token, updaterMode })`（挂于 `window.__confluaDesktopShell`）。
- **后端 `/local/desktop/*` 守卫**：仅在桌面宿主模式挂载（普通 `conflua serve` 不暴露），全部路由（含 `GET /local/desktop/events` SSE）均校验 loopback 客户端、全部 `Origin` 头为 loopback、拒绝 `conflua_remote`（`lan_gate` 同步拦截 `/local/*`）以及常量时间比对请求头 `X-Conflua-Desktop-Token`；SSE 明确拒绝查询参数携带令牌，前端使用 `fetch` + `ReadableStream` 携带请求头订阅。
- **最小化导航与 IPC 权限**：`on_navigation`（及新窗拦截 `on_new_window`）仅放行 `ready.url` 精确同源，其他 `http/https` 链接交由系统浏览器打开，非 `http/https` 协议一律拒绝；静态 `capabilities/main.json` 保持 `local: false` 且 `permissions` 为空（不含通配端口 `:*` 或 `remote.urls`），运行期由 `CapabilityBuilder` 动态注册 `main-dynamic-loopback` 仅绑定 sidecar 实际监听的精确 loopback origin（`http://<host>:<port>/**`），不授予宽泛 `core:default`（仅保留 `core:resources:allow-close` 供 updater 资源释放），按最小集授予 `dialog:allow-{open,message,confirm}`、`updater:allow-{check,download,install,download-and-install}`、`process:allow-restart` 与 `build.rs` `AppManifest` 声明的 6 个应用命令（`exit_app`、`cancel_exit`、`shell_set_unread`、`shell_sync_language`、`shell_info`、`prepare_update_install`）。

## 本地开发、构建与排障

```bash
# 需 Rust 1.90+ MSVC 工具链
make desktop
make desktop-build                    # 默认构建 Rust sidecar 版 dist/conflua 目录，归档 dist/conflua-<ver>-windows-x64.zip 与 .sha256
make desktop-build restart=1          # 停止 dist/conflua 进程、重建并重启（不执行应用目录复制，支持 fast=1/skip_web=1/detach=1/delay=N）
make desktop-build sidecar=python     # 应急回退至 PyInstaller Python sidecar（等价于 CONFLUA_DESKTOP_SIDECAR=python）
make desktop-bundle                   # 读取 .env.release / 环境变量；已配私钥出签名 5 件套，本地无私钥自动回退未签名 NSIS（严格模式设 CONFLUA_WINDOWS_REQUIRE_SIGNED=1）
make desktop-smoke
```

- **排查启动失败**：优先查看 `~/.conflua/logs/conflua.log`（或原生错误弹窗中的日志路径）。端口被占用时可确认 `~/.conflua/.env` 中的 `CONFLUA_SERVER__PORT`；缺少 WebView2 Runtime 时按系统提示安装。
- **排查单实例冲突**：若已有 Conflua 实例在后台托盘运行，再次启动会激活现有实例并静默退出，可在系统托盘右键打开或退出。
- **排查旧便携版迁移提示**：从 `v0.228.0` / `v0.237.1` 便携版升级至 NSIS 安装版后，旧便携目录仍保留在原路径；确认新安装版工作正常后可手动删除旧目录，并通过 `DELETE /local/desktop/shell/portable-migration`（或界面提示按钮）消除首次启动提醒。
- **隔离调试**：测试或开发时避免污染真实数据目录，可临时设置独立的 `USERPROFILE` / `HOME` 环境变量与空闲 `CONFLUA_SERVER__PORT`。
