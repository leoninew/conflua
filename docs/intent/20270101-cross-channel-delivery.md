# Intent / 意图：cross-channel-delivery

最后修改时间: 2027-01-01 22:25:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景与痛点**：
  - 在 Conflua 同项目（Room）多频道协作中，普通频道与 Git Worktree 频道拥有各自独立的 `workingPath`。出于底层 4 个智能体运行时（Codex / Antigravity / Grok / Claude）的 `cwd` 与沙箱隔离约束，成员会话严格绑定其所在频道的 `workingPath`，不允许跨目录移动或复绑。
  - 当前 `message_publish`、`message_publication_get`、`image_upload` 要求调用者会话必须已加入目标频道（否则返回 `404 session_not_joined`），导致主仓频道成员（如 `产品`）在新建子 Worktree 频道并拉起 `统筹` 后无法直接投递启动消息，只能让用户手工复制粘贴交接提示词；子 Worktree 成员遇口径歧义也无法直接向主仓频道成员回话。
- **目标**：
  - 在严格保持「每个成员会话继续锚定自身频道 `workingPath`、零破坏 Worktree 物理隔离」的前提下，新增**同项目（同 `room_id`）跨频道消息投递能力**（模型 A）：
    1. 同项目下任一活跃频道的会话成员，均可直接向同项目另一活跃频道发布消息并投递给目标频道成员/分组；
    2. 消息写入目标频道时间线并沿用目标频道既有投递队列、未读与只读归档保护，仅持久化并记录来源频道 `sender_channel_id`；
    3. **元数据与前端极克制修改**：同频道消息的 JSON、投递尾行元数据与界面展示 100% 保持原样；仅在跨频道（`sender_channel_id != channel_id`）时附带来源频道元数据，并对前端做最小化兜底与克制来源展示；
    4. **大模型「知会用户」协作规范**：将投递作为底层能力原语开放，同时在 `conflua` / `lead` Skill、MCP 指令与系统提示中明确要求大模型通过 skill / CLI / MCP 执行跨频道投递时必须让用户知会。

## Scope / 范围

- **纳入本轮范围**：
  1. **数据库正向迁移与领域模型（SQLite + PostgreSQL 对称）**：
     - 新增 `0009_cross_channel_message_sender` 迁移：`messages` 表新增 `sender_channel_id`（非空，存量回填等于 `channel_id`），将 `publisher_id` 外键从 `(room_id, channel_id, publisher_id)` 调整为 `(room_id, sender_channel_id, publisher_id) REFERENCES members(room_id, channel_id, id)`；保留 `deliveries`、`message_mentions`、`message_recipients`、`message_group_mentions` 全部表结构与既有索引不变；
     - `conflua_domain::models::Message` 新增可选字段 `sender_channel_id`、`sender_channel_name`（`skip_serializing_if = "Option::is_none"`，**仅在 `sender_channel_id != channel_id` 时填充**，同频道消息序列化零新增字段）。
  2. **HTTP 接口与跨频道权限/防循环校验**：
     - `message_publish`、`message_publication_get`、`image_upload` 将调用者会话校验从「必须加入目标频道」放宽为「必须为目标频道**同一 `room_id`** 下至少一个活跃频道的成员」；跨项目调用与未加入会话仍拒绝（`404 session_not_joined`），目标归档频道仍只读拒写（`409 channel_archived`）；
     - 唯一性消歧：调用者会话在同项目仅加入 1 个活跃频道时自动解析 `sender_channel_id`；加入多个同项目活跃频道时支持显式传入 `sourceChannelId` / `source_channel_id` 消歧，未传且存在歧义时返回明确冲突错误（`409 ambiguous_source_channel`）；
     - 防自投递循环：排除与发送者绑定同一 `session_id` 的目标频道成员；若排除后无其他接收人返回既有错误码 `no_other_recipients`。
  3. **投递尾行元数据（仅跨频道时新增来源频道）**：
     - `DeliveryRequest` 新增可选 `sender_channel_id`（仅在 `sender_channel_id != channel_id` 时填充）；
     - 同频道投递尾行格式一字不改；跨频道投递在尾行元数据中新增 `senderChannelId:<源频道ID>`（位于 `sender:...` 与 `recipient:...` 之间）。
  4. **CLI / MCP 适配与大模型「知会用户」规范**：
     - `conflua-cli` 的 `message publish`、`message publication-get`、`image upload` 与 MCP `message_publish`、`message_publication_get`、`image_upload` 支持同项目跨频道调用及可选 `source_channel_id`（保留 `GET /channel/{channel_id}/session/{sid}/member` 既有单频道语义不破坏）；
     - 更新 `plugins/conflua/skills/conflua/SKILL.md`、`plugins/conflua/skills/lead/SKILL.md`、`crates/conflua-cli/src/mcp/catalog.json`（`instructions` 与工具描述）及 `crates/conflua-runtimes/src/traits.rs`（`CONFLUA_SYSTEM_PROMPT_APPEND`），明确说明跨频道投递能力与元数据格式，并强制约定：**大模型通过 skill / CLI / MCP 执行跨频道消息投递时必须让用户知会**（向 `@用户` 同步目标频道、接收人、消息 `#seq` 与投递摘要，严禁静默串联或无意义跨频道“收到”循环）。
  5. **前端极克制修复（`web/`）**：
     - 仅在 `web/src/services/roomApi.ts` 为 `RoomMessage` 补充可选 `senderChannelId?` / `senderChannelName?`；
     - 修复 `MessageTimeline.vue` 发送者名称兜底优先取 `message.senderName || message.senderId`（对齐 `MessageDetails.vue`，避免跨频道发送者裸露原始 TSID）；
     - 仅当 `message.senderChannelId && message.senderChannelId !== channelId` 时，在 `MessageRow.vue` 消息头发送者旁与 `MessageDetails.vue` 详情中极克制地展示来源频道（支持点击跳转至源频道）；同频道消息像素级零变化。
- **明确不纳入范围**：
  - 不打破 `session.cwd == channel.workingPath` 的成员绑定与迁移硬约束；
  - 不允许跨项目（跨 `room_id`）消息投递；
  - 不在前端新增人类跨频道 `@` 选择器、消息转发弹窗或修改 `RoomComposer`；
  - 不引入跨频道引用回复（`reply_to_message_seq` / `reply_to_message_id` 仍限定在目标频道内）；
  - 不改动成员工作目录与 Worktree 删除清理策略。

## Acceptance criteria / 验收标准

- **A01（双库 0009 迁移与存量兼容）**：SQLite 与 PostgreSQL 均支持空库新建与从 `0008` 无损增量升级至 `0009`；存量消息自动回填 `sender_channel_id = channel_id`，SQLite 外键完整性校验（`PRAGMA foreign_key_check`）与全部既有索引完整保留；`messages` 外键正确约束 `(room_id, sender_channel_id, publisher_id)`。
- **A02（同项目跨频道发布与幂等回溯）**：频道 `C1` 的活跃 Agent 会话可向同 Room 活跃频道 `C2` 调用 `message_publish` 投递给 `C2` 成员/分组，消息按 `C2` 序号落盘并进入 `C2` 投递队列；重复携带相同 `publication_id` 可幂等返回原消息，且 `message_publication_get` 可正常找回；跨 Room 调用报 `404 session_not_joined`，向已归档目标频道发布报 `409 channel_archived`。
- **A03（多频道消歧、自循环防护与带图跨频道）**：同一会话加入同 Room 多个活跃频道时，未传 `source_channel_id` 跨频道发布返回 `409 ambiguous_source_channel`，显式传 `source_channel_id` 后成功；目标频道含绑定同一 `session_id` 的成员时自动排除防自投递；同 Room 跨频道 `image_upload` 正常上传并可随消息投递。
- **A04（投递元数据与 JSON 极克制约束）**：同频道消息的 API JSON 不包含 `senderChannelId`/`senderChannelName`，投递尾行元数据与现状完全逐字节一致；跨频道消息的 API JSON 携带 `senderChannelId`（及 `senderChannelName`），投递尾行元数据新增 `senderChannelId:<C1>` 且仅在跨频道时出现。
- **A05（CLI / MCP 跨频道闭环）**：通过 `conflua message publish` / `publication-get` / `image upload` 与对应 MCP 工具可端到端完成同项目跨频道投递与找回，不触发客户端提前报 `session_not_joined`；原有单频道 `get_session_member` 与全部契约测试零回归。
- **A06（Skill / MCP / 系统提示「知会用户」规范）**：`plugins/conflua/skills/{conflua,lead}/SKILL.md`、`crates/conflua-cli/src/mcp/catalog.json` 与 `CONFLUA_SYSTEM_PROMPT_APPEND` 均清晰记录跨频道投递能力、`senderChannelId` 元数据格式，以及大模型跨频道投递必须让 `@用户` 知会的明确规范。
- **A07（前端极克制修复与同频道零回归）**：跨频道消息在时间线与详情中正确显示发送者姓名（不裸露 ID）与克制的来源频道标记（可点击跳转）；同频道消息渲染、成员操作菜单与输入框 100% 零变化。
- **A08（全仓质量门禁全绿）**：`make check`、`make test`（含 Rust `conflua-storage` / `conflua-runtimes` / `conflua-http` / `conflua-cli` 单测与 Web 全量单测）及 `git diff --check` 全部通过。

## Workload and decomposition / 工作量与拆分

- 本变更横跨 **双库迁移与存储层**、**HTTP 鉴权与运行时投递元数据**、**CLI / MCP 与插件 Skill 规范** 以及 **前端极克制展示修复** 4 个职责清晰、文件边界隔离的模块，拆分为 **5 个子任务（`T01`–`T05`）** 按依赖推进（`T03` 与 `T04` 可在 `T02` 完成后并行），并在 `T05` 完成独立审查与全仓门禁收口。

## Questions and decisions / 未决问题与决定

无未决项，全部关键口径已与用户确认（频道 `0SQ61NJM406A0` `seq:13`–`seq:19`）：

- **D01（选用模型 A）**：消息写入目标频道时间线并走目标频道投递队列，通过 `messages.sender_channel_id` 记录来源频道，严守成员 `session.cwd == channel.workingPath` 物理隔离。
- **D02（元数据仅跨频道增补）**：同频道消息 API JSON 与投递尾行元数据保持 100% 原样，仅在 `sender_channel_id != channel_id` 时附带 `senderChannelId`。
- **D03（前端极克制）**：不做前端跨频道发送/转发交互，仅修复 `MessageTimeline.vue` 发送者名兜底并在跨频道时克制展示来源频道。
- **D04（底层开放能力 + 大模型侧知会用户）**：底层提供干净的同 Room 跨频道投递能力；大模型通过 skill / CLI / MCP 调用该能力时，通过规范约束必须向 `@用户` 知会。

## Risks and review / 风险与审查记录

- **风险**：
  1. **SQLite 重建 `messages` 表时的外键约束**：`deliveries`、`message_mentions`、`message_recipients`、`message_group_mentions` 均引用 `messages`，在 SQLite `PRAGMA foreign_keys = ON` 事务内直接 `DROP TABLE messages` 会失败；须在 `migrate_sqlite` 中于事务外切换 `PRAGMA foreign_keys = OFF`，并在提交前执行 `PRAGMA foreign_key_check` 后恢复开启。
  2. **PostgreSQL 旧外键约束名差异**：存量 PG 库可能由早期 Alembic 或 `0001_baseline` 创建，外键名未必固定；`0009` PG 迁移应动态定位引用 `members(room_id, channel_id, id)` 且列包含 `channel_id, publisher_id` 的约束名删除后再建新外键，并确认 `split_sql_statements` 正确支持块语句。
  3. **跨频道消息在原发送者被删或来源频道被删/归档时的名称回退**：`hydrate_messages` 与 `deliveries` 查发送者名时按 `(room_id, sender_channel_id, publisher_id)` 查询（忽略 `is_deleted`），来源频道名按 `(room_id, sender_channel_id)` 查询（包含归档/软删频道），确保历史消息永不丢失发送者与来源频道显示。
- **授权来源**：频道 `0SQ61NJM406A0` `seq:13`、`seq:15`–`seq:17`、`seq:19`（用户拍板模型 A、元数据/前端极克制修改、知会用户要求，并指示在当前频道用 `/conflua:flow` 记录意图和拆分任务）。
