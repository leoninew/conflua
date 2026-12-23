# Task / 子任务 T03：tauri-shell

最后修改时间: 2026-12-23 13:05:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[意图](../../intent/20261223-tauri-desktop-shell.md)、[计划](../../plan/20261223-tauri-desktop-shell.md)（修订 2，D01 / D02 / D05–D07）；频道任务不适用。
- 交付目标与验收：
  - 在 `desktop/` 建立 Tauri 2 外壳，Windows x64 上实现窗口、单实例、关闭行为、托盘、对话框与 sidecar 生命周期（A01、A02、A06、A07）。
- 可写范围与前置依赖：
  - 可写：`desktop/**`（`Cargo.toml`、`Cargo.lock`、`build.rs`、`tauri.conf.json`、`capabilities/`、`icons/`、`src/`、`README.md`）、根 `.gitignore`（`desktop/target/`、`desktop/gen/`）。
  - 不可写：`src/`、`web/`、`packaging/`、`scripts/`、`.github/`。
  - 前置：T02（`desktop-host` 子命令与握手协议）。修订 2：按计划 C01 / C02 以 D02 协议为契约先行开发（可用脚本模拟 sidecar 输出 JSON Lines），T02 交付后完成联调。
- 实施步骤与检查入口：
  1. **工程骨架**：`productName` 为 `Conflua`、可执行文件名 `conflua`、`identifier` 与现有 macOS `bundle_identifier`（`io.github.leoninew.conflua`）保持一致；Windows 子系统为 GUI；图标复用 `assets/conflua.ico`。依赖 `tauri`（启用 `tray-icon`）、`tauri-plugin-single-instance`、`tauri-plugin-dialog`、`tauri-plugin-opener`、`serde`、`serde_json`、`ureq`（调用本机接口）、`windows-sys`（Job Object，仅 Windows）。
  2. **sidecar 模块**：定位同目录 `conflua-cli.exe`（开发模式支持环境变量 `CONFLUA_DESKTOP_HOST_CMD` 覆盖为 `uv run conflua desktop-host`）；`CREATE_NO_WINDOW` 启动并加入 Job Object；后台线程解析 stdout JSON Lines；`ready` 超时（可配置，默认与现有启动超时一致）或 `error` / 提前退出时弹出原生错误框（含日志路径）后退出；退出码 `3` 静默退出。
  3. **主窗口**：收到 `ready` 后创建隐藏窗口：URL、标题、最小尺寸、几何与最大化、背景色、WebView2 数据目录（`webviewDataDir`）、初始化脚本注入 `window.__confluaDesktopShell`；页面加载完成或超时（`WINDOW_REVEAL_TIMEOUT_SECONDS` 同值）后显示；恢复最大化状态；确认 WebView2 默认右键菜单可用（必要时经 `with_webview` 打开 `AreDefaultContextMenusEnabled`）。
  4. **导航与 capability**：`on_navigation` 仅放行 `ready.url` 同源，其余链接经 opener 交给系统浏览器；`capabilities/main.json` 的 `remote.urls` 仅 `http://127.0.0.1:*/**` 与 `http://localhost:*/**`，权限只包含本任务定义的命令与 `dialog` 打开 / 消息 / 确认权限。
  5. **几何持久化**：`Moved` / `Resized` / 最大化变化事件去抖 300ms 后 `PUT /local/desktop/window/geometry`；最小化时不写入；退出前刷新一次。
  6. **单实例与激活**：`tauri-plugin-single-instance` 回调与 sidecar `activate` 事件统一走“显示 + 取消最小化 + 置前”。
  7. **关闭流程**：实现计划 D07；`exit_app` 命令供页面在确认后调用；退出顺序为 `POST /local/desktop/shutdown` → 等待 sidecar `stopped` 或进程退出（超时后终止）→ `app.exit(0)`。
  8. **托盘**：启动时拉取正常 / 未读两套 PNG 图标与本地化文案；菜单“打开 / 退出”，左键单击与双击显示窗口；`shell_set_unread(hasUnread, count)` 与 `shell_sync_language(locale)` 命令更新图标、提示与菜单文案；托盘创建失败时标记不可用，关闭行为回落为“询问 / 直接退出”。
  9. **命令清单**：`exit_app`、`cancel_exit`（清除退出确认进行中标记，计划 C03）、`shell_set_unread`、`shell_sync_language`、`shell_info`（返回外壳版本、平台、托盘可用性）；文件与目录选择由前端直接调用 `dialog` 插件。
  10. **测试与检查**：Rust 单元测试覆盖握手解析、关闭决策表、导航白名单、几何去抖；`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test`；`CONFLUA_DESKTOP_HOST_CMD` 指向源码宿主的手动冒烟。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-tauri`，分支 `conflua/tauri`，基线 `945fe47c`。
- 实际变更与偏差：
  - 新增 `desktop/` Tauri 2 Rust 外壳工程（`Cargo.toml` 声明 `rust-version = "1.90"`、`Cargo.lock`、`build.rs`、`tauri.conf.json`、`capabilities/main.json`、`README.md`），可执行文件名 `conflua`，`productName` 为 `Conflua`，`identifier` 为 `io.github.leoninew.conflua`，图标自 `assets/conflua.{ico,png}` 复制到 `desktop/icons/`（未改动 `assets/`）。
  - 根 `.gitignore` 新增 `desktop/target/`、`desktop/gen/`。
  - 实现第 1–10 步全部模块：`src/{main,backend,close_flow,commands,geometry,job_object,messages,native_dialog,navigation,protocol,sidecar,tray,window_ops}.rs`：
    - **sidecar 模块**：支持同目录 `conflua-cli.exe` 与 `CONFLUA_DESKTOP_HOST_CMD` 覆盖、Windows `CREATE_NO_WINDOW` 启动；按计划 **C06** 在 `job_object.rs` 设置 `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK`（仅约束直接拉起的 sidecar，子进程如更新脚本、终端、智能体自动脱离不被误杀）；拉起子进程时剥离外壳专用环境变量 `CONFLUA_DESKTOP_HOST_CMD` 与 `CONFLUA_DESKTOP_STARTUP_TIMEOUT_SECONDS`（避免触发后端 Dynaconf/Pydantic `extra="forbid"`）；stdout JSON Lines 解析、stderr 尾行采集、退出码 `3` 静默退出、超时与 `error` 弹窗提示（含 `logPath`）。
    - **主窗口**：隐藏启动（`visible(false)`）、背景色防白屏、WebView2 `webviewDataDir`、加载 `{ready.url}/static/`、同源注入冻结的 `window.__confluaDesktopShell = { kind: "tauri", apiVersion: 1, token }`、页面加载完成或 `windowRevealTimeoutSeconds`（默认 3s）后显现并恢复最大化、失焦 `.app-brand`；已核对 `wry 0.57.4` 未禁用 WebView2 默认右键菜单（`AreDefaultContextMenusEnabled` 保持 WebView2 默认开启）。
    - **导航与 capability**：`on_navigation` 仅放行 `ready.url` exact origin，其余 `http`/`https` 交由 `tauri-plugin-opener` 打开系统浏览器，其他 scheme 拦截；`capabilities/main.json` 的 `remote.urls` 仅放行 `http://127.0.0.1:*/**` 与 `http://localhost:*/**`，权限仅含 `core:default`、`dialog:allow-open`、`dialog:allow-message`、`dialog:allow-confirm`。
    - **几何持久化与多屏越界回退**：建窗前通过 `app.primary_monitor()` / `app.available_monitors()` 采集真实显示器工作区并按各自 `scale_factor()` 转为逻辑坐标矩形，由纯函数 `geometry::resolve_restored_geometry` 校验标题栏可见交集：合法坐标（含左侧副屏负坐标）保留位置并裁剪宽高，越界坐标（如 `(5000, 5000)` 或拔屏残留）或空显示器列表回退为 `.center()` 居中、裁剪至安全宽高并清除最大化标记；运行中 `Moved`/`Resized` 经 `scale_factor()` 转为逻辑坐标，忽略最小化与 `<= -10000` 坐标，300ms 去抖后 `PUT /local/desktop/window/geometry`，最大化不覆盖常规宽高坐标，隐藏托盘前与退出前同步 flush。
    - **单实例与激活**：`tauri-plugin-single-instance` 与 sidecar `activate` 统一调用 `activate_main_window`（含 Win32 `IsIconic`/`ShowWindow`/`AttachThreadInput`/`BringWindowToTop`/`SetForegroundWindow`）。
    - **关闭与退出（计划 C08）**：主窗口关闭且 `tray_available && CloseBehavior::Ask` 时，即使 0 活跃会话也弹页面确认框（`AskPage { active_session_count: 0 }`，与 PyWebView `pywebview/app.py:238-256` 对等，区分「每次询问」与「直接退出」）；托盘点“退出”、`CloseBehavior::Exit` 或 `!tray_available` 时 0 活跃会话直接退出且不发下线通知；有活跃会话则置前窗口并调用 `window.__confluaRequestDesktopExit({ activeSessionCount })`；退出确认框已打开时再次触发仅置前窗口不重复弹；所有外壳发起的 `POST /local/desktop/shutdown` 一律传 `{"notifyOffline": false}`（下线通知由页面在 `confirm_exit(false)` 时单独调用）；退出顺序 `stop_and_flush` 几何 → `POST /local/desktop/shutdown` → 关 stdin 等退出（超时 kill）→ `app.exit(0)`。
    - **托盘与命令**：启动时经 `X-Conflua-Desktop-Token` 拉取 `/local/desktop/tray/icon?unread=0|1`（失败回落内嵌 `icons/conflua.png`）与本地化 `messages`；左键单击/双击与菜单“打开”置前，“退出”走关闭流程；实现 `exit_app`、`cancel_exit`、`shell_set_unread`、`shell_sync_language`、`shell_info` 五个命令；托盘创建失败时标记 `trayAvailable=false` 回落为询问/直接退出。
  - 新增 `desktop/scripts/mock_sidecar.py` 实现 D02 四类事件与 T01 路由，供离线开发与模拟测试使用。
  - **偏差说明**：
    - 本机为 Rust `1.90.0`（MSVC），最新 `tauri 2.13.1` / `tauri-plugin-dialog 2.9.0` 要求 Rust 1.92+/1.94+，因此锁定兼容 Rust 1.90.0 的最新 Tauri 2 稳定版（`tauri ~2.12.7`、`tauri-build ~2.7.6`、`tauri-plugin-dialog ~2.8.4`、`tauri-plugin-opener ~2.7.3`、`tauri-plugin-single-instance ~2.5.5`）并提交 `desktop/Cargo.lock`。
    - `cancel_exit` 对外保持零必填参数（兼容 `invoke("cancel_exit")`）；内部在页面缺少 `window.__confluaRequestDesktopExit` 或返回非 `true` 时，注入脚本调用 `cancel_exit({ fallbackNative: true })` 触发原生 Win32 确认框兜底（`MessageBoxW`）。
    - `ureq 3` 使用 `default-features = false`（仅 loopback HTTP），以 `read_to_vec` + `serde_json::from_slice` 解析响应，避免引入 TLS 依赖。
- 检查结果：
  - **静态门禁与单测**：
    - `uv run --locked --no-sync ruff check desktop/scripts`：`All checks passed!`
    - `uv run --locked --no-sync ruff format --check desktop/scripts`：`1 file already formatted`
    - `cd desktop && cargo fmt --check`：通过
    - `cd desktop && cargo clippy --all-targets -- -D warnings`：通过（0 warnings）
    - `cd desktop && cargo test`：**28 passed; 0 failed**（覆盖协议解析、命令拆分、初始化/退出脚本转义、关闭决策表、导航白名单、几何 300ms 去抖/最小化不覆盖最大化与异步 flush、多屏几何恢复/左侧负坐标/越界 `(5000, 5000)` 居中回退/超大尺寸裁剪、托盘语言切换清启动 overrides 与 63 字符提示截断、颜色解析）
    - `cd desktop && cargo build`：通过（产出 `desktop/target/debug/conflua.exe`）
  - **真实源码宿主联调自测**（`CONFLUA_DESKTOP_HOST_CMD="uv run --locked --no-sync conflua desktop-host"`，隔离临时 `USERPROFILE`，严格按精确 PID 与路径前缀控制）：
    1. **启动 → 窗口显示**：真实 `ready` 握手通过，窗口显现（`MainWindowTitle='Conflua'`），`runtime.json` 落盘于隔离 `.conflua/`，`GET {url}/static/` 返回 `HTTP 200`（3839 字节，真实 `web/dist`）。
    2. **重复启动 → 静默退出 + 原窗口还原置前**：先将原窗口最小化（`IsIconic=True`），启动第二实例后其 sidecar 命中 `desktop.lock` 并向原实例发激活（日志 `Activated existing Conflua desktop instance`），第二外壳以退出码 `0` 静默退出且无错误输出；原窗口自动取消最小化并置前（`minimizedAfter=False`, `isForeground=True`）。
    3. **正常退出 → 收到 `stopped` 无残留**：向原窗口发送 `CloseMainWindow`（0 活跃会话直退，不发下线通知），外壳 stderr 记录 `conflua-desktop: sidecar emitted stopped` 并以 `0` 退出；`runtime.json` 自动清理，`conflua.log` 记录 `Desktop host sidecar stopped` 且不含 `desktopToken`；按 `--parent-pid` 核验零残留进程。
    4. **强杀外壳 → 无残留**：启动第三实例后按精确 PID `Stop-Process -Force` 模拟任务管理器结束外壳；`uv.exe` 直接子进程由 Job Object 立即终止，`SILENT_BREAKAWAY_OK` 脱离的 Python 宿主子进程由 stdin EOF / `--parent-pid` 看门狗触发关闭（日志 `Sidecar stdin reached EOF; shutting down` → `Desktop host sidecar stopped`），全部 4 个关联进程在 **918ms** 内回收完毕，零残留。
  - **仅用模拟 sidecar / 单测验证的项目**（待 T06 人工 GUI 验收覆核）：
    - 模拟 sidecar（`desktop/scripts/mock_sidecar.py`）已验 `--mode already-running` 与 `--mode ready` 生命周期。
    - 带活跃会话时的页面 `DesktopExitDialog` 交互、托盘图标/未读切换与语言切换的视觉效果、多屏越界几何恢复与 WebView2 实际右键菜单弹出（代码已确认 `wry 0.57.4` 保持默认开启），留待 T06 集成验收人工点击确认。
  - **主责初审收口（2026-12-23 13:46）**：`desktop/src/main.rs:203` 收到 `RuntimeSidecarEvent::Stopped` 时，若 `!state.shutdown_started`，补齐调用 `perform_exit(app, state)` 再退出循环，确保 T05 `desktop_update` 触发 sidecar 主动关闭时外壳同步优雅退出而不挂起。复跑 `cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test`（26 passed）、`cargo build` 全部通过。
  - **第二阶段验收缺陷修复（2026-12-23 13:57）**：
    1. **P1（`tray.rs`）**：`TrayState::set_locale(locale)` 在 `locale != self.locale` 时清空启动期 `self.overrides = None`，修复运行中切换语言后托盘菜单/Tooltip/原生退出框仍停留在启动语言的问题；新增单测 `set_locale_clears_startup_overrides_and_updates_messages`。
    2. **P2（`main.rs` + `geometry.rs`）**：`WindowEvent::Resized` 仅在 `!minimized` 时调用 `record_maximized(maximized)`，`GeometryDebouncer::record_maximized` 入口增加 `if self.minimized { return false; }` 防御，修复最小化触发 `Resized(0, 0)` 误清 `minimized` 并覆盖 `maximized` 的问题；新增单测 `minimizing_maximized_window_preserves_maximized_and_stays_clean`。
    3. **A01 对等拍板（`close_flow.rs`，计划 C08）**：恢复 `must_ask_on_window_close = !from_tray_quit && tray_available && CloseBehavior::Ask`，主窗口关闭且 `Ask` + 托盘可用时即使 0 活跃会话仍弹页面确认框（`AskPage { active_session_count: 0 }`），托盘退出/`Exit`/无托盘 0 活跃会话直退；同步更新单测 `ask_behavior_prompts_on_window_close_with_tray_and_direct_exits_otherwise`。
    4. 复跑 `cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test`（**28 passed; 0 failed**）、`cargo build` 全绿。
  - **T06 打包实测 P0 修复（2026-12-23 14:08 主责就地修复）**：
    - `desktop/build.rs` 改为 `tauri_build::try_build(Attributes::new().app_manifest(AppManifest::new().commands(&["exit_app", "cancel_exit", "shell_set_unread", "shell_sync_language", "shell_info"])))`；`desktop/capabilities/main.json` 增补 `"allow-exit-app"`、`"allow-cancel-exit"`、`"allow-shell-set-unread"`、`"allow-shell-sync-language"`、`"allow-shell-info"`，解决 Tauri 2 远程 loopback URL 下 5 个应用级自定义 IPC 命令被 ACL 拦截的 P0 缺陷。
    - `desktop/src/commands.rs` 新增守护单测 `main_capability_grants_all_app_commands_and_restricts_remote_urls_to_loopback`，复跑 `cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test --locked`（**29 passed; 0 failed**）、`cargo build` 全部通过。
- 风险与阻塞：
  - 无当前阻塞；正式打包（T05）后由外壳直接拉起 `conflua-cli.exe`（不再经 `uv run` 包装），Job Object 将直接约束并即时回收 `conflua-cli.exe`，同时 `SILENT_BREAKAWAY_OK` 保证 `desktop_update` 更新脚本等孙进程不被误杀，需在 T05/T06 实测一次原地升级。
