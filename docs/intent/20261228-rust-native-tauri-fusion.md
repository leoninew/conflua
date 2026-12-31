# Intent / 意图：rust-native-tauri-fusion

最后修改时间: 2026-12-28 10:22:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **所属阶段**：**Phase II — 分界线之后（Stage 6：彻底 Tauri/Rust 单进程原生融合）**。前置依赖：[20261228-rust-parity-cutover.md](20261228-rust-parity-cutover.md) 已过 **M1 分界线**、正式上线稳定运行且确认无需回退 Python。
- **问题**：Phase I 为实现 100% 无损对拍与平滑切流，桌面端仍保留了源自 Python 时代的双进程边界——Tauri 外壳通过 D02 stdin/stdout JSON Lines 协议拉起 Rust sidecar，再通过本地回环 HTTP `/local/desktop/*` 与启动 token 来回通信，且需要 Windows Job Object 管理子进程清理、双份二进制并存导致体量与内存仍有冗余。
- **目标**：彻底释放“纯 Rust + Tauri 2”的原生单进程优势——将后端服务进程内直嵌进 Tauri 2，拆除全部跨进程 sidecar 胶水与 `/local/desktop/*` HTTP 回环债，让桌面端成为真正架构合理的单一 Rust 原生应用。

## Scope / 范围

- **纳入本轮范围**：
  1. **桌面端单进程原生融合**：`desktop/` 直接依赖 `conflua-domain`/`conflua-storage`/`conflua-http`/`conflua-remote`/`conflua-runtimes`，在同一 Tokio 运行时内启动 `axum` 业务服务与调度器，彻底移除桌面启动阶段的 sidecar 子进程拉起；
  2. **彻底拆除 D02 与 `/local/desktop/*` 跨进程胶水**：移除 `desktop/src/sidecar.rs`、`protocol.rs` 中的 D02 stdin/stdout JSON Lines 握手、Windows Job Object 子进程绑定、跨进程回环控制 token 与 `/local/desktop/*` 控制面 HTTP 路由（对外业务 API 不变）；
  3. **桌面控制面全面 Tauri 原生化**：窗口几何、托盘角标/菜单/多语言、单实例唤起、活跃会话退出确认、系统目录选择、应用内更新状态推送与准备停服，全部改为 Tauri 原生 `#[tauri::command]` + 事件推送 + Rust 进程内 Trait/Channel 直接调用；前端 `web/src/services/shell/` 同步收敛至纯 Tauri IPC 契约；
  4. **极薄 `conflua-cli` 与独立 `conflua-server` 分离**：
     - 桌面包仅保留极薄的控制台 `conflua-cli`（仅含 HTTP client + 55 工具 stdio MCP + 离线 `migrate`/`worktree`，不含 GUI/WebView/服务端，预计 `~4–6 MiB`），满足 Windows PE Console 子系统（subsystem 3）与 Agent CLI 调用；
     - 服务端部署（Docker / Orbit / `make webapi`）使用独立无头 `conflua-server` 二进制，与桌面共享 100% 同一套业务 crates；
  5. **打包与升级链路适配**：更新 `scripts/desktop_build.py`、CI 与升级布局校验，确保 Phase I Rust sidecar 版可无感升级至 Phase II 单进程原生版。
- **明确不纳入范围**：
  - 彻底删除仓库内 `src/conflua/` Python 源码、业务层架构去债重写以及 `gate/` 并入 Workspace（集中放在 Stage 7，避免本阶段变更面过大）。

## Acceptance criteria / 验收标准

- **A01（真正单进程桌面运行）**：启动 `Conflua.app` / `conflua.exe` 后仅存在 Tauri 主进程（加系统 WebView 渲染进程），无常驻后端 sidecar 子进程；D02 JSON Lines 协议与 `/local/desktop/*` 跨进程回环胶水彻底清零。
- **A02（桌面控制面全原生且零功能回归）**：托盘、多语言菜单、单实例、活跃会话退出确认、窗口位置记忆、外链系统浏览器打开、目录选择、远程访问状态推送与自动更新在 Windows x64 与 macOS 上 100% 通过实测，且延迟与可靠性优于双进程方案。
- **A03（体量与资源进一步收敛）**：桌面整包解压体积、ZIP 体积、冷启耗时与常驻 RSS 较 Phase I Rust sidecar 版进一步下降（消除双份 tokio/reqwest/业务代码重复打包），`conflua-cli` 与 `conflua-server` 各自独立门禁与冒烟全绿。
- **A04（升级不断链）**：Phase I Rust sidecar 正式版可通过应用内更新无缝升级至 Phase II 单进程原生版，用户数据、配对与 macOS TCC 授权完整延续。

## Workload and decomposition / 工作量与拆分

- 进入 Plan 时拆分为 4 条子任务：`T01` 后端进程内嵌入 Tauri 2 与 Tokio 运行时统一、`T02` 桌面控制面全 Tauri IPC 原生化与前端桥接收敛、`T03` 极薄 `conflua-cli` / 无头 `conflua-server` 拆分与打包升级适配、`T04` 双平台原生融合验收与升级实测。

## Questions and decisions / 未决问题与决定

- **D01（Windows 仍保留极薄 `conflua-cli.exe`）**：遵循 Windows PE GUI（subsystem 2）与 Console（subsystem 3）硬隔离，桌面主程序负责 GUI + 内嵌服务端，`conflua-cli.exe` 仅承担轻量 CLI 与 stdio MCP。
- **Q01（macOS 是否保留独立 `conflua-cli` 二进制或主二进制多入口）**：评估 `Conflua.app/Contents/MacOS/conflua` + 独立轻量 `conflua-cli`（与 Windows 布局统一）vs 单二进制按 argv 分发（省一份体积但需确保 CLI 调用不触发 AppKit/Dock 图标跳动）。

## Risks and review / 风险与审查记录

- **风险**：前端 `web/src/services/shell/` 与现有桌面单测在拆除 `/local/desktop/*` HTTP 控制面时需要同步更新，且 Web 独立浏览器开发模式（`make web` + `make webapi`）需保持非桌面环境优雅降级。
- **用户授权与来源**：基于 2026-12-28 频道 `0SMDYGNJM0E67` `seq: 74` 两阶段分界线共识起草，2026-12-28 `seq: 76` 用户已正式接受（清理旧 Go 规划并在新 worktree `conflua/pure-rust` 推进），本意图已置为 `Accepted`。
