# Verification / 验证：tauri-embedded-backend-single-process

最后修改时间: 2027-01-01 02:03:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **审查基线与对象**：`conflua/rust-phase2` 分支（基线 `cfef7fdc`，当前 `conflua-rust-phase2` worktree 根目录），对照 [意图文档](../intent/20270101-tauri-embedded-backend-single-process.md)（`A01`–`A04`、`D01`–`D04`）与 [计划文档](../plan/20270101-tauri-embedded-backend-single-process.md) 完成两轮独立审查与全量门禁复验。
- **实际差异范围**：
  - 新增薄装配 crate：`crates/conflua-desktop-runtime/`（`Cargo.toml`、`src/{lib,logging,ports,resources}.rs`）
  - 桌面壳单进程化：`desktop/Cargo.toml`、删除 `desktop/src/{backend,job_object,protocol,sidecar}.rs`、新增 `desktop/src/{shell_scripts,startup}.rs`、重构 `desktop/src/{main,tray,updater,close_flow,messages,geometry/mod}.rs`
  - 运行时与构建对齐：`Cargo.toml`、`Cargo.lock`、`Makefile`、`scripts/version_calc.py`、`crates/conflua-runtimes/src/{lib,manager,plugin_sync}.rs`、`crates/conflua-http/src/runtime_adapter.rs`
- **红线核查（全部通过）**：
  - 主仓库工作区洁净（`git status --short` 为空）；
  - `git status --short web/` 为空（前端零改动）；
  - `crates/conflua-cli/src/desktop_host.rs` 完整保留且零 diff；
  - `desktop/src/{sidecar,protocol,backend,job_object}.rs` 已彻底删除，`desktop/Cargo.toml` 无 `ureq` 且移除了 `Win32_System_JobObjects` / `Win32_Security`；
  - `cargo tree -p conflua-desktop-runtime --locked` 零 Tauri / Wry / Tao / WebKit / Cocoa / GUI 依赖；
  - `Dockerfile` 与 `Dockerfile.cn` 兼容新 workspace 成员（`cargo check -p conflua-server --locked` 通过）；
  - `scripts/version_calc.py` 的 `WORKSPACE_PACKAGE_NAMES` 已纳入 `conflua-desktop-runtime`；
  - `git diff --check` 零告警；T4 文档相对链接 0 断链、0 宿主机个人绝对路径泄露。
- **两轮审查闭环记录**：
  - **首轮（Blocked）**：检出 1 项 Blocker（`RuntimeManagerConfig::new` 将 `std::env::current_exe()` 设为 `cli_executable`，单进程 Tauri 下会把 GUI 主程序注入全部 4 种托管 Agent 的 MCP 配置导致全线失效）与 1 项 Major（`conflua-desktop-runtime` 未将 `images_root` 与 `sqlite_db_path` 透传给 `start_live_runtimes_with_schema_and_images_root`）。
  - **二轮（Accepted）**：两项问题均已精准修复并补充多布局/集成单测，独立复审真实 diff 并重跑全量门禁，全部闭环通过。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | 内嵌 `axum` 启动、端口回退、单实例锁/激活、`runtime.json`（含主进程 PID 与回环 URL）、滚动文件日志、优雅停服与资源清理均在进程内完成（`conflua-desktop-runtime` 10 passed，含 `embedded_desktop_lifecycle_health_lock_activation_and_graceful_cleanup` 与 `embedded_desktop_forwards_custom_sqlite_dispatch_lock_and_images_root`）；`resolve_cli_executable` 按 `conflua-cli` 自身 → 平级 `conflua-cli[.exe]` → macOS `.app` `../Resources/backend/conflua-cli` → `"conflua"` 优先级解析托管 Agent MCP 命令（绝不返回 GUI 主程序或 `conflua-server`，单测全布局覆盖）；`images_root` 与 `sqlite_db_path` 均正确透传至 `start_live_runtimes_with_schema_images_and_exe`。 |
| A02 | 通过 | `desktop/src/{sidecar,protocol,backend,job_object}.rs` 已彻底删除；`desktop/Cargo.toml` 无 `ureq` 且已精简 `windows-sys` features；`desktop/src/startup.rs` 在 `main()` 最早期剥离宿主 Orca 环境变量并执行 `detach_cwd_from_install_dir`（3 项单测全通过）。 |
| A03 | 通过 | `tauri_plugin_single_instance` 保持第一顺位插件注册；窗口几何保存、关闭行为查询、活跃会话数查询、托盘图标渲染（正常/未读 PNG）、macOS 应用菜单与 `Cmd+Q`、外链系统浏览器打开、停服通知（`notify_offline`）与 `prepare_update_install` / bridge 更新器退出链路均已改为进程内直调 `DesktopHostService` 与 `EmbeddedDesktopHandle::shutdown_blocking`，无死锁或重入泄漏；`conflua-desktop` 45 项与 `conflua-desktop-runtime` 10 项单测全绿。 |
| A04 | 通过 | 二轮修复后独立重跑 `make check`、`make test`（pytest 213 passed、web 1428 passed、cargo workspace 454 passed）、`cargo check --workspace --all-targets --locked`、`cargo check -p conflua-server --locked` 及 `scripts/desktop_build.py --check-version`（`0.251.0`）全绿，`web/` 零改动。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| 红线核查（主仓 `git status`、`web/` 状态、`desktop_host.rs` diff、`cargo tree -p conflua-desktop-runtime --locked`、`git diff --check`） | 二轮复验通过：主仓洁净；`web/` 与 `crates/conflua-cli/src/desktop_host.rs` 零改动；`conflua-desktop-runtime` 零 Tauri/GUI 依赖；`git diff --check` 零问题。 |
| `uv run --locked --no-sync python scripts/desktop_build.py --check-version` | 二轮复验通过（exit 0，输出 `0.251.0`）。 |
| `cargo check --workspace --all-targets --locked` | 二轮复验通过（exit 0）。 |
| `cargo check -p conflua-server --locked` | 二轮复验通过（exit 0，确认 `Dockerfile`/`Dockerfile.cn` 构建目标与新 workspace 成员兼容）。 |
| `make check` | 二轮复验通过（exit 0）：`mypy`（14 源文件）、`ruff check` / `ruff format --check`（978 文件）、`web` `vue-tsc` / `eslint` / `prettier --check`、`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings` 全绿。 |
| `make test` | 二轮复验通过（exit 0）：`pytest tests/unit/packaging scripts/test_agent.py`（213 passed in 4.66s）、`web` Vitest（210 files / 1428 passed）、`cargo test --workspace --locked`（全工作区 454 passed, 0 failed，其中 `conflua-desktop-runtime` 10 passed、`conflua-desktop` 45 passed、`conflua-runtimes` 109 passed、`conflua-http` 74 passed）。 |
| T4 文档相对链接与个人绝对路径扫描 | 二轮复验通过：`docs/{intent,plan,verification}/20270101-tauri-embedded-backend-single-process.md` 相对链接 0 断链、0 宿主机个人绝对路径泄露。 |

## Resolved findings / 首轮问题收口确认

| 编号 | 级别 | 位置 | 修复与复验状态 |
| --- | --- | --- | --- |
| #1 | Blocker | [crates/conflua-runtimes/src/manager.rs](../../crates/conflua-runtimes/src/manager.rs#L109-L154) | **已关闭**：新增 `resolve_cli_executable` 与 `RuntimeManagerConfig::new_with_exe`（并经 `start_live_runtimes_with_schema_images_and_exe` 透传 `current_exe`），单测 `resolve_cli_executable_handles_cli_self_windows_macos_dev_and_fallback` 全布局通过。 |
| #2 | Major | [crates/conflua-desktop-runtime/src/lib.rs](../../crates/conflua-desktop-runtime/src/lib.rs#L691-L742) | **已关闭**：`init_database_pool` 返回 `(DbPool, Option<PathBuf>)` 并改调 `start_live_runtimes_with_schema_images_and_exe(..., images_root, sqlite_db_path, current_exe.as_deref())`，集成单测 `embedded_desktop_forwards_custom_sqlite_dispatch_lock_and_images_root` 验证通过。 |

## Risks and conclusion / 风险与结论

- **验收结论**：**`Accepted`**（`A01`–`A04` 与 `D01`–`D04` 全部满足，无阻塞项；本验收未执行 `git commit` / `git push`，未触碰宿主机应用）。
- **低优先级观察项（非阻塞，记录备忘）**：
  - `desktop/README.md` 与 `desktop/scripts/mock_sidecar.py` 仍保留原双进程 sidecar 文档描述，可随 Flow 2.2 / 2.3 桌面收口统一更新与清理。
  - Windows 单进程构建、NSIS 更新器与真实桌面 GUI 启停交互本次在 macOS 无头环境完成静态与单元测试验证，后续将在 Flow 2.3 打包冒烟与三平台 CI 中实机覆验。
