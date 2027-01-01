# Task / 子任务 T03：cli-mcp-skills-and-user-notice

最后修改时间: 2027-01-01 22:25:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20270101-cross-channel-delivery.md`、`docs/plan/20270101-cross-channel-delivery.md`（Rev 1，对应频道任务 `T3`）
- **交付目标与验收**：打通 `conflua-cli` 与 MCP 跨频道发布/幂等找回/传图，并在系统提示、MCP 指令与 `conflua`/`lead` 插件 Skill 中固化「跨频道投递必须让用户知会」规范，满足验收 `A05`、`A06`。
- **可写范围与前置依赖**：
  - 前置依赖：T02（可与 T04 并行）
  - 可写文件边界：
    - `crates/conflua-cli/src/client/messages.rs`
    - `crates/conflua-cli/src/commands/message.rs`
    - `crates/conflua-cli/src/mcp/dispatch.rs`
    - `crates/conflua-cli/src/mcp/catalog.json`
    - `crates/conflua-cli/tests/**`
    - `crates/conflua-runtimes/src/traits.rs`（仅 `CONFLUA_SYSTEM_PROMPT_APPEND` 文案）
    - `plugins/conflua/skills/conflua/SKILL.md`
    - `plugins/conflua/skills/lead/SKILL.md`
- **实施步骤与检查入口**：
  1. 改造 `crates/conflua-cli/src/client/messages.rs`：
     - `message_publish` 与 `message_publication_get` 新增可选 `source_channel_id: Option<&str>`；
     - 当 `self.session_id.is_some()` 且未显式指定 `as_member` 时，直接携带 `X-Conflua-Session-Id`（与可选 `sourceChannelId`）调用 `POST {channel_path}/message` 与 `GET {channel_path}/publication/{publication_id}`，不再先请求目标频道 `get_session_member` 导致跨频道提前报 `session_not_joined`（保留显式 `as_member` 与 `conflua_exited` 错误映射行为不变）。
  2. 改造 `crates/conflua-cli/src/commands/message.rs` 与 `crates/conflua-cli/src/mcp/dispatch.rs`：
     - CLI `message publish` 与 `message publication-get` 增加可选 `--source-channel-id` 参数；
     - MCP `message_publish` 与 `message_publication_get` 增加可选 `source_channel_id` 参数并透传。
  3. 同步更新大模型规范与工具契约文案：
     - `crates/conflua-cli/src/mcp/catalog.json`：更新 `instructions`、`message_publish` 与 `message_publication_get` schema 及描述——移除「禁止向新 Worktree 频道调用 `message_publish`」的旧禁令，改为允许同项目跨频道投递，同时明确：**大模型通过 skill / CLI / MCP 执行跨频道投递时，必须向 `@用户` 知会**（在原频道或适当位置明确同步目标频道、接收人、消息 `#seq` 与投递目的），并禁止无意义跨频道“收到”循环；
     - `crates/conflua-runtimes/src/traits.rs`：`CONFLUA_SYSTEM_PROMPT_APPEND` 补充说明收到跨频道消息时尾行元数据会包含 `senderChannelId`，且发起跨频道投递时须向 `@用户` 知会；
     - `plugins/conflua/skills/conflua/SKILL.md`（含场景 B 与发布规则）与 `plugins/conflua/skills/lead/SKILL.md`：更新 Worktree 频道新建协作流程，明确建完新频道与成员后可直接跨频道 `message_publish` 启动，同时必须回原频道向 `@用户` 知会已投递目标与 `#seq`（并仍保持禁止跨目录 `kind="existing"` 绑定的红线）。
  4. 补齐 `crates/conflua-cli` 单测与 `cli_and_mcp_contract` 跨频道发布/找回/消歧/越权拒绝测试。
  5. 必跑检查：`cargo test -p conflua-cli -p conflua-runtimes --locked`、`cargo clippy -p conflua-cli --all-targets -- -D warnings`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:\SourceCodes\mywork\conflua`（分支 `develop`），前置 `T1`、`T2` 已由产品评审标记 `done`，未执行 `git commit`。
- 实际变更与偏差：
  - `crates/conflua-cli/src/client/messages.rs`：`message_publish` 与 `message_publication_get` 新增可选 `source_channel_id: Option<&str>`（分别透传为 POST body `sourceChannelId` 与 GET query `sourceChannelId`）；当未显式传 `as_member` 时，直接携 `X-Conflua-Session-Id` 请求 `{channel_path}/message` 与 `{channel_path}/publication/{id}`，不再前置调用目标频道 `get_session_member`；保留显式 `as_member` 路径与 `conflua_exited` → `DESKTOP_EXITED_PUBLISH_MESSAGE`（`outcome: "rejected"`）映射。
  - `crates/conflua-cli/src/commands/message.rs`：CLI `message publish` 与 `message publication` 新增 `--source-channel-id` 并透传。
  - `crates/conflua-cli/src/mcp/dispatch.rs`：MCP `message_publish` 与 `message_publication_get` 读取可选 `source_channel_id` 并透传。
  - `crates/conflua-cli/src/mcp/catalog.json`：更新 `instructions`、`image_upload`、`message_publication_get` 与 `message_publish` 描述及 schema（新增可选 `source_channel_id`），移除旧“禁止向新 Worktree 频道调用 `message_publish`”禁令，固化“跨频道投递必须向 `@用户` 知会目标频道、接收人、`#seq` 与投递目的”及禁“收到”循环规则；保留跨目录禁止 `kind="existing"` 与 `task_*`/`member_context`/`member_catalog` 需加入目标频道的红线。
  - `crates/conflua-runtimes/src/traits.rs`：`CONFLUA_SYSTEM_PROMPT_APPEND` 补充跨频道投递尾行带 `senderChannelId`、`source_channel_id` 消歧以及必须向 `@用户` 知会的要求。
  - `plugins/conflua/skills/conflua/SKILL.md`：同步尾行元数据、场景 B、命令表与发布规则（含 `no_other_recipients`、同 `session_id` 防自投递与 `@用户` 知会要求）。
  - `plugins/conflua/skills/lead/SKILL.md`：更新第 2 节 Worktree 新频道协作说明。
  - `plugins/conflua/skills/lead/references/dispatch-and-acceptance.md`（偏差说明：原可写边界仅列出 `lead/SKILL.md`，按产品 `#26` 明确要求同步更新该参考文档第 18 行旧措辞，保持与 `lead/SKILL.md` 一致）。
  - `crates/conflua-cli/tests/cli_and_mcp_contract.rs`：在 `StubServer` 补齐跨频道路由，新增 `cross_channel_cli_and_mcp_publish_and_publication_skip_target_member_lookup` 覆盖 CLI `--source-channel-id`、无目标频道 `get_session_member` 预检、`X-Conflua-Session-Id`、`sourceChannelId` body/query、MCP `initialize` 指令、`tools/list` schema 及 `tools/call` 跨频道发布/找回。
- 检查结果（均退出码 `0`）：
  - `rustfmt --edition 2021 crates/conflua-cli/tests/cli_and_mcp_contract.rs && cargo fmt --check`：通过
  - `cargo test -p conflua-cli -p conflua-runtimes --locked`：
    - `conflua-cli` unit tests：`36 passed; 0 failed`
    - `cli_and_mcp_contract`：`7 passed; 0 failed`
    - `hook_claude_session_start`：`1 passed; 0 failed`
    - `conflua-runtimes` unit tests：`101 passed; 0 failed`（doc-tests `0 passed; 0 failed`）
  - `cargo clippy -p conflua-cli -p conflua-runtimes --all-targets -- -D warnings`：通过（0 warnings）
  - `git diff --check`：通过（仅 Windows 下 `postgres_integration.rs` / `storage_integration.rs` CRLF→LF 提示）
- 风险与阻塞：无。
