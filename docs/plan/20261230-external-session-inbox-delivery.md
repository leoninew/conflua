# Plan / 计划：external-session-inbox-delivery

最后修改时间: 2026-12-30 22:49:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261230-external-session-inbox-delivery.md`（状态：`Accepted`）
- 已确认口径（2026-12-30 22:47 用户确认）：
  - **Q1**：仅在 Rust 分支（`conflua/pure-rust`：Rust 服务端/CLI/MCP、Web 前端、`plugins/conflua` Hook 与 Skill）实现，不修改冻结的 Python 端。
  - **Q2**：显式声明 `hostingMode: "managed" | "external"`（默认 `"managed"`）+ 进程内 `ExternalSessionTracker` 运行时防呆拦截。
  - **Q3**：`conflua inbox wait` 默认监听 `@自己` 未确认消息，并支持 `--watch-tasks` 监听任务进入终态（`done` / `blocked`）触发唤醒。
- 覆盖验收编号：`A01`、`A02`、`A03`、`A04`、`A05`、`A06`、`A07`。

## Technical decisions / 技术设计与决策

### 1. 零表重建的增量数据模型（SQLite + PostgreSQL 迁移 `0006`）
为避免修改 SQLite `deliveries.status` 既有 `CHECK(status IN ('pending','submitting','queued','received','rejected','unknown'))` 触发整表重建，采用**纯新增列正向迁移**（`0006_external_session_inbox`）：
- **`members` 表新增两列**：
  - `hosting_mode TEXT NOT NULL DEFAULT 'managed' CHECK(hosting_mode IN ('managed', 'external'))`
  - `last_external_seen_at TEXT`（PostgreSQL 为 `TIMESTAMPTZ`）
- **`deliveries` 表新增一列**：
  - `delivery_mode TEXT NOT NULL DEFAULT 'push' CHECK(delivery_mode IN ('push', 'pull'))`
  - 配套局部索引（加速 `DeliveryRunner` 与收件箱查询）：
    - `CREATE INDEX deliveries_pull_inbox ON deliveries(room_id, channel_id, target_member_id, status) WHERE is_deleted = 0 AND delivery_mode = 'pull';`
- **迁移注册**：
  - `migrations/sqlite/sql/0006_external_session_inbox/01_external_session_inbox.up.sql`（revision: `sqlite_external_session_inbox_20261230`，`down_revision: sqlite_dispatch_leases_20261228`）
  - `migrations/postgresql/sql/0006_external_session_inbox/01_external_session_inbox.up.sql`（revision: `postgresql_external_session_inbox_20261230`，`down_revision: postgresql_dispatch_leases_20261228`）
  - 同步更新 `crates/conflua-storage/src/migrations.rs`（注意 `tests/contract/conftest.py` 中 `EXPECTED_SQLITE_REVISION` 需区分 Python 参照与 Rust 演进版本，或保持 Python 契约测试不受影响、在 Rust 专属测试校验新 revision）。

### 2. 收件箱投递状态机与双重防碰撞红线
- **对显式 `hosting_mode = 'external'` 成员**：
  1. 发布消息（`POST /api/channel/{id}/message`、`/member/{mid}/message`）提及该成员时，创建 `delivery` 行写入 **`delivery_mode = 'pull'`, `status = 'queued'`**（不再进入 `'pending'`），并按现有契约写入 `message` 与 `delivery` 事件。
  2. `Storage::probe_pending_deliveries`、`claim_delivery_atomic` 以及 `StorageDeliveryCoordinator`（含 Codex `observe` / `activate`）**全部限定 `delivery_mode = 'push'`**——双重保证 `DeliveryRunner` 零概率触碰 `pull` 投递、零概率触发 `spawn` / `session/resume`。
  3. 确认消费时（`POST /inbox/ack`），原子地将目标 `delivery_mode = 'pull' AND status = 'queued'` 更新为 **`status = 'received', received_at = now`** 并追加 `kind = 'delivery'` 事件；重复 ack 返回幂等计数 `0` 不报错。
  4. `member_remove`、`member_group_delete`、`channel_archive`、`channel_delete`、`room_delete` 在 `close_session = true` 时，**跳过关闭仅被 `external` 成员绑定的会话**（永不误杀用户外部交互终端），同时正常软删/归档成员与频道；`member_resume` / `member_close_session` / `member_interrupt` 对 `external` 成员返回 `409 external_member_operation_unsupported`。
  5. `PresenceRefresher` 跳过对 `hosting_mode = 'external'` 成员执行运行时探活覆写；当外部会话携带 `X-Conflua-Session-Id` 访问 API 时节流刷新 `last_external_seen_at`（如 >= 30s 落库一次，内存实时更新），避免显示误导性的“会话离线”。
- **对未声明 `external` 的 `managed` 成员（运行时防呆拦截，Q2 选项 A）**：
  1. 在 `AppState` 新增轻量内存态 `ExternalSessionTracker`（`HashMap<canonical_session_id, Instant>`，默认租约 `EXTERNAL_ACTIVE_WINDOW = 180s`）。
  2. 当任意请求携带有效 `X-Conflua-Session-Id`，且该 `session_id` **不在** `RuntimeManager` 的托管活跃 worker 集合中（且非已接入的 Codex 共享 daemon 托管会话）时，记录 `tracker.mark_seen(sid)`。
  3. `member_resume` 执行前检查 `tracker.is_recently_active(sid)` -> 命中即拒绝 `409 external_session_active`（提示该会话正在外部终端活跃，建议改为 `hostingMode: "external"` 或先关闭外部终端）。
  4. `StorageDeliveryCoordinator` 在对非托管活跃会话执行冷启动 `spawn/resume` 前检查 `tracker.is_recently_active(sid)` -> 命中即延迟投递并记录 `tracing::warn!("external_session_collision_prevented")` + 更新提示文案，绝不盲目起第二进程。

### 3. 新增 HTTP / CLI / MCP 契约
- **成员绑定与更新扩展（全部向后兼容，缺省 `hostingMode = "managed"`）**：
  - `POST /api/channel/{id}/member/add`：`session.kind == "existing"` 支持可选 `hostingMode` / `hosting_mode`（`"managed" | "external"`）；当 `hostingMode == "external"` 时，校验规范 UUID 与目录/存在性策略：若运行时能查到会话仍校验 `cwd` 匹配与非归档；若运行时尚未托管且仅在本机/外部新建（例如刚启动尚未落盘的外部会话），允许通过可选策略或实时查到摘要后绑定，绝不自动启动子进程。
  - `POST /api/channel/{id}/member/{mid}/bind`：支持可选 `hostingMode` / `hosting_mode`。
  - `PATCH /api/channel/{id}/member/{mid}`：支持可选 `hostingMode` / `hosting_mode` 在 `managed` 与 `external` 之间切换（从 `external` 切回 `managed` 时仅切换标记，由用户后续按需 `resume` 或消息触发；从 `managed` 切 `external` 时若当前忙碌则拒绝 `409 member_busy`）。
  - `Member` 响应 DTO 新增 `hostingMode: "managed" | "external"`（默认 `"managed"`）与 `lastExternalSeenAt: string | null`；`Delivery` 响应 DTO 新增 `deliveryMode: "push" | "pull"`（默认 `"push"`）。
- **收件箱 API（严格校验 `X-Conflua-Session-Id` 与 `X-Conflua-Image-Paths`）**：
  - `GET /api/channel/{id}/member/{mid}/inbox?limit=50&include_acked=false`
    - 校验调用方成员归属（支持归档频道只读）；
    - 返回：
      ```json
      {
        "channelId": "...",
        "memberId": "...",
        "eventId": 128,
        "items": [
          {
            "deliveryId": "...",
            "status": "queued",
            "deliveryMode": "pull",
            "createdAt": "...",
            "message": { "...Message (含按 X-Conflua-Image-Paths 投影的 content)..." }
          }
        ],
        "hasMore": false
      }
      ```
  - `POST /api/channel/{id}/member/{mid}/inbox/ack`
    - 请求体（`deny_unknown_fields`，兼容 snake_case 别名）：`{ "deliveryIds"?: string[], "upToSeq"?: number }`（二选一或同时传；均为空时返回 `422 validation_error`）；
    - 返回：`{ "ackedCount": 2, "deliveryIds": ["..."], "eventId": 129 }`（幂等，已 `received` 不重复计数）。
- **CLI `conflua inbox` 与 MCP 工具**：
  - `conflua inbox pull --channel-id CH [--limit N]`
  - `conflua inbox ack --channel-id CH [--delivery-id ID...] [--up-to-seq SEQ]`
  - `conflua inbox wait --channel-id CH [--timeout 300] [--watch-tasks] [--task-id ID...] [--auto-ack] [-o json]`
    - **零漏消息两段式算法**：
      1. 解析当前会话对应的 `memberId`，调用 `GET /inbox` 获取存量未确认消息与快照 `eventId`；若 `--watch-tasks`，同时记录当前待关注任务状态快照；
      2. 若存量 `items` 非空（或指定 `--task-id` 已处于 `done`/`blocked`），立即（按 `--auto-ack` 确认后）输出 JSON 并退出（exit 0）；
      3. 否则连接 `WS /api/channel/{id}/event/stream?after_event_id=<eventId>`，收到 `delivery`/`message`/`clear` 事件时拉一次 `GET /inbox` 确认是否命中自己，收到 `task` 事件且开启 `--watch-tasks` 时拉一次 `GET /task` 检测是否有新进入 `done`/`blocked` 的目标任务；任意条件满足即输出 JSON 退出（exit 0）；到达 `--timeout` 返回 `{"reason":"timeout","items":[],"tasks":[]}`（exit 0，避免后台任务误判异常）。
  - MCP 新增 `inbox_pull`、`inbox_ack`（不把长阻塞 `wait` 放进易超时的 MCP 工具调用，推荐由外部终端用 Shell 后台命令执行 `conflua inbox wait`）；`member_add` / `member_bind` / `member_update` 补充可选 `hosting_mode` 参数。

### 4. Claude Code Hook 与四端 Skill 范式
- **`plugins/conflua/hooks.json` + `plugins/conflua/hooks/export_session_id.py`（或跨平台轻量脚本）**：
  - 利用 Claude Code 原生 `SessionStart` Hook 读取 stdin JSON 中的 `session_id`，将其追加写入 `$CLAUDE_ENV_FILE`（`export CONFLUA_SESSION_ID="..."`），让 Claude Code 外部终端所有后续 Bash/CLI 调用自动携带会话身份。
  - 确保 `scripts/agent.py` 打包/校验测试通过，且不影响 Antigravity / Codex / Grok 插件生成（明确把 Claude Hook 限定在 Claude 插件配置内）。
- **更新 `plugins/conflua/skills/{conflua,lead}/SKILL.md`**：
  - 将外部终端主责协作模式标准化为：`member_add(existing, hosting_mode="external")` + Worker 正常 `@主责` + 主责后台运行 `conflua inbox wait --channel-id CH --watch-tasks -o json`，并附上四端适用性说明（Antigravity / Claude 原生最佳，Codex 优先共享 daemon / 独立实例兜底，Grok 仅防碰撞与短轮询拉取）。

### 5. 回退策略
- 新增列均带安全默认值（`'managed'` / `'push'` / `NULL`），既有行为默认零变更；
- 若出现回归，只需把外部成员切换回 `managed` 即可恢复原链路，不破坏历史消息与投递数据。

## Implementation steps / 实施步骤

1. **T01（先落地共享数据与调度底座）**：完成 SQLite/PG `0006` 迁移、`conflua-domain` 枚举与 DTO 字段、`conflua-storage` 收件箱查询/确认与 `delivery_mode='push'` 过滤、`AppState::ExternalSessionTracker` 与 `StorageDeliveryCoordinator` / `PresenceRefresher` 防碰撞逻辑，跑通 `conflua-domain` + `conflua-storage` + `conflua-http` 单元测试。
2. **T02、T03、T04 并行实施（零文件重叠）**：
   - **T02**：落地 HTTP `inbox`/`ack` 与 `hostingMode` 路由契约、CLI `conflua inbox pull/wait/ack` 与 MCP 目录/分派更新、Rust 端完整集成测试 `tests/contract/test_external_session_inbox.py`。
   - **T03**：落地 Web 前端 `roomApi.ts` 类型、外部会话状态展示/徽标/禁用不适用操作、已有会话接入面板开关、中英 i18n 对称文案与 Vitest 单测。
   - **T04**：落地 Claude `SessionStart` Hook 与 `scripts/agent.py` 适配、更新 `plugins/conflua/skills/{conflua,lead}/SKILL.md`，并与 T02 联调实测 Antigravity/Claude 后台 `inbox wait` 唤醒与防碰撞证据。
3. **合流审查与 Verification**：主责逐行审查全量 `git diff`，独立跑通全仓 `make check`、`cargo test --workspace --locked`、Web `test`、`scripts/test_agent.py` 以及 Rust 端 `tests/contract/`（含新增 `test_external_session_inbox.py`），产出 `docs/verification/20261230-external-session-inbox-delivery.md`。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：`rev1`，工作目录 `/Users/hui/Documents/SourceCodes/conflua`（分支 `conflua/pure-rust`），2026-12-30 22:47 用户确认 Q1–Q3（仅改 Rust 分支 + 推荐方案），当前 Plan 待审批。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | 待建 | `docs/task/20261230-external-session-inbox-delivery/T01-storage-delivery-and-collision-guard.md` | 无 | `0006` 迁移、Domain/Storage 收件箱原语、`ExternalSessionTracker`、`DeliveryRunner` 与 `PresenceRefresher` 防碰撞保护（`A01`、`A05`） |
| T02 | 待建 | `docs/task/20261230-external-session-inbox-delivery/T02-http-inbox-api-cli-and-mcp.md` | T01 | HTTP `hostingMode` + `/inbox` & `/inbox/ack`、`conflua inbox pull/wait/ack`、MCP 工具更新与契约测试（`A01`、`A02`、`A03`、`A04`、`A05`） |
| T03 | 待建 | `docs/task/20261230-external-session-inbox-delivery/T03-web-external-member-ui.md` | T01 | Web 外部会话状态展示、操作守卫、已有会话接入选项、双语 i18n 与前端单测（`A05`、`A07`） |
| T04 | 待建 | `docs/task/20261230-external-session-inbox-delivery/T04-claude-hook-skills-and-verification.md` | T01、T02 | Claude `SessionStart` Hook、`plugins/conflua` Skill 范式更新、四端联调与验证报告（`A02`、`A03`、`A06`、`A07`） |

- **集成顺序与责任**：
  - `T01` 为唯一前置底座，独占 `migrations/`、`crates/conflua-domain/`、`crates/conflua-storage/`、`crates/conflua-http/src/{state,runtime_adapter}.rs`；
  - `T01` 编译测试绿灯后，`T02`（`crates/conflua-http/src/routes/`、`crates/conflua-cli/`、`tests/contract/test_external_session_inbox.py`）、`T03`（`web/`）完全并行零重叠；
  - `T04` 的 Hook 与 Skill 文档（`plugins/conflua/`、`scripts/agent.py`）可在 `T01` 后并行起草，待 `T02` 交付 `conflua inbox wait` 二进制后完成端到端实测收口。

## Checks and review / 检查与审查记录

- **必跑质量门禁**：
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets --locked -- -D warnings`
  - `cargo test --workspace --locked`
  - `cd web && corepack pnpm run typecheck && corepack pnpm run lint && corepack pnpm run format && corepack pnpm run test`
  - `uv run --locked --no-sync pytest scripts/test_agent.py`
  - `CONFLUA_CONTRACT_CMD=.../conflua-cli CONFLUA_CONTRACT_SERVER_CMD=".../conflua-cli desktop-host --shell tauri" uv run --locked --no-sync pytest tests/contract/test_external_session_inbox.py -q`
  - `git diff --check`
- **待审查状态**：本计划及下属 `T01`–`T04` 子任务方案为 `Draft`，待用户确认后标记 `Accepted` 并启动实施（或在完成本轮 Rust API 契约推送后开启）。
