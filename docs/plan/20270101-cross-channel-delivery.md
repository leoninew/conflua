# Plan / 计划：cross-channel-delivery

最后修改时间: 2027-01-01 22:25:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20270101-cross-channel-delivery.md`（状态：`Accepted`，依据频道 `0SQ61NJM406A0` `seq:13`–`seq:20`）
- 覆盖验收编号：`A01`–`A08`

## Technical decisions / 技术设计与决策

1. **消息落点与数据模型（模型 A）**：
   - 消息写入**目标频道 `C2`**（获取 `C2` 的 `seq`、走 `C2` 既有 `deliveries` / 未读 / 归档只读逻辑），仅在 `messages` 表增加非空列 `sender_channel_id TEXT`（存量回填为 `channel_id`），并将发送者外键从 `FOREIGN KEY(room_id, channel_id, publisher_id) REFERENCES members(room_id, channel_id, id)` 调整为 `FOREIGN KEY(room_id, sender_channel_id, publisher_id) REFERENCES members(room_id, channel_id, id)`。
   - `deliveries`、`message_mentions`、`message_recipients`、`message_group_mentions` 保持完全不变。
2. **SQLite & PostgreSQL `0009_cross_channel_message_sender` 迁移策略**：
   - **SQLite**：因 `deliveries`/`message_*` 子表引用 `messages`，在 `PRAGMA foreign_keys = ON` 的事务内无法直接重建 `messages`。改造 `crates/conflua-storage/src/migrations.rs::migrate_sqlite`：当存在待执行迁移步骤时，在独立连接上于 `BEGIN` 前执行 `PRAGMA foreign_keys = OFF`，执行完迁移 SQL 后在 `COMMIT` 前执行 `PRAGMA foreign_key_check` 校验全库外键完整性，提交后（及错误分支）恢复 `PRAGMA foreign_keys = ON`。迁移 SQL 重建 `messages` 表并完整保留 `PRIMARY KEY(room_id, id, channel_id)`、`UNIQUE(room_id, channel_id, seq)`、`messages_publication`、`messages_sender_page` 与 `0007` 的 `messages_active_channel_seq` 索引。
   - **PostgreSQL**：`ALTER TABLE messages ADD COLUMN IF NOT EXISTS sender_channel_id TEXT`，回填 `UPDATE messages SET sender_channel_id = channel_id WHERE sender_channel_id IS NULL`，置 `NOT NULL`，用 `DO $$ ... END $$;`（已验证 `sql_split.rs` 原生支持 `$tag$` 块）动态查找并删除旧的 `(room_id, channel_id, publisher_id) -> members` 外键，再新增 `messages_sender_member_fkey` 引用 `members(room_id, channel_id, id)`。
3. **API JSON 与投递尾行元数据极克制策略**：
   - `conflua_domain::models::Message` 新增：
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub sender_channel_id: Option<String>`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub sender_channel_name: Option<String>`
     - 存储层 hydrate 逻辑：**仅当 `row.sender_channel_id != channel_id` 时**填充上述两字段（同频道一律为 `None`，JSON 序列化与现状 100% 一致）；查询发送者名按 `(room_id, sender_channel_id, publisher_id)`（含软删成员），来源频道名按 `(room_id, sender_channel_id)`（含归档/软删频道，默认频道按后端原始名返回，前端按 `isDefault` 兜底展示）。
   - `conflua_runtimes::traits::DeliveryRequest` 新增 `#[serde(default, skip_serializing_if = "Option::is_none")] pub sender_channel_id: Option<String>`：
     - 同频道时为 `None`，尾行元数据一字不改；
     - 跨频道时为 `Some(source_channel_id)`，在 `render_text_with_skill_prefix` 中生成：`channelId:<C2> messageSeq:<seq> sender:<name>（<id>） senderChannelId:<C1> recipient:<name>（<id>） [referMessageSeq:<seq>]`。
4. **同 Room 跨频道鉴权、发送者解析与向后兼容**：
   - 保留 `GET /channel/{channel_id}/session/{session_id}/member` 原有单频道语义（不破坏既有 `404 session_not_joined` 单测）。
   - 在 `crates/conflua-http/src/error.rs` 新增同 Room 辅助 `validate_caller_room_session(&state, &headers, room_id, target_channel_id, source_channel_id)`：
     - 若调用者会话已在目标频道 `target_channel_id` 中且未传冲突 `source_channel_id`，直接按原同频道路径返回；
     - 否则在同 `room_id` 的全部活跃频道中检索绑定该 `session_id` 的活跃成员：
       - 0 个 → `404 session_not_joined`（跨项目与未加入会话仍严格拒绝）；
       - 匹配 `source_channel_id`（或未传且唯一 1 个）→ 返回 `(sender_channel_id, member)`；
       - 未传 `source_channel_id` 且匹配 >1 个活跃频道 → 返回 `409 ambiguous_source_channel` 提示显式指定 `source_channel_id`。
   - `POST /channel/{channel_id}/message` 与 `GET /channel/{channel_id}/publication/{publication_id}`：当请求携带 `X-Conflua-Session-Id` 时，自动按调用者会话身份解析发送者（含同 Room 跨频道 + 可选 `sourceChannelId`），同时保持不带 session header 时走人类成员的既有 Web 行为；`POST /channel/{channel_id}/member/{member_id}/message` 与 `GET /channel/{channel_id}/member/{member_id}/publication/{publication_id}` 当 `member_id` 不在目标频道但在同 Room 活跃频道且属于调用者会话时同样支持跨频道发布与查询；`POST /channel/{channel_id}/image` 改为同 Room 活跃会话校验。
   - **自投递防循环**：构建 `recipient_ids` 时除 `m.id != sender.id` 外，若 `sender.session_id` 非空，同样排除 `m.session_id == sender.session_id`（避免同会话跨多频道互发死循环）。
5. **CLI / MCP 与「知会用户」规范**：
   - `conflua-cli` 的 `message_publish` / `message_publication_get` 在有 `session_id` 时支持可选 `source_channel_id`（CLI `--source-channel-id`，MCP `source_channel_id`）：优先直接调用支持 `X-Conflua-Session-Id` 的发布/查询端点（无需在客户端先调目标频道 `get_session_member` 触发误拦截），若显式传 `as_member` 仍走 `member_path`；`image_upload` 透明复用同 Room 放行。
   - 在 `plugins/conflua/skills/conflua/SKILL.md`、`plugins/conflua/skills/lead/SKILL.md`、`crates/conflua-cli/src/mcp/catalog.json` 与 `CONFLUA_SYSTEM_PROMPT_APPEND` 中，明确写清跨频道投递能力、`senderChannelId` 元数据格式，以及**大模型通过 skill / CLI / MCP 执行跨频道投递时必须让 `@用户` 知会**（汇报目标频道、接收人、消息 `#seq` 与投递摘要，严禁静默跨频道串联与无意义“收到”循环）。
6. **前端极克制修复**：
   - `MessageTimeline.vue` 修复发送者名兜底为 `message.senderName || message.senderId`；
   - `MessageRow.vue` 与 `MessageDetails.vue` 仅在 `message.senderChannelId && message.senderChannelId !== channelId` 时展示极轻的来源频道文字/链接（点击可切换至源频道），同频道渲染 0 变化。

## Implementation steps / 实施步骤

1. **T01（存储与领域底座）**：新增 SQLite + PostgreSQL `0009_cross_channel_message_sender` 迁移与 `migrate_sqlite` 外键安全切换、`Message` 模型字段扩展、存储层 `publish`/`helpers`/`queries`/`deliveries` 跨频道发送者支持与迁移/存储单测。
2. **T02（HTTP 与运行时投递）**：实现 `validate_caller_room_session`、`message_publish` / `message_publication_get` / `image_upload` 跨频道鉴权、多频道 `sourceChannelId` 消歧、同 `session_id` 自循环排除、`DeliveryRequest` 仅跨频道附带 `senderChannelId` 尾行元数据与 HTTP/Runtime 单测。
3. **T03（CLI / MCP / Skill 与系统提示，与 T04 并行）**：适配 `conflua-cli` 与 MCP 跨频道发布/查询/传图（可选 `source_channel_id`），更新 `catalog.json`、`CONFLUA_SYSTEM_PROMPT_APPEND`、`conflua` / `lead` Skill 落地「知会用户」规范，并补齐 CLI/MCP 契约测试。
4. **T04（前端极克制修复，与 T03 并行）**：扩展 `RoomMessage` 可选字段、修复 `MessageTimeline.vue` 发送者名兜底、在 `MessageRow.vue` / `MessageDetails.vue` 仅跨频道时克制展示来源频道并支持跳转，补齐组件单测。
5. **T05（独立验收与收口）**：基于真实 `git diff` 独立审查全部变更，运行全仓 `make check`、`make test`、`cargo test --workspace`、`git diff --check`，逐条核对 `A01`–`A08` 并产出验证文档 `docs/verification/20270101-cross-channel-delivery.md`。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：Rev 1，工作目录 `D:/SourceCodes/mywork/conflua`（分支 `develop @ d571d62c`），用户授权来自频道 `0SQ61NJM406A0` `seq:13`、`seq:17`、`seq:19`、`seq:20`。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | T1 | `docs/task/20270101-cross-channel-delivery/T01-storage-schema-and-domain.md` | 无 | 双库 `0009` 迁移、`Message` 领域扩展、存储层跨频道读写与单测（A01、A02） |
| T02 | T2 | `docs/task/20270101-cross-channel-delivery/T02-http-runtime-delivery-metadata.md` | T01 | HTTP 同 Room 跨频道鉴权/消歧/防循环、`image_upload` 放行与投递元数据 `senderChannelId`（A02、A03、A04） |
| T03 | T3 | `docs/task/20270101-cross-channel-delivery/T03-cli-mcp-skills-and-user-notice.md` | T02 | CLI/MCP 跨频道调用、系统提示与 `conflua`/`lead` Skill「知会用户」规范及契约测试（A05、A06） |
| T04 | T4 | `docs/task/20270101-cross-channel-delivery/T04-web-restrained-source-display.md` | T02 | 前端极克制修复（`senderName` 兜底 + 仅跨频道来源标注与跳转）及单测（A07） |
| T05 | T5 | `docs/task/20270101-cross-channel-delivery/T05-integration-verification.md` | T03、T04 | 独立 diff 审查、全仓门禁复验与终局验证报告（A01–A08） |

- 集成顺序与责任：`T01 → T02 → (T03 || T04) → T05`。`T01`–`T04` 由 `@实现` 按序推进（`T03` 与 `T04` 文件完全隔离，可连续或并行完成），每步自测后回报主责（`@产品`）复核真实 diff；全部完成后交 `@验收` 执行 `T05` 独立审查与全量门禁复验。

## Checks and review / 检查与审查记录

- **必跑检查入口**：
  - Rust：`cargo test -p conflua-domain -p conflua-storage -p conflua-runtimes -p conflua-http -p conflua-cli --locked`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo fmt --check`
  - Web：`pnpm --dir web run typecheck`、`pnpm --dir web run lint`、`pnpm --dir web run format`、`pnpm --dir web run test`
  - 全仓：`make check`、`make test`、`git diff --check`
- **提交纪律**：未经用户明确授权不执行 `git commit` / `git push`。
