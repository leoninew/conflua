# Plan / 计划：tauri-embedded-backend-single-process

最后修改时间: 2027-01-01 01:40:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：[20270101-tauri-embedded-backend-single-process.md](../intent/20270101-tauri-embedded-backend-single-process.md)（`Accepted`）
- 所属频道与任务：`0SPX3FT540FPG` / `T4`（`0SPX3V9RW0DF1`）
- 验收标准映射：`A01`–`A04`、`D01`–`D04`
- 工作目录与基线：`conflua-rust-phase2` worktree 根目录（分支 `conflua/rust-phase2`，基线 `cfef7fdc`）

## Technical decisions / 技术设计与决策

1. **新增薄装配 crate `crates/conflua-desktop-runtime`（`D01`）**：
   - 将 `"crates/conflua-desktop-runtime"` 加入根 `Cargo.toml` `[workspace].members` 与 `[workspace.dependencies]`，同步加入 `scripts/version_calc.py` 的 `WORKSPACE_PACKAGE_NAMES` 保持版本同步；
   - 该 crate 为纯无 GUI 装配层（零 Tauri/WebView 依赖，不影响 `Dockerfile` / `Dockerfile.cn` 编译 `conflua-server`），整合 `conflua-domain`、`conflua-storage`、`conflua-workspace`、`conflua-desktop-host`、`conflua-remote`、`conflua-http`、`axum`、`dotenvy`、`futures-util`、`serde_json`、`tokio`、`tracing`、`tracing-subscriber`、`rustls`；
   - 复用并抽出 `crates/conflua-cli/src/desktop_host.rs` 中的桌面服务引导、文件日志初始化（滚动写入 `~/.conflua/logs/conflua.log`）、`StorageWorkspaceDirectoryResolver`、`LiveExitSessionPort`、bridge `DesktopUpdateManager` 构建、端口回退（默认 `9081` + `CONFLUA_DESKTOP__PORT_FALLBACK_SPAN`）、SQLite/PG 初始化与迁移、`DesktopInstanceLock` 与 `runtime.json` 维护；
   - 打包态静态资源与托盘图标查找同时兼容两种布局：
     - Windows 布局：`<exe_dir>/_internal/resources/{web/dist,assets}`；
     - macOS 单进程 `.app` 布局：`<exe_dir>/../Resources/backend/_internal/resources/{web/dist,assets}`；
     - 开发态回退：`<path_root>/web/dist`；
   - 同步增强 `crates/conflua-runtimes/src/plugin_sync.rs::resolve_bundled_resources_root`，使其在 macOS 单进程主二进制（`Contents/MacOS/conflua`）下同样能解析 `../Resources/backend/_internal/resources` 内置插件与 marketplace；
   - 对外暴露清晰进程内 API：
     - `DesktopRuntimeOptions`（`updater_mode`、`cli_port`、`current_exe`、`tray_available`、`on_activate`、`on_update_exit`）；
     - `DesktopLaunchInfo`（`url`、`app_url()`、`desktop_token`、`activation_token`、`user_root`、`webview_data_dir`、`background_color`、`window`、`close_behavior`、`language`、`reveal_timeout_seconds`、`messages`、`service: Arc<DesktopHostService>`）；
     - `EmbeddedDesktopHandle`（提供 `launch_info()`、`service()`、`request_shutdown(notify_offline: bool)` 与 `shutdown_blocking(notify_offline: bool, timeout: Duration)`，确保优雅关闭 `axum`、`RemoteAccessHandle`、`RuntimeBackgroundHandle`、`DesktopUpdateManager`、数据库连接池、清理 `runtime.json`、写 `desktop-exited` 并释放 `DesktopInstanceLock`）；
     - `start_embedded_desktop(options, runtime_handle) -> Result<EmbeddedDesktopHandle, DesktopLaunchError>`（含 `AlreadyRunning` 与 `Failed { code, message, log_path }`）；幂等安装 `rustls::crypto::ring::default_provider()`；bridge 更新器传入 `parent_pid = Some(std::process::id())` 并在 `exit_trigger` 触发 `on_update_exit` 优雅退壳。
2. **`desktop/` 单进程直嵌与彻底拆除 D02 / `ureq` / Job Object（`A01` / `A02` / `D02`–`D04`）**：
   - `desktop/Cargo.toml` 直接依赖 `conflua-desktop-runtime` 与 `conflua-desktop-host`（workspace 依赖），移除 `ureq`，精简 `windows-sys` 移除不再需要的 `Win32_System_JobObjects` 与 `Win32_Security`；
   - 彻底删除 `desktop/src/sidecar.rs`、`desktop/src/protocol.rs`、`desktop/src/backend.rs`、`desktop/src/job_object.rs`；
   - 将原 `protocol.rs` 与 `sidecar.rs` 中仍被壳层需要的纯辅助函数迁至独立小模块（如 `desktop/src/shell_scripts.rs` 承载 `CloseBehavior`、`build_init_script`、`build_exit_request_script`，`desktop/src/startup.rs` 承载 `detach_cwd_from_install_dir` 与 Orca 宿主终端环境隔离辅助并保留对应单测）；
   - `desktop/src/main.rs`：
     - 启动早期执行 `detach_cwd_from_install_dir` 与宿主 Orca 环境变量剥离（避免当前进程及子进程树继承 `ORCA_*` / Orca 下 `TERM_PROGRAM*`）；
     - 保持 `tauri_plugin_single_instance::init(|app, _args, _cwd| activate_main_window(app))` 最先注册（`D02`）；
     - 在 `.setup(...)` 中复用 `tauri::async_runtime::handle().inner().clone()` 调用 `start_embedded_desktop(...)`；若返回 `AlreadyRunning` 则直接 `std::process::exit(0)`，若返回 `Failed` 则弹出原生错误框并退出 `1`；
     - `AppState` 直接持有 `Arc<DesktopHostService>` 与 `Arc<Mutex<Option<EmbeddedDesktopHandle>>>`，通过 `app.manage(state)` 注入命令上下文并用 `Arc<OnceLock<AppState>>` 供 `app.run(...)` 回调使用；
     - `tray::spawn_tray_icon_refresh` 直接进程内调用 `service.render_tray_icon(false/true)`（零 HTTP）；
     - `GeometryTracker` 回调直接进程内调用 `service.update_window_geometry(...)`（零 HTTP）；
     - `handle_close_request` 直接进程内读取 `service.get_shell_info().close_behavior` 与 `service.get_active_exit_sessions().count`（零 HTTP）；
     - `perform_exit` 与 `prepare_update_install_sync` 直接调用 `embedded.shutdown_blocking(notify_offline, Duration::from_secs(8))`（零 HTTP、零子进程 kill）；
     - 暂留面向 WebView 的 `/local/desktop/*` 路由挂载与 `window.__confluaDesktopShell` 注入，保持 **`web/` 零改动**（`D04`，待 Flow 2.2 统一拆除）。
3. **开发入口与向后兼容（本阶段不删 `conflua-cli desktop-host`）**：
   - `Makefile` 的 `make desktop` 简化为构建 `web` 后直接运行 `cargo run --manifest-path desktop/Cargo.toml --locked`（不再预编译 `conflua-cli` 或注入 `CONFLUA_DESKTOP_HOST_CMD`）；
   - `crates/conflua-cli/src/desktop_host.rs` 本阶段继续保留（或复用 `conflua-desktop-runtime` 内部组件）以确保现有 `tests/contract/test_desktop_host_d02.py` 与 `scripts/desktop_build.py --smoke` 暂不断链（留待 Flow 2.3 随极薄 CLI 拆离一起收口）。

## Implementation steps / 实施步骤

1. 创建 `crates/conflua-desktop-runtime`（配置、文件日志、端口回退、DB/运行时/远程访问/桌面宿主装配、优雅停服与双布局打包资源定位），加入 workspace 与 `scripts/version_calc.py`，同步 `plugin_sync.rs` macOS 单进程资源路径探测并补全 Rust 单测；
2. 改造 `desktop/`（`Cargo.toml`、`main.rs`、`tray.rs`、`commands.rs`、`close_flow.rs`、`updater.rs`、`shell_scripts.rs`、`startup.rs`）直嵌 `conflua-desktop-runtime` 并进程内直调 `DesktopHostService`，删除 `sidecar.rs`/`protocol.rs`/`backend.rs`/`job_object.rs` 与 `ureq`，更新 `Makefile` `make desktop` 并补全壳层单测；
3. 运行全仓门禁、单测与单进程无头/嵌入式生命周期集成测试，确认 `web/` 零改动、主仓洁净、`tests/contract` 不回归。

## Checks and review / 检查与审查记录

- 必跑质量门禁（全部在 `conflua-rust-phase2` worktree 根目录执行）：
  - `make check`
  - `make test`
  - `cargo test -p conflua-desktop-runtime -p conflua-desktop -p conflua-runtimes --locked`
  - `cargo check --workspace --all-targets --locked`
  - `uv run --locked --no-sync python scripts/desktop_build.py --check-version`
  - 核查 `desktop/src/{sidecar,protocol,backend,job_object}.rs` 已删除、`desktop/Cargo.toml` 零 `ureq`、`git status --short web/` 为空
  - 核查 `Dockerfile` / `Dockerfile.cn` 构建上下文仍兼容新 workspace 成员
  - `git diff --check`
