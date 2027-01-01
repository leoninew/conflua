# Task / 子任务 T03：cli-mcp-and-skills-sync

最后修改时间: 2027-01-02 00:40:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20270102-default-direct-room-and-mcp-tasks.md`、`docs/plan/20270102-default-direct-room-and-mcp-tasks.md`（Rev 1，对应频道任务 `T28`，父任务 `T1`）
- **交付目标与验收**：同步 `conflua-cli`、MCP `catalog.json` 与仓库内置插件 Skill（`conflua` / `lead`）中关于内置默认直聊项目保护与跨项目任务管理开放的契约说明，补齐 CLI/MCP 契约测试，满足验收 `A04`、`A06`。
- **可写范围与前置依赖**：
  - 前置依赖：`T02`（频道 `T24`）；与 `T04`（前端）完全隔离可并行
  - 建议角色：后端 / CLI（Rust + Skills）
  - 可写文件边界：
    - `crates/conflua-cli/**`
    - `plugins/conflua/skills/conflua/SKILL.md`
    - `plugins/conflua/skills/lead/SKILL.md`
- **实施步骤与检查入口**：
  1. 检查 `crates/conflua-cli/src/client/**` 与 `src/mcp/dispatch.rs` 中 `task_*`、`room_*`、`channel_create` 调用路径，确保不提前在客户端拦截跨项目 `task_*` 调用，且透传后端返回的 `roomKind` 与保护错误码（`system_room_protected`、`worktree_not_supported`）。
  2. 更新 `crates/conflua-cli/src/mcp/catalog.json` 的 `instructions` 与 `task_*` / `room_delete` / `room_update` 工具说明，明确任务管理支持跨项目/跨频道调用、内置直聊项目不可删不可改目录。
  3. 更新 `plugins/conflua/skills/conflua/SKILL.md` 与 `plugins/conflua/skills/lead/SKILL.md` 的跨频道/跨项目权限表，将 `task_*` 归入支持跨项目/跨频道管理调用的工具清单。
  4. 在 `crates/conflua-cli/tests/cli_and_mcp_contract.rs` 补充跨项目任务 CRUD 与拒绝删除内置默认项目的契约单测。
  5. 必跑检查：`cargo test -p conflua-cli --locked`、`cargo clippy -p conflua-cli --all-targets -- -D warnings`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`/Users/hui/Documents/SourceCodes/conflua`，基于 T01+T02 工作区继续（未修改 `web/**` 与 `src/`，未执行 `git commit`）
- 实际变更与偏差：
  - 核查 `crates/conflua-cli/src/client/{mod,rooms,messages}.rs` 与 `crates/conflua-cli/src/mcp/dispatch.rs`：`task_*` / `room_*` / `channel_create` 客户端与调度路径均无前置成员拦截，且 `parse_http_error` 原样透传后端 4xx 错误码（`system_room_protected`、`worktree_not_supported`、`channel_archived`、`session_not_found`）与 `roomKind`，无需额外逻辑改动。
  - `crates/conflua-cli/src/mcp/catalog.json`：更新 `instructions`、`channel_create`、`room_delete`、`room_update`、`task_create`、`task_delete`、`task_get`、`task_list`、`task_update` 说明，明确 `task_*` 支持跨频道/跨项目调用（归档频道写拒 `409 channel_archived`，未知会话 `404 session_not_found`），内置默认直聊项目（`roomKind="direct"`）不可删除/改目录（`409 system_room_protected`）及不可建 Worktree 频道（`409 worktree_not_supported`）。
  - `plugins/conflua/skills/conflua/SKILL.md`：将 `task_list/get/create/update/delete` 归入支持跨频道/跨项目管理调用清单，补充 `createdByMemberId` 自动回退目标频道固定人类成员说明与内置默认直聊项目保护规则。
  - `plugins/conflua/skills/lead/SKILL.md`：同步 Worktree 交接段中 `task_*` 跨项目/跨频道管理权限与内置默认直聊项目保护规则。
  - `crates/conflua-cli/tests/cli_and_mcp_contract.rs`：为 `StubServer` 补齐 `409 Conflict` 状态短语，新增 `mcp_and_cli_direct_room_guards_and_cross_project_tasks` 契约测试，覆盖 CLI `room list`/`room delete` 透传 `roomKind` 与 `system_room_protected`、MCP `instructions` 关键词、MCP 拒绝删/改目录/建 Worktree、MCP 跨项目 `task_*` 全流程 CRUD 以及 `channel_archived` / `session_not_found` 透传。
  - 说明：`plugins/conflua/skills/lead/references/dispatch-and-acceptance.md` 第 18 行仍留有一句旧口径（`task_* / member_context / member_catalog 仍需目标频道内成员执行`）；该文件不在 T03 明确可写范围内，故未擅自修改，已在频道汇报中提示主责决定是否顺手对齐。
- 检查结果：
  - `cargo test -p conflua-cli --locked`：通过（unit 40 passed、`cli_and_mcp_contract` 8 passed、`hook_claude_session_start` 1 passed；0 failed）
  - `cargo clippy -p conflua-cli --all-targets -- -D warnings`：通过（0 warnings）
  - `cargo fmt --all --check`：通过
- 风险与阻塞：无
