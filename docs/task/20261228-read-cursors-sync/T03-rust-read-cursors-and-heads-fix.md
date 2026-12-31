# Task / 子任务 T03：rust-read-cursors-and-heads-fix

最后修改时间: 2026-12-29 00:16:30

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：`docs/intent/20261228-read-cursors-sync.md`、`docs/plan/20261228-read-cursors-sync.md`（第二阶段 `conflua/pure-rust`，频道父任务 `T4` / `0SNXXQGDM0FRV`，子任务 `T5`）
- 交付目标与验收：
  - **Rust 版 `read-cursors.json` 持久化与 HTTP 契约对齐**（与 `develop` Python 版 100% 一致）：
    - `crates/conflua-domain/src/read_cursors.rs`（导出至 `lib.rs`）：定义 `READ_CURSORS_VERSION = 1`、`MAX_READ_CURSOR_UPDATES = 2000`、`MAX_READ_CURSOR_ROOMS = 2000`、`MAX_READ_CURSOR_CHANNELS_PER_ROOM = 2000`、`MAX_ID_LENGTH = 256`、`ReadCursors`、`ReadCursorUpdate`、`UpdateReadCursors`、`UpdatedReadCursors`、`parse_stored_read_cursors` 与严格输入校验（拒绝未知字段、空列表/超 2000 项、空白或超 256 字符或含控制字符 `< 32 || == 127` 的 ID、负数或非严格整数 `seenSeq`）。
    - `crates/conflua-storage/src/files/read_cursors.rs`（导出至 `files/mod.rs` 与 `lib.rs`）：实现 `ReadCursorsStore`（参照 `UiOrderStore` + Python `FileReadCursorsStore`，复用 `atomic_write_bytes`），区分 `missing` / `corrupt` / `valid` 状态：
      - 缺失文件 `load()` 返回未初始化空对象且不创建文件；
      - 损坏 JSON / 非法 UTF-8 / 非对象根记 `tracing::warn!` 并降级返回空状态，**读取/初始化绝不覆写损坏原文件**，磁盘 I/O 错误返回 `DomainError::unavailable("read_cursors_read_failed", ...)`；
      - `ensure_initialized` / `attach_seen_seqs`：首次缺失文件自动以 `latest_seq > 0` 建基线并持久化 `initialized: true`（空列表亦落盘 `initialized: true`）；损坏文件不覆写且本次返回 `seen_seq = latest_seq`；首次落盘失败记 warning 降级返回 `latest_seq` 不阻断接口；
      - `update`：按请求顺序去重聚合最大值，单调递增合并 `effective = max(existing, incoming)`，仅当 `!stored.initialized` 或存在严格增大项时原子落盘（写失败返回 `read_cursors_save_failed` 503），并维持房间/频道容量上限。
    - `crates/conflua-http/src/state.rs`：`AppState` 挂载 `pub read_cursors: Arc<ReadCursorsStore>`（路径 `config.user_root.join("read-cursors.json")`，与 `ui_order` 同目录）。
    - `crates/conflua-http/src/routes/rooms.rs`：
      - `GET /api/channel/message-heads` 合并返回 `seenSeq` 并输出真实 `x-conflua-active-agents`（`"1"` / `"0"`）；
      - 新增 `PATCH /api/channel/read-cursors`（严格校验返回 422 `validation_error`，写失败返回 503 `read_cursors_save_failed`，与 `PATCH /api/channel/{channel_id}` 无路由冲突）。
  - **修复 Rust `list_channel_message_heads` 既有 3 处回归（SQLite + PostgreSQL 双库）**：
    - 在 `crates/conflua-storage/src/repo/messages.rs` 新增 `list_channel_message_heads_summary(&self) -> Result<(Vec<(String, String, i64)>, bool), DomainError>`（并更新 `list_channel_message_heads` 复用它）：
      1. 仅统计**未删除房间**且**未删除、`status = 'active'` 的活跃频道**，使用 `LEFT JOIN messages` 确保无消息的空活跃频道同样返回 `latest_seq = 0`，并按 `c.room_id, c.is_default DESC, c.created_at, c.id` 排序；
      2. 排除频道内活跃人类成员（`kind = 'human' AND is_deleted = 0`）发布的消息，仅统计非本人（Agent）未删除消息的最大 `seq`；
      3. 真实查询活跃房间 + 活跃频道下是否存在 `kind = 'agent' AND is_deleted = 0 AND session_id IS NOT NULL AND presence IN ('available', 'busy')` 成员，供 `X-Conflua-Active-Agents` 响应头使用（不再硬编码 `"0"`）。
- 可写范围与前置依赖：
  - 当前分支 `conflua/pure-rust` 工作区已应用来自 `develop`（`6e6b53a6`）的 Python、Web 与 Flow 文档改动（未暂存）；**请勿修改 `src/**`、`tests/**`、`web/**`**。
  - 仅修改 `crates/**` 与本任务文档的交付章节。
- 实施步骤与检查入口：
  1. 实现 `crates/conflua-domain/src/read_cursors.rs` 与单测。
  2. 实现 `crates/conflua-storage/src/files/read_cursors.rs` 与单测，并修复 `crates/conflua-storage/src/repo/messages.rs` 的 SQLite + PostgreSQL `list_channel_message_heads_summary` 查询及补充 `crates/conflua-storage/tests/storage_integration.rs` 回归测试。
  3. 接线 `crates/conflua-http/src/state.rs` 与 `crates/conflua-http/src/routes/rooms.rs`，并补充 HTTP 集成测试覆盖 `GET /api/channel/message-heads`（首次基线、`seenSeq`、坏文件不覆写、实时 `x-conflua-active-agents`）与 `PATCH /api/channel/read-cursors`（200 单调合并、422 校验、503 写失败、不与 `PATCH /api/channel/{channel_id}` 冲突）。
  4. 必跑检查：
     - `cargo fmt --all --check`
     - `cargo clippy --workspace --all-targets -- -D warnings`
     - `cargo test --workspace --locked`

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`/Users/hui/Documents/SourceCodes/conflua`，分支 `conflua/pure-rust`（基线 `387d2f96`），仅改动 `crates/**` 与本任务文档，未触碰 `src/**`、`tests/**`、`web/**`。
- 实际变更与偏差：
  - **Domain（`crates/conflua-domain`）**：
    - 新增 `crates/conflua-domain/src/read_cursors.rs` 并在 `crates/conflua-domain/src/lib.rs` 导出：定义 `READ_CURSORS_VERSION = 1`、`MAX_READ_CURSOR_UPDATES = 2000`、`MAX_READ_CURSOR_ROOMS = 2000`、`MAX_READ_CURSOR_CHANNELS_PER_ROOM = 2000`、`MAX_ID_LENGTH = 256`、`ReadCursors`、`ReadCursorUpdate`、`UpdateReadCursors`、`UpdatedReadCursors`、`parse_stored_read_cursors` 与严格输入校验（`#[serde(deny_unknown_fields)]`，支持 camelCase/snake_case 别名，`cursors` 1..2000 项，ID 去空白前拒绝控制字符 `< 32 || == 127` 且去空白后 1..256 字符，`seenSeq` 严格非负整数拒绝 bool/负数/浮点/字符串），附 3 项单测。
  - **Storage（`crates/conflua-storage`）**：
    - 新增 `crates/conflua-storage/src/files/read_cursors.rs` 并在 `files/mod.rs`、`lib.rs` 导出 `ReadCursorsStore`、`ReadCursorsLoadState`、`ReadCursorsSnapshot`、`ChannelMessageHeadWithSeen`：复用 `atomic_write_bytes`，区分 `Missing` / `Corrupt` / `Valid`，缺失不建文件、损坏 JSON/UTF-8/非对象根记 `tracing::warn!` 且读取/初始化不覆写原文件、磁盘读错误映射 503 `read_cursors_read_failed`、`ensure_initialized` / `attach_seen_seqs` 首次自动基线落盘失败降级返回 `latest_seq`、`update` 按请求顺序去重聚合最大值并仅在 `!initialized` 或严格增大时原子写盘（失败返回 503 `read_cursors_save_failed`），维持房间/频道容量上限，附 6 项单测。
    - 修改 `crates/conflua-storage/src/repo/messages.rs`：新增 `list_channel_message_heads_summary`（SQLite + PostgreSQL 双库同步修复）并让 `list_channel_message_heads` 复用它：仅查未删除房间 + 未删除且 `status = 'active'` 活跃频道、`LEFT JOIN messages` 保留空活跃频道 `latest_seq = 0` 并按 `c.room_id ASC, c.is_default DESC, c.created_at ASC, c.id ASC` 排序、排除频道内活跃 `human`（`kind = 'human' AND is_deleted = 0`）发布的消息，并真实查询活跃房间 + 活跃频道是否存在 `kind = 'agent' AND is_deleted = 0 AND session_id IS NOT NULL AND presence IN ('available', 'busy')` 成员。
    - 补充 `crates/conflua-storage/tests/storage_integration.rs`：`channel_message_heads_summary_filters_active_excludes_human_and_reports_active_agents` 回归集成测试。
  - **HTTP（`crates/conflua-http`）**：
    - 修改 `crates/conflua-http/src/state.rs`：`AppState` 挂载 `pub read_cursors: Arc<ReadCursorsStore>`（`config.user_root.join("read-cursors.json")`）。
    - 修改 `crates/conflua-http/src/routes/rooms.rs`：`GET /api/channel/message-heads` 接入 `list_channel_message_heads_summary` + `read_cursors.attach_seen_seqs` 返回 `seenSeq` 与真实 `x-conflua-active-agents`（`"1"` / `"0"`）；新增 `PATCH /api/channel/read-cursors`（200 `{"updated": [...]}`、422 `validation_error`、503 `read_cursors_save_failed`，与 `PATCH /api/channel/{channel_id}` 零冲突），并补充完整端到端 HTTP 集成测试 `message_heads_and_read_cursors_http_contract_end_to_end`。
  - 偏差：无。
- 检查结果：
  - `cargo fmt --all --check`：通过（0 差异）。
  - `cargo clippy --workspace --all-targets -- -D warnings`：通过（0 warnings）。
  - `cargo test --workspace --locked`：通过（全工作区 210 passed, 0 failed, 0 ignored）。
- 风险与阻塞：无（PostgreSQL 运行时用例受限于未注入 `CONFLUA_TEST_POSTGRES_URL` 按既定集成测试策略跳过在线执行，但 SQLite + PostgreSQL 双方言 SQL 均已编译并通过 `clippy` 及双库语法核对）。
