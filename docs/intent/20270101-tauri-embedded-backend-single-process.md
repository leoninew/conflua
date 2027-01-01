# Intent / 意图：tauri-embedded-backend-single-process

最后修改时间: 2027-01-01 00:36:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **所属阶段**：[Phase II 核心业务全 Rust 与 Tauri 原生化实施蓝图](../design/20270101-rust-tauri-phase2-roadmap.md) — **阶段二 / Flow 2.1**（前置依赖：Flow 1.3）。
- **目标定位（对等实现）**：将原本运行在独立 `conflua-cli desktop-host` 子进程中的 Rust 业务后端 100% 行为对等地**进程内直嵌进 Tauri 2 主进程**，彻底拆除 D02 stdin/stdout JSON Lines 协议、Windows Job Object 子进程清理与 `desktop/` 侧 `ureq` 回环调用；本步暂保留面向 WebView 的 `/local/desktop/*` 路由，实现**前端零改动**下的单进程隔离验证。
- **现状问题**：当前桌面端虽已纯 Rust，但仍维持双进程边界——`desktop/src/main.rs` 靠 `sidecar.rs` 拉起 `conflua-cli desktop-host`，通过 `protocol.rs` 解析 JSON Lines 握手，再靠 `backend.rs`（`ureq`）反复访问 `/local/desktop/*`；存在双进程常驻内存、启动编排复杂与 Windows 子进程生命周期清理成本。

## Scope / 范围

- **纳入本轮范围**：
  1. **抽离可复用的嵌入式桌面后端装配层**：
     - 将 `crates/conflua-cli/src/desktop_host.rs` 中的桌面服务初始化、端口探测（`9081` 起按 `CONFLUA_DESKTOP__PORT_FALLBACK_SPAN` 回退）、数据库池与迁移、运行时与远程访问启动、托盘图标/关闭行为/窗口几何/活跃会话/离线通知/bridge 更新器装配、单实例锁与 `runtime.json` 写入抽离为可被 `desktop/` 直接调用的 Rust 库模块（置于新增薄装配 crate `crates/conflua-desktop-runtime` 或 `crates/conflua-http` 桌面引导模块，遵守单向无环分层）；
  2. **`desktop/` 单进程直嵌与进程内直调**：
     - `desktop/Cargo.toml` 直接依赖桌面后端装配库，移除 `ureq` 与 `windows-sys` 中仅服务 Job Object 的 feature；
     - `desktop/src/main.rs` 在 `tauri_plugin_single_instance` 注册之后、Tauri `.setup(...)` 中通过 `tauri::async_runtime` 直接启动内嵌 `axum` 服务与后台调度器；
     - 壳层对窗口几何保存、关闭行为读取、活跃会话数查询、托盘图标渲染（正常/未读 PNG）、停服通知（`notify_offline`）与更新前准备（`prepare_update_install`）全部改为**进程内直调 `DesktopHostService` 与关闭信号**；
     - 彻底移除 `desktop/src/sidecar.rs`、`desktop/src/protocol.rs`、`desktop/src/backend.rs`、`desktop/src/job_object.rs`（以及宿主 Orca 环境变量剥离迁至主进程启动早期或在运行时子进程层统一维持，确保托管 Agent 仍完全隔离宿主 Orca 变量）；
  3. **开发入口与测试同步**：
     - `Makefile` 的 `make desktop` 不再设置 `CONFLUA_DESKTOP_HOST_CMD` 或先编译 `conflua-cli`，直接构建前端并 `cargo run --manifest-path desktop/Cargo.toml --locked`；
     - 保留前端 `web/` 零改动（本步仍向 WebView 注入 `window.__confluaDesktopShell` 与本地 `/local/desktop/*` 路由，待 Flow 2.2 统一迁 Tauri 原生 IPC）；
     - 为单进程启动/停服、端口回退、单实例锁、退出确认与 `prepare_update_install` 补充 Rust 单元测试。
- **明确不纳入范围**：
  - 不修改 `web/src/services/shell/` 或删除 `/local/desktop/*` 路由（Flow 2.2）；
  - 不裁剪 `crates/conflua-cli` 依赖树或修改桌面打包脚本布局（Flow 2.3，期间 `conflua-cli` 保持可正常编译运行，确保 CI/打包全程不断链）。

## Acceptance criteria / 验收标准

- **A01（真正单进程运行且行为 100% 对等）**：启动 `conflua` 桌面程序后进程树中仅存在 Tauri 主进程（及系统 WebView 渲染进程），无常驻 `conflua-cli` 后端子进程；`runtime.json` 正确记录主进程 PID 与绑定回环地址，本地 `conflua` CLI 与 Vite 代理可正常发现并连接。
- **A02（D02 与回环胶水清零）**：`desktop/src/{sidecar,protocol,backend,job_object}.rs` 已删除，`desktop/Cargo.toml` 无 `ureq` 依赖；宿主 Orca 环境变量隔离在单进程启动与托管运行时派发中仍 100% 生效。
- **A03（桌面交互零回归）**：窗口尺寸/位置记忆与恢复、最小化到托盘/询问退出/直接退出、托盘未读角标与中英文菜单同步、macOS 顶部菜单与 `Cmd+Q`、外链系统浏览器打开、单实例二次唤起、`prepare_update_install` 优雅停服均 100% 对等通过测试。
- **A04（全仓门禁全绿）**：`make check`、`make test`（含 `desktop` 与全部 workspace crate 单测）全绿，`web/` 零改动且前端单测零回归。

## Workload and decomposition / 工作量与拆分

- 进入 Plan 时拆分为 2 个清晰步骤（单一计划实施）：① 抽离可复用桌面后端引导模块（`crates/conflua-desktop-runtime`）并打通完整启动/停服生命周期与单测；② `desktop/` 接入内嵌后端、进程内直调 `DesktopHostService`、删除 `sidecar`/`protocol`/`backend`/`job_object` 与 `ureq`、更新 `make desktop`。

## Questions and decisions / 未决问题与决定

无未决项，全部关键决策已拍板：

- **D01（新增薄装配 crate `crates/conflua-desktop-runtime`）**：为保持 `conflua-desktop-host`（无 DB/HTTP 框架）与 `conflua-http`（无桌面进程编排）的清晰单向无环边界，抽离出的桌面后端引导/装配代码放在新增薄 crate `crates/conflua-desktop-runtime`（组合 `conflua-storage` + `conflua-http` + `conflua-remote` + `conflua-runtimes` + `conflua-desktop-host`），由 `desktop/` 直接依赖。
- **D02（单实例激活与锁顺序）**：`tauri-plugin-single-instance` 作为第一顺位插件拦截二次启动并唤起已有主窗口；通过后再获取 `DesktopInstanceLock` 防护同一 `~/.conflua` 数据目录被跨入口双开。
- **D03（宿主 Orca 环境变量隔离）**：主进程启动时保留 `detach_cwd_from_install_dir`（避免安装目录文件锁），托管 Agent 子进程与外部工具启动继续统一复用 `conflua_domain::host_env` 剥离 `ORCA_*` 与 Orca 下 `TERM_PROGRAM*`。
- **D04（分步零风险切换）**：本步保留面向 WebView 的 `/local/desktop/*` 挂载（仅移除壳层侧 `ureq` 调用与 D02 sidecar），使 Flow 2.1 可在前端零改动下独立验收提交，再由 Flow 2.2 彻底拆除 `/local/desktop/*`。

## Risks and review / 风险与审查记录

- **风险**：
  1. `desktop/` 首次引入完整后端 crate 后，`desktop` 二进制增量编译与链接时间会上升，须确认 Workspace `Cargo.lock` 与 `rust-cache` 正常复用且无特性冲突（尤其是 `rustls` crypto provider 初始化须幂等调用）；
  2. macOS / Windows 退出路径中 `app.exit(0)` 前须确保内嵌 `axum`、远程隧道、托管运行时与 SQLite/PG 连接池在 8 秒内完成优雅收口并清理 `runtime.json` 与 `desktop.lock`。
- **来源与审查**：属于 [Phase II 蓝图](../design/20270101-rust-tauri-phase2-roadmap.md) 阶段二 Flow 2.1，前置 Flow 1.3，无待定项。
