# Verification / 验证：external-session-inbox-delivery

最后修改时间: 2026-12-30 23:54:30

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **基线与分支**：工作区 `/Users/hui/Documents/SourceCodes/conflua`，分支 `conflua/pure-rust`，HEAD 基线 `28858435`（当前工作区变更尚未提交，严禁本阶段执行 `git commit` / `git push`）。
- **意图与计划对齐**：
  - 意图依据：`docs/intent/20261230-external-session-inbox-delivery.md`（`Accepted`）
  - 总计划依据：`docs/plan/20261230-external-session-inbox-delivery.md`（`Accepted`）
  - **Q1（仅改 Rust 分支）**：已核验 `git diff -- src/` 为空，未修改冻结的 Python 端 `src/conflua/`，Python 基线契约兼容复跑通过；Rust 迁移平滑推进至 `0006`（`sqlite_external_session_inbox_20261230` / `postgresql_external_session_inbox_20261230`）。
  - **Q2（显式声明 + 运行时防呆）**：`POST /member/add`（`kind="existing"`）、`POST /member/{mid}/bind`、`PATCH /member/{mid}` 均支持 `hostingMode: "managed" | "external"`（默认 `"managed"`）；同时落地进程内 `ExternalSessionTracker`（180s TTL + 30s DB 写节流），在 `validate_caller_session`、`member_resume` 与 `StorageDeliveryCoordinator` 中执行防碰撞拦截。
  - **Q3（消息 + 可选任务终态唤醒）**：`conflua inbox wait` 默认两段式监听 `@自己` 未确认收件箱，同时支持 `--watch-tasks` 与 `--task-id` 监听任务进入 `done` / `blocked` 终态，支持 `--auto-ack`，超时输出 `reason: "timeout"` 且退出码 `0`。
- **各子任务交付与跨层集成核验**：
  - **T01（存储与防碰撞底座）**：`0006` SQLite/PostgreSQL 纯增列零表重建迁移、局部索引 `deliveries_pull_inbox`、`HostingMode`/`DeliveryMode` 模型、Storage 收件箱原语（`list_member_inbox` 先读 `event_id` 再扫描、`ack_member_inbox_atomic` 原子幂等 + `delivery` 事件）、后台 `push` 过滤及 `StorageDeliveryCoordinator`/`StoragePresenceRefresher` 防碰撞保护均已合流。
  - **T02（HTTP/CLI/MCP 与契约测试）**：`Member`/`Delivery` DTO、双 `409` 守卫（`external_session_active`、`external_member_operation_unsupported`）与 `409 member_busy`、`member/remove`/`member-group/delete`/`channel/archive`/`channel/delete`/`room/delete` 跳过关闭外部会话、`GET /inbox` + `POST /inbox/ack` 跨成员归属与归档守卫、`X-Conflua-Image-Paths: local` 投影、`conflua inbox pull/ack/wait`、MCP `inbox_pull`/`inbox_ack`（工具数 `55 -> 57`）及 `tests/contract/test_external_session_inbox.py` 均与前端、Skill 文档 100% 对齐。
  - **T03（Web 外部会话 UI）**：`web/src/services/roomApi.ts` 字段与错误码（`hostingMode`、`lastExternalSeenAt`、`deliveryMode`、`external_session_active`、`external_member_operation_unsupported`）与 Rust 后端完全一致；侧边栏/时间线/详情/编辑弹窗/已有会话接入页签与双语 i18n 全链路贯通。
  - **T04（Claude Hook 与 Skills）**：`plugins/conflua/.claude-plugin/hooks.json` + `plugins/conflua/hooks/export_session_id.py`（严格 `uuid.UUID` 校验防注入、空格与跨平台路径安全、LF 写入 `$CLAUDE_ENV_FILE`、零 stdout/stderr 污染）及 `scripts/agent.py` 四端打包隔离完成；`plugins/conflua/skills/{conflua,lead}/SKILL.md` 与 CLI/MCP 契约一致。
- **两轮独立审查闭环记录**：
  - **首轮审查（Blocked）** 拦截 4 项阻塞缺陷与 2 项体验缺陷：
    1. `RuntimeManager::active_managed_session_ids()` 遗漏托管 Codex 会话，导致 `ExternalSessionTracker` 误杀正常托管 Codex 投递与 `resume`（`test_codex_session_controls_lifecycle_parity` 返回 `409 external_session_active`）；
    2. CLI 根 `--session-id`（`CONFLUA_SESSION_ID`）与 `member add/bind/model-update --session-id` clap ID 碰撞；
    3. CLI 根 `--timeout`（`CONFLUA_HTTP_TIMEOUT`）与 `inbox wait --timeout` clap ID 碰撞；
    4. `tests/contract/test_cli_parity.py` 顶层命令集未按 `is_rust` 纳入 `inbox`；
    5. `web/src/domains/room/MessageTimeline.vue` `@提及` 芯片漏绑 `@toggle-hosting-mode`、`memberSidebarAction.ts` 忙碌态未禁用切换且 `errors.member_busy` 文案偏窄。
  - **第二轮复验（Accepted）**：上述 4 项阻塞缺陷与 2 项体验项均已完整修复并补充对应单元测试与真实子进程契约回归用例，全部 9 组质量门禁一次全绿。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | 1. 静态审查确认 `publish_internal` 为 `external` 成员写入 `delivery_mode='pull', status='queued'` 且不唤醒 push dispatcher；Storage 全部后台推任务与激活查询限定 `delivery_mode='push' AND hosting_mode='managed'`；`StorageDeliveryCoordinator` 与 `member_resume` 对 `ExternalSessionTracker` 命中的未托管活跃会话返回 `Deferred`/`409 external_session_active`。<br>2. 实测通过：`conflua-storage` `external_session_inbox_pull_ack_and_push_dispatch_isolation`、`conflua-http` `coordinator_skips_pull_and_external_and_defers_external_collision_without_spawn` / `external_member_publish_pull_inbox_and_ack_contract` / `member_terminal_stream_rejects_external_member_over_http_and_ws`，以及 Rust 端契约 `tests/contract/test_external_session_inbox.py::test_external_member_guards_and_delete_archive_safety`。 |
| A02 | 通过 | 1. 实测 `tests/contract/test_external_session_inbox.py::test_external_inbox_pull_ack_wait_watch_tasks_and_mcp`：托管 Worker 发布消息直接 `--mention <lead_id>`（未提及人类成员），投递正常落库为 `pull/queued`、不触发托管 spawn，且外部主责通过 `inbox pull/wait` 正常查收。<br>2. `plugins/conflua/skills/{conflua,lead}/SKILL.md` 已标准化外部主责协作流，明确要求 Worker 完工直接 `@主责`，不再借道 `@用户`。 |
| A03 | 通过（自动化实测；真实外部 Claude TUI 进程见风险披露） | 1. `crates/conflua-cli/src/client/messages.rs::inbox_wait` 实现“Phase 1 存量 `GET /inbox` + 任务快照 → Phase 2 `WS /event/stream?after_event_id=<eventId>` + 断线重连先回拉”两段式零漏消息算法。<br>2. 实测 `tests/contract/test_external_session_inbox.py::test_external_inbox_pull_ack_wait_watch_tasks_and_mcp` 与 `test_cli_env_session_id_and_http_timeout_do_not_collide_with_subcommand_flags`：验证存量立即返回（`--auto-ack`）、并发发布消息秒级 WS 唤醒、`--watch-tasks --task-id` 任务转 `done` 秒级唤醒、`CONFLUA_HTTP_TIMEOUT=0.25` 不提前截断默认 300s 等待、以及到期返回 `reason: "timeout"` 且退出码 `0`。 |
| A04 | 通过 | 1. 实测 `GET /inbox` 与 `POST /inbox/ack`（含 CLI 与 MCP `inbox_pull`/`inbox_ack`）：重复 `ack` 幂等返回 `ackedCount: 0`；跨成员携带他人 `X-Conflua-Session-Id` 返回 `403 inbox_member_mismatch`；未加入频道会话返回 `404 session_not_joined`；空参数 `ack` 返回 `422 validation_error`；归档频道允许 `GET /inbox?include_acked=true` 只读并拒绝 `POST /inbox/ack` 返回 `409 channel_archived`；`X-Conflua-Image-Paths: local` 正确投影本地图片路径。 |
| A05 | 通过 | 1. `0005 -> 0006` 迁移单测 `sqlite_incremental_upgrade_from_0005_preserves_existing_rows_with_defaults` 验证存量数据默认保持 `managed`/`push`。<br>2. 托管 Codex 会话通过 `CodexAdapter::active_managed_session_ids()` 纳入 `RuntimeManager::active_managed_session_ids()`，全量 Rust 契约 99 项（含 `test_codex_session_controls_lifecycle_parity`）与 Python 基线契约 10 项全通过，零回归。 |
| A06 | 通过（自动化与插件校验实测；真实 Claude TUI 见风险披露） | 1. `plugins/conflua/.claude-plugin/hooks.json` + `plugins/conflua/hooks/export_session_id.py` 实现 `SessionStart` 导出 `export CONFLUA_SESSION_ID='<uuid>'` 到 `$CLAUDE_ENV_FILE`，并通过 `scripts/agent.py` 自动派生至 `.claude-plugin/plugin.json` 且对 `agy`/`codex`/`grok` 零污染。<br>2. `scripts/test_agent.py`（57 passed）实测完整执行 `hooks.json` 包装命令（含空格路径、合法 UUID 写入、9 类非法/注入 stdin 静默忽略、缺失 `CLAUDE_ENV_FILE` 静默退出）；`claude plugin validate`、`agy plugin validate --strict`、`grok plugin validate` 全部通过。 |
| A07 | 通过 | 1. Web 前端已通过 207 个测试文件 / 1,361 个用例（含 `ExternalMemberUi.test.ts`、`MemberActionMenuButton.test.ts`、`MessageDetails.test.ts`、`memberSidebarAction.test.ts`、`memberStatusHint.test.ts`、`memberEditValidation.test.ts`、`i18n.test.ts`）验证外部徽标、外部状态、最近活跃时间、托管操作隐藏/禁用、已有会话外部接入开关、模式切换及中英 i18n 对称性。<br>2. `plugins/conflua/skills/{conflua,lead}/SKILL.md` 及 CLI 帮助已明示 Antigravity / Claude Code / Codex / Grok Build 四端推荐模式与能力边界。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `git diff -- src/` | 通过：输出为空（严格遵守 Q1 仅改 Rust 分支） |
| `git diff --check` | 通过：exit 0，无空白/冲突标记问题 |
| `cargo fmt --all -- --check` | 通过：exit 0，0 差异 |
| `cargo clippy --workspace --all-targets --locked --offline -- -D warnings` | 通过：exit 0，0 warnings |
| `cargo test --workspace --locked --offline` | 通过：exit 0，全工作区 **390 passed, 0 failed**（含 `conflua-cli` 38+1、`conflua-http` 62、`conflua-runtimes` 95、`conflua-storage` 42+3+8 等全部测试） |
| `cargo build -p conflua-cli --locked --offline` | 通过：exit 0，产出最新 `target/debug/conflua-cli` |
| `CONFLUA_CONTRACT_CMD="$PWD/target/debug/conflua-cli" CONFLUA_CONTRACT_SERVER_CMD="$PWD/target/debug/conflua-cli desktop-host --shell tauri" uv run --locked --no-sync pytest tests/contract/ -q` | 通过：exit 0，**99 passed in 61.15s**（第二轮复验修复了首轮失败的 `test_cli_help_lists_all_top_level_commands` 与 `test_codex_session_controls_lifecycle_parity`，并新增通过 `test_cli_env_session_id_and_http_timeout_do_not_collide_with_subcommand_flags`） |
| `uv run --locked --no-sync pytest tests/contract/test_migrate_sqlite.py tests/contract/test_mcp_stdio.py tests/contract/test_upgrade_and_rollback.py tests/contract/test_external_session_inbox.py -q` | 通过：exit 0，**10 passed, 3 skipped in 17.67s**（3 个 Rust-only 外部收件箱用例按 Q1 预期 skip） |
| `cd web && corepack pnpm run typecheck && corepack pnpm run lint && corepack pnpm run format && corepack pnpm run test && corepack pnpm run build` | 通过：exit 0，`vue-tsc` / `eslint` / `prettier` / `vitest`（**207 test files, 1361 tests passed**）/ `vite build` 全绿 |
| `uv run --locked --no-sync pytest scripts/test_agent.py -q` | 通过：exit 0，**57 passed in 2.44s** |
| `uv run --locked --no-sync ruff check scripts/ tests/contract/ plugins/conflua/hooks/export_session_id.py` | 通过：exit 0，`All checks passed!` |
| `uv run --locked --no-sync ruff format --check scripts/ tests/contract/ plugins/conflua/hooks/export_session_id.py` | 通过：exit 0，`41 files already formatted` |
| `uv run --locked --no-sync mypy scripts/ tests/contract/ plugins/conflua/hooks/export_session_id.py` | 通过：exit 0，`Success: no issues found in 43 source files` |
| `claude plugin validate plugins/conflua` / `agy plugin validate --strict plugins/conflua` / `grok plugin validate plugins/conflua` | 全部通过：exit 0（Claude 识别 `hooks: SessionStart` + `mcpServers` + `skills: 5`，`agy --strict` 报告 `hooks 0` 零误报，`grok` 有效；仅存既有的可选插件图标提示，与本变更无关） |

## Risks and conclusion / 风险与结论

- **最终结论**：**`Accepted`**（全部 4 项首轮阻塞缺陷与 2 项体验建议均已修复并经独立全量复验通过，零阻塞，满足 `A01`–`A07`，可放行后续提交与发布）。
- **未覆盖的外部环境如实披露**：
  1. **真实 PostgreSQL 实例**：当前验收机未启动 PostgreSQL 测试库，`migrations/postgresql/sql/0006_external_session_inbox/01_external_session_inbox.up.sql` 与 `crates/conflua-storage` 中的 PostgreSQL SQL 已完成静态编译与逐行代码审查，但未连接真实 PostgreSQL 实例执行集成测试（`postgres_integration.rs` 按仓库默认无 DSN 策略跳过）。
  2. **Windows 原生终端与路径环境**：验收在 macOS 上完成；`hooks.json` 探测 `python3`/`python`/`py -3` 与 `export_session_id.py` 的 LF 换行已通过跨平台逻辑审查与单测覆盖，尚未在 Windows 原生 Git Bash / PowerShell 上实机运行。
  3. **真实 Claude Code / Antigravity / Grok 外部 TUI 实机端到端**：`SessionStart` Hook 命令包装与 `conflua inbox wait` 已通过真实子进程契约测试与 `claude plugin validate` 验证，但尚未在独立外部交互式 Claude Code TUI 中做端到端实机演练。
  4. **真实浏览器桌面/移动端手工交互**：Web 前端逻辑、样式类、双语 i18n、事件透传与生产打包已通过 1,361 项 Vitest 单测与 `vite build` 覆盖，未执行真实浏览器手工点击录屏。
- **非阻塞使用提示**：
  - 本轮为消除 clap ID 碰撞并对齐 Python Click 根选项语义，CLI 的根选项 `--session-id` / `--timeout` 需置于子命令之前（例如 `conflua --session-id <S> inbox pull --channel-id <CH>`），或直接通过环境变量 `CONFLUA_SESSION_ID` / `CONFLUA_HTTP_TIMEOUT` 传入（环境变量已彻底隔离，不会污染 `member add/bind/model-update` 或 `inbox wait`）。
