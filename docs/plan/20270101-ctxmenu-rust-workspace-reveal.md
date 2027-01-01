# Plan / 计划：ctxmenu-rust-workspace-reveal

最后修改时间: 2027-01-01 21:58:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20270101-ctxmenu-rust-workspace-reveal.md`（`Accepted`）
- 所属总蓝图：`docs/design/20270101-pc-context-menu-roadmap.md`（阶段一 / Flow 1.2，无前置依赖，与 Flow 1.1 并行）
- 验收标准：`A01`–`A03`
- 授权依据：频道 `0SQ65NQR007RY` `messageSeq:1` 用户明确授权提交基线文档并启动阶段一（Flow 1.1 与 Flow 1.2）。

## Technical decisions / 技术设计与决策

1. **请求结构向后兼容扩展（`crates/conflua-desktop-host/src/service.rs`）**：
   - 在 `WorkspaceActionRequest`（保持 `#[serde(rename_all = "camelCase", deny_unknown_fields)]`）上新增两个可选字段：
     - `#[serde(default)] pub root_id: Option<String>`
     - `#[serde(default)] pub relative_path: Option<String>`
   - 旧调用方仅传 `{ roomId, channelId? }` 反序列化结果完全一致；`DesktopHostService::open_workspace_in_explorer` 与 `open_workspace_in_terminal` 透传 `req.root_id.as_deref()` 与 `req.relative_path.as_deref()`。

2. **多根沙箱统一解析与跨平台命令构造（`crates/conflua-desktop-host/src/shell_actions.rs`）**：
   - 在 `DesktopWorkspaceActionService` 内抽取统一私有方法 `resolve_workspace_target(&self, room_id, channel_id, root_id, relative_path) -> Result<(PathBuf, PathBuf, bool), WorkspaceActionResult>`，同时供 `open_in_explorer`、`open_in_terminal`、`open_in_editor` 复用：
     1. 调用 `resolve_root_target(channel_id, root_id)` 严格校验 `root_id`（仅允许 `main`、`channel:<non-empty>`、`worktree:<12hex>`，非法返回 `invalid_request / invalid_root`）；
     2. 解析并验证 `root_dir` 存在且为目录（经 `ensure_existing_dir` 完成 `canonicalize` 并剥离 Windows `\\?\` verbatim 前缀）；
     3. 调用 `resolve_target_path(&root_dir, relative_path)` 严格拦截控制字符（`< 32`）、绝对路径、Windows 盘符、`..` 穿越、缺失路径（`missing_path / file_not_found`）及符号链接逃逸（`invalid_path / path_escape`），返回 `(root_dir, target_path, is_file_target)`。
   - **纯函数构造器（可跨平台全量单测，不实际拉起外部进程）**：
     - `resolve_terminal_working_dir(root_dir: &Path, target_path: &Path, is_file_target: bool) -> Result<PathBuf, WorkspaceActionResult>`：
       - 目录目标直接返回 `target_path`；
       - 文件目标取 `target_path.parent()`，校验父目录存在、为目录且其 `canonicalize()` 仍以 `root_dir.canonicalize()` 为前缀（防止边界逃逸），返回剥离 verbatim 前缀后的目录 `PathBuf`。
     - `build_windows_explorer_select_raw_arg(target_path: &Path) -> Result<String, WorkspaceActionResult>`：
       - 对已剥离 `\\?\` 前缀的文件路径校验不含 `"` 及控制字符，构造精确 Win32 参数 `/select,"<path>"`（无 shell 调用，正确处理空格/中文/括号路径）；Windows 端 `open_in_explorer` 针对文件目标使用 `Command::new("explorer.exe").raw_arg(&arg).creation_flags(CREATE_NO_WINDOW).spawn()`，针对目录目标保留 `Command::new("explorer.exe").arg(&target_path).creation_flags(CREATE_NO_WINDOW).spawn()`。
     - `build_macos_explorer_args(target_path: &Path, is_file_target: bool) -> Vec<String>`：
       - 文件目标构造 `["-R", "<path>"]`（由 `/usr/bin/open` 执行，实现 Finder Reveal）；目录目标构造 `["<path>"]`。
     - `resolve_linux_explorer_target(root_dir: &Path, target_path: &Path, is_file_target: bool) -> Result<PathBuf, WorkspaceActionResult>`：
       - 文件目标安全回退到注册根内的父目录交由 `xdg-open` 打开，目录目标直接打开自身。
   - `open_in_explorer` 与 `open_in_terminal` 签名对称扩展为 `(room_id, channel_id, root_id, relative_path)`，`open_in_terminal` 保留既有 `strip_host_terminal_env_from_command` 环境净化逻辑。

3. **Tauri 桌面命令适配（`desktop/src/commands.rs`）**：
   - `desktop_open_workspace_explorer` 与 `desktop_open_workspace_terminal` 原地增加可选参数 `root_id: Option<String>` 与 `relative_path: Option<String>`，保持既有命令名、`validate_workspace_room_id` 校验与 `spawn_blocking` 模式；不修改 `desktop/src/capabilities.rs` 权限白名单（零扩权）。

4. **前端桌面桥接对称扩展（`web/src/services/shell/desktopBridge.ts`、`tauriAdapter.ts`、`web/src/services/desktopShellUx.ts`）**：
   - 在 `desktopBridge.ts` 新增导出类型：
     ```ts
     export interface DesktopWorkspaceTargetOptions {
       rootId?: string | null;
       relativePath?: string | null;
     }
     ```
   - 扩展 `DesktopShellBridge.open_workspace_in_explorer`、`open_workspace_in_terminal` 与 `desktopShellUx.ts` 的 `openWorkspaceInExplorer`、`openWorkspaceInTerminal` 接收可选第 3 参数 `options?: DesktopWorkspaceTargetOptions`；
   - **严格向后兼容**：
     - 仅传 `(roomId)` 或 `(roomId, channelId)` 时保持现有调用约定与既有单测断言 100% 兼容；
     - 传入 `options`（如 `{ rootId, relativePath }`）时，在 `tauriAdapter.ts` 中向 Tauri `invoke` 透传 `rootId: options.rootId ?? null` 与 `relativePath: options.relativePath ?? null`。

5. **严格文件边界（与 Flow 1.1 零重叠）**：
   - 仅修改 `crates/conflua-desktop-host/src/service.rs`、`crates/conflua-desktop-host/src/shell_actions.rs`、`crates/conflua-desktop-host/tests/updater_and_service.rs`、`desktop/src/commands.rs`、`web/src/services/shell/desktopBridge.ts`、`web/src/services/shell/tauriAdapter.ts`、`web/src/services/desktopShellUx.ts`、`web/tests/services/shell/tauriAdapter.test.ts`、`web/tests/services/desktopShellUx.test.ts`；
   - 禁止触碰 `web/src/App.vue`、`web/src/styles/*`、`web/src/i18n/*`、`web/src/components/*` 及 Flow 1.1 新增文件。

## Implementation steps / 实施步骤

1. 更新 `crates/conflua-desktop-host/src/service.rs`：扩展 `WorkspaceActionRequest` 增加 `root_id` / `relative_path`（`#[serde(default)]`），并更新 `open_workspace_in_explorer` / `open_workspace_in_terminal` 透传。
2. 更新 `crates/conflua-desktop-host/src/shell_actions.rs`：抽取 `resolve_workspace_target`，新增 `resolve_terminal_working_dir`、`build_windows_explorer_select_raw_arg`、`build_macos_explorer_args`、`resolve_linux_explorer_target`，扩展 `open_in_explorer` 与 `open_in_terminal` 实现文件 Reveal 与子目录/父目录终端。
3. 更新 `desktop/src/commands.rs`：为 `desktop_open_workspace_explorer` 与 `desktop_open_workspace_terminal` 增加可选 `root_id` / `relative_path` 参数并补充请求校验单测。
4. 更新 `crates/conflua-desktop-host/tests/updater_and_service.rs` 与 `shell_actions.rs` 内联单测：覆盖 `WorkspaceActionRequest` 新旧 JSON 反序列化兼容、`root_id`（`main`/`channel:`/`worktree:<12hex>`/非法值）、`relative_path`（正常文件/子目录/穿越/绝对路径/控制字符/缺失/符号链接逃逸）、Windows `/select,"..."`（含空格路径与无 `\\?\` 前缀）、macOS `["-R", ...]` 与 Terminal 文件取父目录。
5. 更新 `web/src/services/shell/desktopBridge.ts`、`tauriAdapter.ts`、`web/src/services/desktopShellUx.ts`，对称透传可选 `options?: DesktopWorkspaceTargetOptions` 并保持旧签名向后兼容。
6. 更新 `web/tests/services/shell/tauriAdapter.test.ts` 与 `web/tests/services/desktopShellUx.test.ts`：保留旧调用断言，新增 `rootId + relativePath` 透传与远端拦截测试。
7. 运行 Rust 与前端质量门禁检查并汇报结果。

## Checks and review / 检查与审查记录

- **必跑检查入口**（工作目录 `D:/SourceCodes/mywork/conflua-context-menu`）：
  - `cargo fmt --all --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace --locked`
  - `cd web && corepack.cmd pnpm run typecheck`
  - `cd web && corepack.cmd pnpm run lint`
  - `cd web && corepack.cmd pnpm run format`
  - `cd web && corepack.cmd pnpm run test`
  - `git diff --check`
- **风险与回退**：Windows `explorer.exe /select` 与 macOS `open -R` 的实机 OS 行为受本机平台限制，本 Flow 通过纯函数命令构造单测锁定各平台精确参数；新增参数均为可选且默认 `None`，任意调用方均可零成本回退至仅传 `(roomId, channelId)`。
