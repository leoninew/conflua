# Task / 子任务 T01：domain-and-dual-db-storage

最后修改时间: 2026-12-28 11:22:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[20261228-rust-core-server.md](../../intent/20261228-rust-core-server.md)、[20261228-rust-core-server.md](../../plan/20261228-rust-core-server.md)（修订 1）。
- 交付目标与验收：在 `crates/conflua-domain` 与 `crates/conflua-storage` 中 100% 复刻核心领域模型、TSID、完整 16 表 SQLite + PostgreSQL 双库仓储（含旧库直开、高级消息筛选、任务 DAG 环检测）、`preferences.json`/`ui_order.json` 与本地图片存储（`image` crate 校验），满足 `A01`。
- 可写范围与前置依赖：无前置依赖。可写路径严格限定为：
  - `crates/conflua-domain/**`
  - `crates/conflua-storage/**`
  - 本任务文档。
  - **严禁触碰**：`Cargo.toml`、`Cargo.lock`（共享依赖已预置）、`crates/conflua-{workspace,desktop-host,http,server,cli}/**`、`tests/**`、`src/conflua/**`、`web/**`、`desktop/**`。
- 实施步骤与检查入口：
  1. 核对 `src/conflua/domain/rooms/**`、`application/{dto,errors,images}/**`、`infrastructure/persistence/**`、`infrastructure/{preferences,ui_order,images}/**`：
     - `conflua-domain`：13 字符 Crockford Base32 TSID 生成器（对齐 `tsidpy` 与 `tsid_node` 0..1023）、完整领域结构体与校验（房间/频道/成员/分组/会话/消息/投递/任务 DAG/偏好/UI 排序）、统一 `DomainError` 与 HTTP 状态码/错误码映射、Markdown 外链图片校验与重写（`message_text.py`）；
     - `conflua-storage`：完整 SQLite + PostgreSQL 双库仓储实现（`RoomRepo`、`ChannelRepo`、`SessionRepo`、`MemberRepo`、`MemberGroupRepo`、`MessageRepo` 含高级过滤与分页、`DeliveryRepo`、`TaskRepo` 含 DAG 依赖环检测、`EventRepo`、`ContextQueryRepo`），支持事务 UoW 与 PostgreSQL schema-per-tenant + keepalive 配置；
     - 本地文件存储：`PreferencesStore`（保留未知旧字段容错）、`UiOrderStore`、`LocalImageStore`（用 `image` crate 校验真实图片格式与尺寸、防路径穿越）。
  2. 编写充分的 Rust 单元测试：覆盖 TSID 格式/排序、SQLite 完整 CRUD/唯一约束/外键/消息高级检索/任务 DAG 环检测/旧版 `conflua.db` 直开兼容、`preferences.json` 未知字段保留、`LocalImageStore` 合法与畸形图片校验。
  3. 必跑检查：`cargo fmt --all --check`、`cargo clippy -p conflua-domain -p conflua-storage --all-targets -- -D warnings`、`cargo test -p conflua-domain -p conflua-storage --locked`、`git diff --check`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`conflua-pure-rust`（分支 `conflua/pure-rust`，基线 `2bac52f1`）。
- 实际变更与偏差：
  - **未触碰**根 `Cargo.toml`、`Cargo.lock` 及任何其他 crate。
  - `crates/conflua-domain`（仅引用根 workspace 预置 `chrono`、`getrandom`、`regex`）：
    - `tsid.rs`：标准 13 字符 Crockford Base32 TSID 生成器（对齐 `tsidpy`：`2020-01-01` epoch、10-bit `node` `0..=1023`、12-bit 单调计数 + 随机起种）、`is_tsid` / `require_tsid` / `encode_tsid` / `decode_tsid` / `TsidSource` / `new_tsid`。
    - `domain_error.rs`：统一 `DomainError` / `DomainErrorKind`（404/409/422/403/503/500），`to_http_body(request_id)` 输出 Python 精确信封 `{"code","error","requestId",...extra}`。
    - `models.rs`：完整核心领域模型（`Room`、`Channel`、`Session`、`MemberGroup`、`Member`、`Message`、`CapabilityReference`、`MessageGroupMention`、`Delivery`、`Task`、`RoomEvent`、`MemberContextQuery`、`StoredImage`），含 `Channel` 状态校验、`Member` 约束、`Delivery` steer/prompt 不变量校验、`Task` 状态计时与 Kahn 拓扑排序 DAG 环检测（`task_parent_cycle`/`task_parent_not_found`/`task_dependency_not_found`/`task_dependency_cycle`）、分组环检测与子树展开。
    - `preferences.rs`：`StoredPreferences` / `AgentPreferences` / `StoredAgentsPreferences` / `StoredRemoteAccessPreferences`（均带 `#[serde(flatten)] extra` 保留未知旧字段）。
    - `ui_order.rs`：`UiOrder` / `UpdateUiOrder` / `parse_stored_ui_order`（宽松清洗、控制字符过滤、去重与上限裁剪）。
    - `markdown.rs`：代码块感知的 `inline_images`、`rewrite_managed_images` 与 `rewrite_external_https_images`（仅重写 `https://` 外链）。
  - `crates/conflua-storage`（仅引用根 workspace 预置 `chrono`、`conflua-domain`、`getrandom`、`hex`、`image`）：
    - `pool.rs`：新增 `PostgresPoolConfig` 与 `open_postgres_pool_with_config`（`after_connect` `SET search_path TO "<schema>"`、keepalive `max_lifetime`/`idle_timeout`/`acquire_timeout`）。
    - `repo/mod.rs`：`Storage`、`UnitOfWork`（SQLite/PG 单事务）、`MessageFilter`、`map_sqlx_error`（SQLite UNIQUE/FK/BUSY 与 PG `23505`/`23503`/`55P03` 映射为 `DomainError`）。
    - `repo/{rooms,messages,tasks}.rs`：完整 16 张表 SQLite + PostgreSQL 双库仓储实现（含原子消息+mentions/group_mentions/recipients/deliveries 写入、`LIKE ... ESCAPE '\'` 字面关键词/成员/`before_seq`/`after_seq`/`since`/`until` 高级检索、任务 DAG 环校验与删除子任务上移、`room_events`、`member_context_queries` + `member_context_messages`）。
    - `files/{mod,preferences,ui_order,images}.rs`：原子写工具（temp + `sync_all` + rename）、`PreferencesStore`（保留未知旧字段、坏 JSON 回退默认）、`UiOrderStore`、`LocalImageStore`（`image` crate 校验合法 PNG/JPEG/GIF/WebP 格式与非零/≤16384 尺寸、解码内存上限、字节上限、TSID 与 `img-<hex32>` 防路径穿越）。
  - 偏差说明：`uuid` 根依赖未启用 `v4`，`files/mod.rs` 复用根 workspace 既有 `getrandom` + `hex` 生成 32 位十六进制随机 ID，零 `Cargo.lock` 变动。
- 检查结果：
  - `cargo fmt -p conflua-domain -p conflua-storage --check`：通过（exit 0）。
  - `cargo clippy -p conflua-domain -p conflua-storage --all-targets -- -D warnings`：通过（exit 0）。
  - `cargo test -p conflua-domain -p conflua-storage --locked`：通过（exit 0；共 34 passed / 0 failed：`conflua-domain` 18、`conflua-storage` unit 14、`storage_integration` 2）。
  - `git diff --check`：通过（exit 0）。
- 风险与阻塞：
  - PostgreSQL 在线连接池与 SQL 执行路径已完整实现并通过编译与 SQL/schema 单测，本机无运行中 PostgreSQL 实例，实库联调待后续 CI/环境补测。
  - 供 `T14` 装配直接消费；`conflua-domain` 与 `conflua-storage` 公共 API 已就绪。
