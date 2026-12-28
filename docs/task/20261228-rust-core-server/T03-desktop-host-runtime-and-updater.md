# Task / 子任务 T03：desktop-host-runtime-and-updater

最后修改时间: 2026-12-28 11:18:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[20261228-rust-core-server.md](../../intent/20261228-rust-core-server.md)、[20261228-rust-core-server.md](../../plan/20261228-rust-core-server.md)（修订 1）。
- 交付目标与验收：在 `crates/conflua-desktop-host` 中 100% 复刻 `src/conflua/bootstrap/desktop/host/` 的桌面宿主核心能力（窗口状态、单实例与运行态端点、托盘动态角标 PNG 渲染、本地壳动作、退出流与应用内更新器含 Windows ZIP 原子替换与 macOS `.app` 原地替换），满足 `A03`。
- 可写范围与前置依赖：无前置依赖。可写路径严格限定为：
  - `crates/conflua-desktop-host/**`
  - 本任务文档。
  - **严禁触碰**：`Cargo.toml`、`Cargo.lock`、`crates/conflua-{domain,storage,workspace,http,server,cli}/**`、`src/conflua/**`、`web/**`、`desktop/**`、`tests/**`。
- 实施步骤与检查入口：
  1. 逐文件对照 `src/conflua/bootstrap/desktop/host/{window_state,runtime,tray,shell_actions,exit_flow,events,desktop_api,update/*}.py`：
     - `window_state.rs`：`window-state.json` 读写、最小宽高与坐标合法性校验、`closeBehavior`；
     - `runtime.rs`：单实例锁、PID 存活检测（含 Unix `kill(pid, 0)` 与 Windows Win32 占位/实现说明）、`runtime.json` 读写与清理、`desktop-exited` 标记、已运行实例激活请求；
     - `tray.rs`：使用 `image` crate 复刻托盘基础图标与未读/活跃角标动态 PNG 渲染；
     - `shell_actions.rs`：复刻本地工作区打开目录、打开外部 URL（严限 `http`/`https`）、编辑器打开与本地路径安全校验；
     - `update/`：完整复刻 GitHub Release 检查与候选资产匹配（已去除 `-tauri` 后缀的 Windows ZIP/NSIS 与 macOS `amd64`/`arm64` ZIP + `.sha256`）、断点续传下载与 SHA-256 校验、`portable-migration.json` 读写消除、Windows ZIP 原子目录移动更新脚本生成与 macOS `.app` 原地替换脚本生成及安全校验；
     - `service.rs`：导出清晰的 `DesktopHostService` 与状态机接口供 `T04` 挂载 `/local/desktop/*` 21 条路由。
  2. 编写充分的 Rust 单元测试：覆盖 `window_state` 往返与边界、单实例锁/激活、`tray` 渲染有效 PNG、`shell_actions` 协议校验与防注入、`update` 候选资产匹配/SHA-256 校验/ZIP 布局防混/`portable-migration.json` 读写消除/脚本生成。
  3. 必跑检查：`cargo fmt --all --check`、`cargo clippy -p conflua-desktop-host --all-targets -- -D warnings`、`cargo test -p conflua-desktop-host --locked`、`git diff --check`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`conflua-pure-rust`，分支 `conflua/pure-rust`，基线 `2bac52f1`（未修改 `Cargo.toml`/`Cargo.lock`/其他 crates/`src/conflua/**`/`web/**`/`desktop/**`/`tests/**`，未提交）。
- 实际变更与偏差：
  - 新增 `crates/conflua-desktop-host/src/` 全套模块并导出至 `lib.rs`：
    - `messages.rs`：本地化 `zh-CN`/`en` 托盘/退出/离线消息与 `SHELL_MESSAGE_KEYS`；
    - `dialog_paths.rs`：初始目录解析（去引号、拒 NUL、可选 `PATH` 命令解析与父目录回溯）；
    - `security.rs`：`X-Conflua-Desktop-Token` 随机 token 生成、常量时间比对、四重守卫（非 remote、loopback client、loopback Origin、token）与激活请求校验；
    - `events.rs`：`DesktopEventBus`（丢最旧队列、keepalive `: ping`、关闭通知、SSE 帧格式化）；
    - `window_state.rs`：`desktop-window.json` 原子读写、最小宽高（`900x600`）与坐标合法性校验、多屏可见区匹配、`closeBehavior` 持久化及损坏 JSON 恢复；
    - `runtime.rs`：`DesktopInstanceLock`（基于 Rust 1.90 `File::try_lock` 跨平台文件锁）、跨平台 `is_process_alive`（Unix `kill(pid, 0)` 含 `EPERM`、Windows `#[cfg(windows)]` `OpenProcess`/`GetExitCodeProcess`）、`runtime.json` 原子读写与 PID 归属清理、`desktop-exited` 标记读写与 `request_existing_instance_activation`；
    - `tray.rs`：`image` crate 64x64 RGBA 动态 PNG 渲染（圆角矩形回退图标 + 白色描边橙色未读角标）、平台偏好图标解析与 63 字符本地化 tooltip 截断；
    - `shell_actions.rs`：`validate_external_url` / `open_external_url`（严限 `http`/`https`、拒控制字符与无 shell 调用）、`open_in_explorer` / `open_in_terminal` / `open_in_editor`、`root_id`（`main`/`channel:`/`worktree:<12hex>`）与相对路径防穿越/防符号链接逃逸校验、`WorkspaceDirectoryResolver` 端口 trait；
    - `exit_flow.rs`：`DesktopExitSessionFailure` DTO 与 `ExitSessionPort` 端口 trait；
    - `update/`：`release.rs`（去掉 `-tauri` 后缀的 Windows ZIP/NSIS 与 macOS `amd64`/`arm64` ZIP + `.sha256` 优先匹配，保留 `-tauri.zip` 回退、draft/prerelease 过滤、可信 GitHub HTTPS URL 校验）、`archive.rs`（SHA-256、ZIP 安全解包、Windows/macOS 布局防混与防路径穿越）、`bridge.rs`（`portable-migration.json` 读写消除）、`installer.rs`（`last-update-error.json` 读写清理、`detect_install_capability`、`ps_quote`/`sh_quote`、PyInstaller 环境变量清理、Windows PowerShell 原子目录替换与 macOS POSIX `.app` 原地替换脚本生成与启动）、`transport.rs`（可注入 `UpdateHttpTransport` + `ReqwestHttpTransport` `rustls`/`ring` 仅信任 GitHub 重定向 + HTTP 206 `Content-Range` 断点续传与 416 重置）、`state.rs`、`operations.rs`、`manager.rs`；
    - `service.rs`：导出 `DesktopHostService`、`DesktopHostServiceBuilder`、`UpdaterMode` 及 21 条 `/local/desktop/*` 路由对应的全部请求/响应 DTO。
  - 新增 `crates/conflua-desktop-host/tests/updater_and_service.rs`（零真实外网依赖，覆盖 Mock HTTP 断点续传、fallback、SHA-256 失败清理、防混/防穿越 ZIP、脚本生成、`portable-migration.json`、21 个端点行为）。
  - 偏差说明：
    - `rustls 0.23.49` 对 `rustls::crypto::ring::default_provider()` 标记了 deprecation（建议切换 aws-lc-rs），因严禁修改根 `Cargo.toml`/`Cargo.lock`，在调用点标注 `#[allow(deprecated)]` 复用既有 `ring` provider；
    - `zip 9.10.1` 的 `ZipFile::name()` 返回 `Result<Cow<'_, str>, ZipError>`，已按新签名显式处理错误；
    - 窗口状态与 `runtime.json` 原子写入复用 `std::fs::File::try_lock()`（Rust 1.89+ 稳定）避免引入额外 `libc`/`winapi` 依赖。
- 检查结果：
  - `cargo fmt -p conflua-desktop-host --check`：通过（`cargo fmt --all --check` 亦为 exit 0）；
  - `cargo clippy -p conflua-desktop-host --all-targets -- -D warnings`：通过（0 warnings）；
  - `cargo test -p conflua-desktop-host --locked`：通过（`lib` 18 passed + `tests/updater_and_service.rs` 7 passed，0 failed，0 ignored）；
  - `git diff --check`：通过（exit 0）。
- 风险与阻塞：无；待 `T14` 挂载 21 条 `/local/desktop/*` Axum 路由并注入 `WorkspaceDirectoryResolver` / `ExitSessionPort` 实现。
