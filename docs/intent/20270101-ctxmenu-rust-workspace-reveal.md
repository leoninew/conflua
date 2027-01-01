# Intent / 意图：ctxmenu-rust-workspace-reveal

最后修改时间: 2027-01-01 21:45:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **所属阶段**：[PC 端 / GUI 鼠标右键菜单分阶段实施蓝图](../design/20270101-pc-context-menu-roadmap.md) — **阶段一 / Flow 1.2**（无前置依赖，可与 Flow 1.1 并行）。
- **痛点与目标**：
  - 现有 Rust / Tauri 命令 `desktop_open_workspace_editor` 已支持按 `(room_id, channel_id?, root_id?, relative_path?, line?, column?)` 在注册多根沙箱内精准打开指定文件与目录；
  - 但 `desktop_open_workspace_explorer` 与 `desktop_open_workspace_terminal` 仅接收 `(room_id, channel_id?)`，只能打开项目主目录或频道目录，无法在只读工作区文件树、变更列表或文件 Tab 右键时执行「**在资源管理器/访达中显示该文件（Reveal）**」或「**在此子目录打开终端**」；
  - 本任务在严格维持既有白名单沙箱与向后兼容的前提下，将 `root_id` 与 `relative_path` 能力对称补齐至 Explorer 与 Terminal 原生命令与前端桥接层。

## Scope / 范围

- **纳入本轮范围**：
  1. **Rust `conflua-desktop-host` 扩展**（`crates/conflua-desktop-host/src/shell_actions.rs`、`service.rs`）：
     - 为 `WorkspaceActionRequest` 补充可选 `root_id: Option<String>` 与 `relative_path: Option<String>`（`#[serde(default)]`，完全兼容仅传 `room_id`/`channel_id` 的既有调用方）；
     - 统一复用 `resolve_root_target` 与 `resolve_target_path` 执行注册根白名单、非法字符、`..`、绝对路径、符号链接/目录联接逃逸（`canonicalize` 前缀校验）与存在性校验；
     - **Explorer 行为**：
       - 目标为**目录**时：沿用打开目录行为；
       - 目标为**文件**时（Reveal 选中高亮）：Windows 调用 `explorer.exe` 传入 `/select,<path>`（无 `shell`，带 `CREATE_NO_WINDOW` 且正确处理路径参数），macOS 调用 `/usr/bin/open -R <path>`，Linux 回退打开其父目录（仍在注册根内）；
     - **Terminal 行为**：
       - 目标为**目录**时：直接以该目录作为工作目录启动系统终端；
       - 目标为**文件**时：取其 `parent()`（校验仍在注册根内）作为工作目录启动系统终端。
  2. **Tauri 桌面命令适配**（`desktop/src/commands.rs`）：
     - `desktop_open_workspace_explorer` 与 `desktop_open_workspace_terminal` 增加可选 `root_id: Option<String>`、`relative_path: Option<String>` 参数，沿用 `spawn_blocking` 与现有最小权限（命令名不变，动态 capability 零扩权）。
  3. **前端桌面桥接对称扩展**（`web/src/services/shell/desktopBridge.ts`、`tauriAdapter.ts`、`web/src/services/desktopShellUx.ts`）：
     - 扩展 `openWorkspaceInExplorer` / `openWorkspaceInTerminal` 支持可选 `rootId` 与 `relativePath`（保留 `(roomId, channelId)` 既有调用签名完全兼容）。
  4. **全量单元测试**：
     - Rust 单测覆盖：`root_id`（`main` / `channel:<id>` / `worktree:<12hex>` / 非法值）、`relative_path` 逃逸/穿越/缺失/文件 Reveal 参数构造、文件取父目录启终端；
     - Web 单测覆盖：`tauriAdapter` 与 `desktopShellUx` 可选参数透传与旧签名向后兼容。
- **明确不纳入范围**：
  - 不新增任何新 Tauri 命令名或修改权限白名单边界；
  - 不改动外部 IDE 唤起逻辑；
  - 不新增文件删除、重命名、写盘等任何写操作。

## Acceptance criteria / 验收标准

- **A01（严格沙箱与零逃逸）**：传入未注册 `root_id`、`..` 穿越、绝对路径、控制字符、符号链接逃逸或不存在路径时，Explorer 与 Terminal 均明确返回结构化错误（`invalid_request` / `invalid_path` / `missing_path`），不执行任何外部进程。
- **A02（跨平台文件 Reveal 与子目录终端）**：针对合法文件目标，Windows 构造 `/select,<path>`、macOS 构造 `open -R <path>`、Terminal 自动落到其父目录；针对合法目录或省略 `relative_path`，行为与既有版本 100% 一致。
- **A03（向后兼容与门禁全绿）**：既有 `openWorkspaceInExplorer(roomId, channelId)` / `openWorkspaceInTerminal(roomId, channelId)` 调用零回归；`cargo test --workspace`、`cargo clippy`、`web` 单测与 `typecheck` 全绿，独立成提交。

## Workload and decomposition / 工作量与拆分

- 单一计划，涉及 `crates/conflua-desktop-host`、`desktop/src/commands.rs` 与 `web/src/services/shell/`，与 Flow 1.1 零文件重叠，可完全并行实施、验收与提交。

## Questions and decisions / 未决问题与决定

- **D01（原地扩展可选参数，不增新命令）**：复用现有 `desktop_open_workspace_explorer` / `desktop_open_workspace_terminal` 命令名，零 ACL 权限面扩张且前后端完全向后兼容。

## Risks and review / 风险与审查记录

- **风险**：Windows `explorer.exe /select,<path>` 若路径含空格或特殊字符需注意 Win32 参数传递（`raw_arg` vs 常规 `arg` 及去掉 `\\?\` verbatim 前缀）——须复用 `strip_windows_verbatim_prefix` 并编写专门的参数构造单测锁定。
- **授权来源**：频道 `0SQ61NJM406A0` `seq:2`–`seq:3` 用户采纳并授权分阶段独立实施。
