# Verification / 验证：ctxmenu-rust-workspace-reveal

最后修改时间: 2027-01-01 22:14:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **依据文档**：`docs/intent/20270101-ctxmenu-rust-workspace-reveal.md`、`docs/plan/20270101-ctxmenu-rust-workspace-reveal.md`
- **对应频道任务**：`T5`（实现：`实现-2`，独立审查：`验收`，统筹收口：`统筹`）
- **实际改动文件（共 9 个源码/测试文件 + 计划/验证/蓝图文档）**：
  - `crates/conflua-desktop-host/src/service.rs`
  - `crates/conflua-desktop-host/src/shell_actions.rs`
  - `crates/conflua-desktop-host/tests/updater_and_service.rs`
  - `desktop/src/commands.rs`
  - `web/src/services/shell/desktopBridge.ts`
  - `web/src/services/shell/tauriAdapter.ts`
  - `web/src/services/desktopShellUx.ts`
  - `web/tests/services/shell/tauriAdapter.test.ts`
  - `web/tests/services/desktopShellUx.test.ts`
- **权限与集成核对**：命令名维持 `desktop_open_workspace_explorer` / `desktop_open_workspace_terminal`，`desktop/src/capabilities.rs` 与 `desktop/src/app_commands.rs` 零改动（零扩权）；与并行任务 `T4`（Flow 1.1）零文件重叠。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01（严格沙箱与零逃逸） | 通过 | `resolve_root_target` 严限 `main` / `channel:<非空>` / `worktree:<12hex>`；`resolve_workspace_target` 同步校验空 `room_id`；`resolve_target_path` 拦控制字符（`< 32 \|\| == '\x7f'`）、绝对路径、盘符、`..` 与符号链接 `canonicalize` 前缀逃逸；`resolve_safe_directory` 校验父目录存在、为目录且位于 `root_resolved` 内；Rust 单测与集成测试均验证失败时不启动外部进程。 |
| A02（跨平台文件 Reveal 与子目录终端） | 通过 | 纯函数单测锁定 Windows `/select,"<path>"`（`raw_arg` + `CREATE_NO_WINDOW`、去 `\\?\`、拒 `"` 与控制字符）、macOS `/usr/bin/open -R <path>`、Linux 安全回退至根内父目录及 Terminal 文件目标取校验父目录 + `strip_host_terminal_env_from_command`；目录与省略 `relative_path` 行为 100% 保持一致。 |
| A03（向后兼容与门禁全绿） | 通过 | `WorkspaceActionRequest` 保持 `deny_unknown_fields` 并通过 `#[serde(default)]` 兼容旧 JSON；前端 `openWorkspaceInExplorer` / `openWorkspaceInTerminal` 省略第 3 参数时保留原双参调用与旧 IPC 载荷，传入 `options` 时对称透传 `rootId` / `relativePath`；Rust 与 Web 全量门禁独立复验全绿。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `cargo fmt --all --check` | 通过（exit 0，独立复验） |
| `cargo clippy --workspace --all-targets -- -D warnings` | 通过（exit 0，0 warnings，独立复验） |
| `cargo test --workspace --locked` | 通过（`conflua-desktop-host` 23 单测 + 13 集成测试、`desktop` 46 单测及全 workspace 均通过，4 ignored 为既有 stress 测例） |
| `cd web && corepack.cmd pnpm exec vitest run tests/services/shell/tauriAdapter.test.ts tests/services/desktopShellUx.test.ts` | 通过（2 文件 / 10 用例全过，独立复验） |
| `cd web && corepack.cmd pnpm run typecheck && pnpm run lint && pnpm run format` | 通过（exit 0，独立复验） |
| `git diff --check -- crates/ desktop/ web/src/services/shell/ web/src/services/desktopShellUx.ts web/tests/services/shell/ web/tests/services/desktopShellUx.test.ts` | 通过（无空白/冲突标记问题） |
| Windows/macOS 真机桌面进程弹窗实操 | 未在单测中拉起真实 OS 进程，已通过跨平台纯函数命令参数单测锁定；实机验证留待终局回归阶段补充说明。 |

## Risks and conclusion / 风险与结论

- **独立审查结论**：`验收` 成员基于真实 diff 与实跑门禁给出 **PASS**，允许按 Flow 1.2 独立本地提交并关单 `T5`。
- **剩余风险**：真实 OS 文件管理器（Windows Explorer / macOS Finder）交互需在桌面端手工回归时再核一次；代码层已确保无 shell 注入、无 verbatim 前缀残留且严格受限于已注册多根沙箱。
