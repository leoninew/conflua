# Verification / 验证：rust-core-server

最后修改时间: 2026-12-28 11:46:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **基线与工作区**：`conflua-pure-rust`（分支 `conflua/pure-rust`，起始基线 `2bac52f1`），验收环境 `Darwin arm64`（`macOS-26.5.2-arm64-arm-64bit`），Rust 工具链 `rustc 1.98.1` / `cargo 1.98.1`，Python `3.12.10`。按约束未修改代码，未执行 `git commit` / `git push`。
- **真实 Diff 与红线审计（通过）**：
  - 业务目录 `git status --porcelain -- src/conflua web desktop/src migrations packaging` 返回空，确认 Python 生产代码、Web 前端、Tauri Rust 业务逻辑、SQL 迁移文件与打包定义**零改动**。
  - 全量文本扫描无私人绝对路径或密钥/凭据泄露；`scripts/version_calc.py` 已同步注册 4 个新 crate（`conflua-workspace`、`conflua-desktop-host`、`conflua-http`、`conflua-server`）。
- **关键安全实现抽查（通过）**：
  - [`crates/conflua-workspace/src/path_policy.rs`](../../crates/conflua-workspace/src/path_policy.rs)：拦截控制字符/NUL、绝对路径、Windows 盘符、`..` 穿越（422）与 `.git` 元数据（403）；`resolve_candidate` 对现存及缺失叶子均逐级向上 `canonicalize()` 阻断符号链接逃逸。
  - [`crates/conflua-http/src/desktop_routes.rs`](../../crates/conflua-http/src/desktop_routes.rs)：全部 21 条 `/local/desktop/*` 路由统一受四重守卫保护（loopback IP + 单一合法 loopback `Host` header + 全部 loopback `Origin` + 常量时间 `X-Conflua-Desktop-Token` 比对），`/local/desktop/events` SSE 正常推送 `: connected` 与 keepalive。
  - [`crates/conflua-storage/src/files/images.rs`](../../crates/conflua-storage/src/files/images.rs) & [`repo/messages.rs`](../../crates/conflua-storage/src/repo/messages.rs)：使用 `image` crate 魔数与真实解码校验（限 16384 宽高、128 MiB 解码内存、10 MiB 字节上限），TSID + `img-<hex32>` + `canonicalize` 防穿越；消息及其 mentions/group_mentions/recipients/deliveries 在单事务内原子落库。
  - [`crates/conflua-desktop-host/src/update/archive.rs`](../../crates/conflua-desktop-host/src/update/archive.rs)：SHA-256 校验、ZIP 绝对路径/盘符/`..` 穿越拦截、Windows/macOS 跨平台包体防混校验。

## Review remediation loop / 审查闭环记录

- **已修复并二轮独立复验通过（Closed）**：
  1. **P1-1（阻塞，`GET /api/channel/{channel_id}/message` 排序倒置）**：首轮旧库直开实测检出 [`crates/conflua-http/src/routes/messages.rs`](../../crates/conflua-http/src/routes/messages.rs) 原第 100 行 `rows.reverse()` 截断后未翻回升序，导致同页多消息按降序返回（Python 为升序）。现已抽离 `paginate_ascending_window(&mut rows, limit)` 从头部 `drain` 多余最旧行并取 `rows.first().map(|m| m.seq)` 作为 `nextBeforeSeq`，严格保持页内升序（旧 → 新）。二轮旧库实测 3 条消息 `limit=2` 确认 Rust 与 Python 均精确返回 `[(2, 'msg-from-python-2'), (3, 'msg-from-rust-server-3')]`、`hasMore=True`、`nextBeforeSeq=2`，翻上一页 `before_seq=2` 返回 `[(1, 'msg-from-python-1')]`、`hasMore=False`。
  2. **P2-1（`since` / `until` 透传）**：`MessageListQuery` 已补齐 `since` / `until: Option<DateTime<Utc>>` 并透传至 `conflua_storage::MessageFilter`。
  3. **P2-3（回归单测与多消息契约断言）**：`conflua-http` 新增 `paginate_ascending_window_keeps_chronological_order_and_cursor` 单测（workspace 总单测升至 **133 passed**）；`tests/contract/test_core_server_parity.py` 补齐同页 `limit=2` 升序断言（`[msg1_seq, msg2_seq]`）并双端复验通过。
- **剩余非阻塞 P2 观察项（1 项，排入 Stage 4 前）**：
  - **并发发消息 `seq` 分配竞态**（[`crates/conflua-http/src/routes/messages.rs`](../../crates/conflua-http/src/routes/messages.rs)）：`next_message_seq` 与 `insert_message` 跨事务，高并发同频道写消息时可能撞上 `UNIQUE(room_id, channel_id, seq)` 冲突；建议在 Stage 4 多 Agent 并发推流前并入单事务或加唯一键重试。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | **通过（PG 在线待补测）** | Python 创建的真实 SQLite `conflua.db`（含房间/频道/成员/会话/2 消息/2 任务 DAG）由无头 `target/release/conflua-server` 零迁移破坏直接打开、读取并追加写入第 3 条消息、第 3 条任务与 `done` 状态时间戳；切回 Python 服务端全部 3 消息与 3 任务无损读出，`alembic_version` 严格保持单行 `sqlite_channel_base_branch_20261215`。PostgreSQL 在线连接池与迁移待 PG 环境补测。 |
| A02 | **通过** | 三维黑盒契约 19/19 全部通过（Py→Py `25.34s`、Rust→Py `9.04s`、Rust→Rust 二轮复验 `5.47s`），涵盖 `/api/app` + `X-Request-Id`、房间/频道/成员/分组 CRUD 与 404/409/422 错误信封、消息发布/引用/同页升序分页/关键词+成员检索、任务 DAG 409 环检测与状态时间戳、SSE 连通、偏好/UI 排序、本地 PNG 上传与读取、`workspace_files` 读写与 Git changes/diff。 |
| A03 | **通过（macOS 实测；Windows 待补测）** | 21 条 `/local/desktop/*` 路由均已接入四重守卫，`conflua-desktop-host` 25 项单元/集成测试（含窗口状态、单实例锁、`image` 托盘角标 PNG 渲染、更新器断点续传/SHA-256/防混防穿越 ZIP/脚本生成）全绿；D02 `ready` / 四重守卫 / HTTP shutdown / stdin EOF / SSE `/local/desktop/events` 在 Rust 服务端全部黑盒通过。 |
| A04 | **通过** | `conflua-workspace` 6 项单测与黑盒契约验证 `../outside` 返回 422 `workspace_path_invalid`、`.git/config` 返回 403 `workspace_path_forbidden`、符号链接现存与缺失叶子逃逸拦截；`LocalImageStore` 校验魔数/解码/尺寸与防路径穿越；配置与日志零凭据泄露。 |

## Check results & build evidence / 检查结果与构建证据

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `git diff --check` | **通过**（exit 0） |
| `make check` | **通过**（exit 0：`mypy` 547+10+6 文件、`ruff check/format` 1417 文件、`web` `vue-tsc`/`eslint`/`prettier`、`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings` 全绿） |
| `cargo test --workspace --locked`（二轮复验） | **通过**（exit 0：**133 passed, 0 failed**：`conflua-cli` 20、`conflua-desktop` 47、`conflua-desktop-host` 18+7、`conflua-domain` 18、`conflua-http` 1、`conflua-storage` 14+2、`conflua-workspace` 6） |
| `cargo build --release -p conflua-server -p conflua-cli --locked`（二轮产物） | **通过**（`target/release/conflua-server` = **`12.94 MiB`** / `13,564,192 bytes`；`target/release/conflua-cli` = **`16.27 MiB`** / `17,055,424 bytes`） |
| `otool -L target/release/conflua-server target/release/conflua-cli` | **通过**（两者均仅链接 5 个 macOS 系统库：`CoreFoundation`、`SystemConfiguration`、`Security`、`libiconv.2.dylib`、`libSystem.B.dylib`，零 OpenSSL/外部动态库） |
| `cargo tree -d --depth 0` | **通过**（核心重型 crate `tokio`/`rustls`/`ring`/`hyper`/`http`/`sqlx`/`axum`/`url`/`tower`/`reqwest`/`image`/`zip` 零版本冲突且零 `openssl`/`aws-lc`） |
| 维度 1：Py CLI/MCP → Py Server (`pytest tests/contract -v` + 二轮 `test_core_server_parity.py`) | **通过**（全量 **19 passed in 25.34s**；二轮含升序断言 `test_core_server_parity.py` **6 passed in 3.22s**） |
| 维度 2：Rust CLI/MCP → Py Server | **通过**（**19 passed in 9.04s**） |
| 维度 3：Rust CLI/MCP → Rust Server (`conflua-cli desktop-host --shell tauri`，二轮复验) | **通过**（**19 passed in 5.47s**） |
| 旧库直开与无头 `conflua-server` 双向读写 + 升序分页实测（Py → Rust → Py，二轮复验） | **通过**：`limit=2` 升序 `[seq=2, seq=3]`、`hasMore=True`、`nextBeforeSeq=2`、`before_seq=2` 上一页 `[seq=1]`、追加读写、SIGTERM `exit 0` 及切回 Python 无损读取 100% 一致，`alembic_version` 单行保持 `sqlite_channel_base_branch_20261215` |
| Windows x64 实机验证 & PostgreSQL 在线实测 | **未运行（环境限制）**：本机为 macOS arm64 且无本地 PG 实例，待 CI/对应环境补验 |

## Conclusion / 结论

- **验收结论**：**Accepted（通过，可收口提交 Stage 2 并推进 Stage 3 / Stage 4）**。首轮检出的 P1-1 阻塞缺陷及 P2-1/P2-3 已全部修复并完成二轮独立复验闭环，`A01`–`A04` 在 macOS arm64 全部通过；Windows x64 实机与 PostgreSQL 在线实测已如实列入待补验项。
