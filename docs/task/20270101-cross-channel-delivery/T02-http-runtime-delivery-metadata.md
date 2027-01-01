# Task / 子任务 T02：http-runtime-delivery-metadata

最后修改时间: 2027-01-01 22:25:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20270101-cross-channel-delivery.md`、`docs/plan/20270101-cross-channel-delivery.md`（Rev 1，对应频道任务 `T2`）
- **交付目标与验收**：打通 HTTP 层同 Room 跨频道 `message_publish`、`message_publication_get`、`image_upload` 鉴权与消歧、自投递防循环，并在运行时投递尾行元数据中**仅跨频道时**附带 `senderChannelId`，满足验收 `A02`、`A03`、`A04`。
- **可写范围与前置依赖**：
  - 前置依赖：T01
  - 可写文件边界：
    - `crates/conflua-runtimes/src/traits.rs`
    - `crates/conflua-http/src/error.rs`
    - `crates/conflua-http/src/routes/messages/**`
    - `crates/conflua-http/src/routes/misc.rs`
    - `crates/conflua-http/src/runtime_adapter/delivery.rs`
    - `crates/conflua-http/tests/**`
- **实施步骤与检查入口**：
  1. 在 `crates/conflua-runtimes/src/traits.rs` 的 `DeliveryRequest` 新增 `#[serde(default, skip_serializing_if = "Option::is_none")] pub sender_channel_id: Option<String>`：
     - 调整 `render_text_with_skill_prefix`：当 `sender_channel_id` 为 `Some(src)` 且 `src != self.channel_id` 时，在 `sender:...` 后插入 `senderChannelId:{src}`；否则尾行格式 100% 保持原样。补充单测覆盖同频道与跨频道格式。
  2. 在 `crates/conflua-http/src/error.rs` 新增 `validate_caller_room_session`（保留 `validate_caller_session` 不变供同频道接口及 `get_session_member` 继续使用）：
     - 若 `X-Conflua-Session-Id` 为空/缺失返回 `Ok(None)`；
     - 优先命中目标频道 `target_channel_id` 且与 `source_channel_id`（若提供）一致；
     - 否则在同 `room_id` 所有活跃频道中查找绑定该 `session_id` 的活跃成员：
       - 若显式传入 `source_channel_id`，校验该频道属于同 `room_id`、处于 `active` 状态且包含该会话成员，否则返回 `404 session_not_joined`（或归档/非法源频道错误）；
       - 若未传 `source_channel_id`：0 个命中返回 `404 session_not_joined`；唯一 1 个命中自动返回 `(source_channel_id, member)`；多个命中返回 `409 ambiguous_source_channel`；
     - 延续对外部非托管会话 `external_sessions.mark_seen` / `touch_member_external_seen` 的活跃记录。
  3. 更新 `crates/conflua-http/src/routes/messages/{publish,query}.rs`：
     - `PublishMessageBody` 增加可选 `source_channel_id`（alias `sourceChannelId`）；`get_publication_human`/`member` 查询参数支持可选 `source_channel_id`；
     - 当 `POST /channel/{channel_id}/message` 携带 `X-Conflua-Session-Id` 时，按 `validate_caller_room_session` 解析发送者与 `sender_channel_id`；不带 session header 时继续按人类成员发送；
     - `POST /channel/{channel_id}/member/{member_id}/message` 与 `GET /channel/{channel_id}/member/{member_id}/publication/{publication_id}` 支持目标频道外、同 Room 活跃频道内的 `member_id`（若携带 session header 须与该 `member_id` 所属会话匹配）；
     - 构建 `recipient_ids` 时排除 `m.id == sender.id` 以及 `sender.session_id.is_some() && m.session_id == sender.session_id`（防同会话跨频道自投递循环）；
     - 仅当 `sender_channel_id != ch.id` 时填充 `message.sender_channel_id` 与 `message.sender_channel_name`。
  4. 更新 `crates/conflua-http/src/routes/misc.rs` 中 `upload_image` 使用同 Room 活跃会话校验（跨 Room 仍拒绝，归档目标频道仍拒绝）。
  5. 更新 `crates/conflua-http/src/runtime_adapter/delivery.rs` 将存储层 `ClaimedDeliveryRecord.sender_channel_id`（仅跨频道非空）透传到 `DeliveryRequest.sender_channel_id`。
  6. 补齐 HTTP 与运行时单元测试：同 Room 跨频道发布/幂等重放/回溯、跨 Room 404、归档目标 409、多频道无 `source_channel_id` 409 及带 `source_channel_id` 成功、同 `session_id` 自循环排除、跨频道传图、同频道 vs 跨频道 JSON & 尾行元数据核验。
  7. 必跑检查：`cargo test -p conflua-runtimes -p conflua-http --locked`、`cargo clippy -p conflua-runtimes -p conflua-http --all-targets -- -D warnings`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua`（分支 `develop @ d571d62c`，基于已完成的 `T01`，未执行 `git commit`）
- 实际变更文件：
  - 运行时投递元数据：
    - `crates/conflua-runtimes/src/traits.rs`：`DeliveryRequest` 新增 `#[serde(default, skip_serializing_if = "Option::is_none")] pub sender_channel_id: Option<String>`；`render_text_with_skill_prefix` 仅当 `sender_channel_id` 为 `Some(src)` 且 `!src.is_empty() && src != self.channel_id` 时在 `sender:...` 后插入 `senderChannelId:{src}`（位于 `sender:...` 与 `recipient:...` 之间）；补齐同频道（`None` / `Some(ch1)`）、跨频道、跨频道+`referMessageSeq` 及空正文单测。
    - 既有 `DeliveryRequest` 测试字面量补齐 `sender_channel_id: None`：`crates/conflua-runtimes/src/{manager/tests.rs,codex/adapter/tests.rs,acp/adapter/tests.rs,dispatch/scheduler.rs}`。
  - HTTP 跨频道鉴权与辅助：
    - `crates/conflua-http/src/error.rs`：保留 `validate_caller_session` 既有单频道语义不变；抽取 `extract_caller_session_id` / `mark_caller_external_seen` / `normalize_source_channel_id` / `source_channel_mismatch_error`，新增：
      - `validate_caller_room_session`（无/空 header 返 `Ok(None)`；显式 `source_channel_id` 拒 `\0`/空串 `422`，同 Room 归档源返 `409 channel_archived`，否则 `404 session_not_joined`；未传时优先目标频道，0 命中 `404 session_not_joined`，1 命中自动采用，>=2 命中 `409 ambiguous_source_channel` 并附 `details.candidates`）；
      - `validate_caller_room_session_any`（供 `upload_image` 使用，同 Room 有任意活跃频道成员即放行，不触发 `ambiguous_source_channel`）；
      - `resolve_caller_room_session_member`（供 `/member/{member_id}/...` 使用，按 `member_id` 与可选 `source_channel_id` 唯一消歧，跨会话/人冒用返 `403 member_session_mismatch`，无此成员返 `404 member_not_found`，未入 Room 返 `404 session_not_joined`）。
      - 所有解析出的外部非托管会话活跃记录均写入源频道 `(room_id, resolved.channel_id, resolved.member.id)`。
  - 消息发布、查询、传图与投递适配器：
    - `crates/conflua-http/src/routes/messages/mod.rs`：抽取共享 `resolve_message_sender` 供 `publish.rs` 与 `query.rs` 复用（无 session header 时保持人类成员或同 Room `member_id` 查找）。
    - `crates/conflua-http/src/routes/messages/publish.rs`：`PublishMessageBody` 新增 `#[serde(default, alias = "source_channel_id")] source_channel_id: Option<String>`；`publish_internal` 使用 `resolve_message_sender`、排除 `m.id == sender.id` 及大小写不敏感相等的 `sender.session_id == m.session_id` 目标（防自循环，无剩余返 `422 no_other_recipients`）；仅在 `sender_channel_id != ch.id` 时填充 `Message.sender_channel_id`/`sender_channel_name`。
    - `crates/conflua-http/src/routes/messages/query.rs`：`GET publication` 通过 `RawQuery` 支持 `sourceChannelId` / `source_channel_id`（冲突/空白/`\0` 返 `422`），使用 `resolve_message_sender`，且不加 `ch.require_active()` 保留归档目标频道只读查询。
    - `crates/conflua-http/src/routes/misc.rs`：`upload_image` 改为 `validate_caller_room_session_any`（`read_image` 保持不变）。
    - `crates/conflua-http/src/runtime_adapter/delivery.rs`：`ClaimedDeliveryRow.sender_channel_id` 透传至 `DeliveryRequest.sender_channel_id`。
  - 新增单测：
    - `crates/conflua-http/src/routes/messages/tests.rs`：既有 4 处 `PublishMessageBody` 补齐 `source_channel_id: None`；新增 `cross_channel_publish_publication_image_disambiguation_and_loop_guard`（使用 `new_tsid()` 覆盖单频道跨频道发布/幂等重放/`GET publication`/源频道 external seen 落盘、既有 `get_session_member` 单频道 404 不变、跨 Room 404、归档目标与归档源频道 409、多频道目标优先/无参 `409 ambiguous_source_channel`+`details.candidates`/空白 422/snake_case 与 camelCase 消歧、`/member/{id}` 唯一消歧/`403 member_session_mismatch`/`404 member_not_found`、同 `session_id` 单人/分组自循环防护、归档目标只读 `GET publication` 200、单/多频道跨频道 PNG 上传 201 与归档 409/跨 Room 404）。
    - `crates/conflua-http/src/runtime_adapter/tests.rs`：补齐同频道 `sender_channel_id: None` 断言，新增 `storage_delivery_coordinator_forwards_cross_channel_sender_channel_id` 验证透传及 `render_text()` 尾行 `senderChannelId:c1`。
- 偏差记录：
  - 为补齐 `DeliveryRequest` 新增字段字面量，同步修改了 `crates/conflua-runtimes/src/{manager/tests.rs,codex/adapter/tests.rs,acp/adapter/tests.rs,dispatch/scheduler.rs}` 与 `crates/conflua-http/src/runtime_adapter/tests.rs`。
  - 复用 `resolve_message_sender` 时一并更新了 `crates/conflua-http/src/routes/messages/mod.rs`（原边界 `routes/messages/**` 已涵盖）。
- 检查结果：
  - `cargo fmt --check`：通过
  - `cargo test -p conflua-runtimes -p conflua-http --locked`：通过（`conflua-http` lib 73/73、`external_session_and_guards` 2/2、`http_boundaries_and_static` 5/5、`protocol_and_lifecycle` 6/6；`conflua-runtimes` lib 101/101）
  - `cargo clippy -p conflua-runtimes -p conflua-http --all-targets -- -D warnings`：通过（0 warnings）
  - `cargo check --workspace --all-targets --locked`：通过
  - `git diff --check`：通过
- 风险与阻塞：无
