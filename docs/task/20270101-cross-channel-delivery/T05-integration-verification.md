# Task / 子任务 T05：integration-verification

最后修改时间: 2027-01-01 23:04:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20270101-cross-channel-delivery.md`、`docs/plan/20270101-cross-channel-delivery.md`（Rev 1，对应频道任务 `T5`）
- **交付目标与验收**：对 `T01`–`T04` 全部真实 diff 执行独立代码审查、端到端边界核验与全仓质量门禁复验，逐条确认 `A01`–`A08` 并产出终局验证文档 `docs/verification/20270101-cross-channel-delivery.md`。
- **可写范围与前置依赖**：
  - 前置依赖：T03、T04
  - 可写文件边界：`docs/verification/20270101-cross-channel-delivery.md`（及验收中发现范围内小偏差时的定向修复）
- **实施步骤与检查入口**：
  1. 对照 `docs/intent/20270101-cross-channel-delivery.md` 与 `docs/plan/20270101-cross-channel-delivery.md` 逐文件审查真实 `git diff`：
     - 核查 SQLite & PG `0009` 迁移与 `PRAGMA foreign_key_check`；
     - 核查同频道消息 JSON 与投递尾行元数据 100% 零新增字段；
     - 核查跨 Room 拦截、归档频道拒写、多频道 `ambiguous_source_channel` 消歧、同 `session_id` 自循环排除；
     - 核查 Skill / MCP / 系统提示均明确落实「跨频道投递须知会用户」；
     - 核查前端仅做极克制修改、同频道渲染零回归。
  2. 运行全仓验证命令：`make check`、`make test`、`cargo test --workspace --locked`、`git diff --check`。
  3. 产出 `docs/verification/20270101-cross-channel-delivery.md`（按真实命令与结果如实记录）。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua`（分支 `develop @ d571d62c`，前置 `T1`–`T4` 均已由 `@产品` 标记 `done`，未执行 `git commit` / `git push`）
- 实际变更与偏差：
  - 产出终局验证报告：`docs/verification/20270101-cross-channel-delivery.md`（逐条对照 `A01`–`A08` 记录独立审查证据、命令实测结果、未测项与剩余风险）。
  - 独立审查定向修复（均在 `T05` 允许的范围内小偏差修复边界内）：
    - `crates/conflua-http/src/error.rs`：修复 `resolve_caller_room_session_member` 在调用者已加入显式 `source_channel_id`（或归档目标频道）但目标 `member_id` 不属于当前会话或不存在时误报 `404 session_not_joined` 的边界问题，改为与无 `source_channel_id` 路径一致返回 `403 member_session_mismatch` / `404 member_not_found`。
    - `crates/conflua-http/src/routes/messages/tests.rs`：补齐显式 `sourceChannelId` 下的 `403 member_session_mismatch` / `404 member_not_found` / `409 channel_archived` 断言，以及跨频道 `image_upload` 后随跨频道 `message_publish` 投递图片的闭环断言。
    - `crates/conflua-storage/tests/postgres_integration.rs`、`crates/conflua-storage/tests/storage_integration.rs`：恢复 LF 行尾以符合 `.gitattributes`（`eol=lf`），消除 `git diff --check` CRLF 提示。
- 检查结果（均在定向修复后实跑，退出码 `0`）：
  - `git diff --check`：通过（零输出、零警告）
  - `cargo fmt --all --check`：通过
  - `cargo clippy --workspace --all-targets -- -D warnings`：通过（0 warnings）
  - `cargo test --workspace --locked`：通过（`516 passed; 0 failed; 4 ignored`，其中 `postgres_integration` 3 项因本机未设 `CONFLUA_TEST_POSTGRES_URL` 运行时跳过）
  - `pnpm --dir web run typecheck && pnpm --dir web run lint && pnpm --dir web exec prettier --check <10 变更文件> && pnpm --dir web run format && pnpm --dir web run test`：通过（`210 passed (210)` files、`1433 passed (1433)` tests）
  - Python 门禁与单测（`mypy` / `ruff check` / `ruff format --check` / `pytest tests/unit/packaging scripts/test_agent.py`）：通过（`217 passed, 2 skipped`）
- 风险与阻塞：无阻塞；本机无 `CONFLUA_TEST_POSTGRES_URL`，PostgreSQL 真库迁移与查询需在有 PG 环境的 CI/测试库补做一次冒烟；`RoomComposer.vue` 按范围约束未改动，回复跨频道消息的输入框引用预览条仍回退 `senderId`（已在验证报告中如实登记）。
