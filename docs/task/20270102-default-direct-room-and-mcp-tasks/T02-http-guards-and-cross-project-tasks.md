# Task / 子任务 T02：http-guards-and-cross-project-tasks

最后修改时间: 2027-01-02 00:20:00

## Review status / 审查状态

Draft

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

- 工作区与基线：待实施
- 实际变更与偏差：待实施
- 检查结果：待实施
- 风险与阻塞：无
