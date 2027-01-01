# Task / 子任务 T03：cli-mcp-and-skills-sync

最后修改时间: 2027-01-02 00:20:00

## Review status / 审查状态

Draft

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

- 工作区与基线：待实施
- 实际变更与偏差：待实施
- 检查结果：待实施
- 风险与阻塞：无
