# Task / 子任务 T02：http-guards-and-cross-project-tasks

最后修改时间: 2027-01-02 00:40:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20270102-default-direct-room-and-mcp-tasks.md`、`docs/plan/20270102-default-direct-room-and-mcp-tasks.md`（Rev 1，对应频道任务 `T24`，父任务 `T1`）
- **交付目标与验收**：在 HTTP 层落地内置默认直聊项目的不可删除/锁定目录/禁止 Worktree 硬保护，并开放任务管理接口（`task_list/get/create/update/delete/clear`）的跨项目/跨频道调用，满足验收 `A03`、`A04`。
- **可写范围与前置依赖**：
  - 前置依赖：`T01`（频道 `T19`）
  - 建议角色：后端（Rust HTTP）
  - 可写文件边界：
    - `crates/conflua-http/src/error.rs`
    - `crates/conflua-http/src/routes/rooms/{crud,channels,tests}.rs`
    - `crates/conflua-http/src/routes/tasks.rs`
    - `crates/conflua-http/tests/**`
- **实施步骤与检查入口**：
  1. 在 `crates/conflua-http/src/routes/rooms/crud.rs` 中：
     - `delete_room` 对 `room.is_direct()` 返回 `409 system_room_protected`；
     - `update_room` 禁止修改 `room.is_direct()` 的 `workspace_path`（返回 `409 system_room_protected`），并保证 `repository_key` 保持 `None`。
  2. 在 `crates/conflua-http/src/routes/rooms/channels.rs` 中：
     - `create_channel` 对 `room.is_direct()` 且 `use_worktree == true` 返回 `409 worktree_not_supported`；
     - `worktree_context` 对直聊项目返回不支持 Worktree 语义。
  3. 改造 `crates/conflua-http/src/routes/tasks.rs`：
     - 取消强制要求 `X-Conflua-Session-Id` 必须加入目标频道（与 `channel_*` / `member_*` 管理类接口一致），改为校验会话格式合法并按「若在目标频道有成员则返回其 `member_id`，否则以跨项目管理身份放行」解析；
     - `create_task` 在跨频道/跨项目调用时将 `created_by_member_id` 安全回退为目标频道固定人类成员，避免触发 `FOREIGN KEY(room_id, channel_id, created_by_member_id)` 约束失败；
     - 严格保留归档目标频道只读保护（`409 channel_archived`）及任务无环依赖校验。
  4. 更新既有 `tasks.rs` 中断言未加入会话返回 `404 session_not_joined` 的旧单测，新增默认项目保护（删/改目录/建 Worktree 拒拒）与跨项目任务全流程 CRUD 集成测试。
  5. 必跑检查：`cargo test -p conflua-http --locked`、`cargo clippy -p conflua-http --all-targets -- -D warnings`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`/Users/hui/Documents/SourceCodes/conflua`，基于 T01 工作区继续推进（未改动 T01 已完成逻辑，未改动 `src/`，未执行 `git commit`）
- 实际变更与偏差：
  - `crates/conflua-http/src/error.rs`：新增 `validate_cross_project_caller_session`，无/空 `X-Conflua-Session-Id` 走 Web 人类路径返回 `Ok(None)`；非 UTF-8、控制字符、空白或超长（`> 128`）返回 `422 session_id_invalid`；目标频道活跃成员返回 `Ok(Some(member_id))` 并维护外部会话心跳；否则校验全局 `sessions`（非删除房间）或活跃托管会话，已知会话返回 `Ok(None)` 放行跨项目管理，未知会话返回 `404 session_not_found`。
  - `crates/conflua-http/src/routes/rooms/crud.rs`：`delete_room` 对 `room.is_direct()` 返回 `409 system_room_protected`；`update_room` 对 `room.is_direct()` 试图更改 `workspacePath`（按 `normalize_workspace_identity` 比较）返回 `409 system_room_protected`，允许保留原路径或仅更新非路径字段并强制 `repository_key = None`；`list_rooms` 强制清空直聊项目 `repository_key`；`room_worktree_context` 对直聊项目直接返回 `{ isGitRepo: false, isRepositoryRoot: false, errorCode: "worktree_not_supported" }`，不触发 Git 命令。
  - `crates/conflua-http/src/routes/rooms/channels.rs`：`create_channel` 对 `body.use_worktree && room.is_direct()` 返回 `409 worktree_not_supported`。
  - `crates/conflua-http/src/routes/tasks.rs`：全部 7 个任务端点（`list_tasks` / `get_task` / `get_task_by_seq` / `create_task` / `update_task` / `delete_task` / `clear_tasks`）切换为 `validate_cross_project_caller_session`；保留 `create_task` 无 `caller_member_id` 时回退目标频道固定人类成员满足外键约束，以及写操作 `ch.require_active()`（`409 channel_archived`）和无环校验；更新旧 `session_not_joined` 断言为 `404 session_not_found` + `422 session_id_invalid`，新增从内置直聊项目注册会话跨项目执行任务 `list/create/get/by-seq/update/delete/clear` 与归档频道读写守卫测试。
  - `crates/conflua-http/src/routes/rooms/tests.rs`：新增 `direct_room_guards_protect_delete_workspace_path_worktree_and_repo_key`，覆盖 `list_rooms`、`delete_room`、`update_room`（改目录拒绝/原路径更新成功）、`create_channel`（Worktree 拒绝/普通频道成功）与 `room_worktree_context`。
- 检查结果：
  - `cargo test -p conflua-http --locked`：通过（unit 81 passed、`external_session_and_guards` 2 passed、`http_boundaries_and_static` 5 passed、`protocol_and_lifecycle` 6 passed；0 failed）
  - `cargo clippy --workspace --all-targets -- -D warnings`：通过（0 warnings）
  - `cargo fmt --all --check`：通过
- 风险与阻塞：无
