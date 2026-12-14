# 子任务 T06：会话快照 `model` 持久化与消息框 `@` 成员列表（方案 B）
最后修改时间: 2026-11-29 14:14:06

用户在频道 `seq: 165` 确认 `@` 成员列表采用单列纵向布局，每行显示成员图标和名称。下文的横向卡片方案为历史记录，最终交付见「交付与审查」。

## 审查状态

Accepted（`T06-20261129-dev2-01` 图标替换已 accepted；依据 `seq: 129`、`seq: 133`、`seq: 147` 正式派发 `T06-20261129-dev2-02` 按方案 B 一步到位实施）。

## 父任务与权威记录

- 总意图：`D:/SourceCodes/mywork/conflua/docs/intent/20261129-agent-allowed-models.md`。
- 权威总计划：`D:/SourceCodes/mywork/conflua/docs/plan/20261129-agent-allowed-models.md`；任务 ID：`T06`；方案修订：`4`。

## 目标与验收

- **后端单一事实源（零打洞、零冷启动误唤醒）**：在 SQLite `sessions` 表与领域模型 `Session` 中持久化并同步维护会话当前 `model`，使 `RoomMetadata.sessions` 直接随房间快照下发各成员绑定会话的模型。
- **前端零额外请求渲染**：消息框 `@` 唤起的成员选择列表展示为横向多列紧凑卡片，每张卡片展示「成员现有图标 + 成员名 + 成员当前模型」，`$` 技能列表维持原有纵向展示。

## 范围与文件

- **独占可写文件**：
  - 后端：
    - `migrations/sqlite/sql/0003_session_model/01_add_session_model.up.sql`（新建）
    - `migrations/sqlite/versions/0003_session_model.py`（新建）
    - `src/conflua/domain/rooms/models/rooms.py`
    - `src/conflua/infrastructure/persistence/schema/models.py`
    - `src/conflua/infrastructure/persistence/schema/mappers.py`
    - `src/conflua/application/members/ports.py`
    - `src/conflua/infrastructure/persistence/repositories/members.py`
    - `src/conflua/application/members/service.py`
    - 后端单测（`tests/unit/interfaces/test_member_models.py`、迁移/成员仓储相关单测）
  - 前端：
    - `web/src/services/roomApi.ts`
    - `web/src/domains/room/memberSessionName.ts`
    - `web/src/domains/room/RoomComposer.vue`
    - `web/tests/domains/room/memberSessionName.test.ts`
- **非目标与隔离约束**：
  - 不修改 `SettingsPage.vue`、`AgentSettingsCard.vue`、`RoomModelPicker.vue`、`RoomSetupDialog.vue`、`AppMenu.vue`；
  - 前端 `@` 成员列表**禁止**为显示模型在打开时批量请求 `/member/{id}/model`（避免误唤醒空闲 Antigravity worker）；
  - 不执行 `git commit`/`git push`。

## 局部技术设计（架构已逐文件核对）

### 一、后端：`sessions.model` 单一事实源（按 `seq: 160` 合并入 `0002_relax_session_runtime`）
1. **合并 SQLite 迁移进 `0002_relax_session_runtime`**：
   - 将 `model TEXT` 列直接合并写入 `migrations/sqlite/sql/0002_relax_session_runtime/01_relax_runtime_check.up.sql` 的 `CREATE TABLE sessions_new (...)`（旧数据迁移时 `model` 保持默认 `NULL`）；
   - 删除 `migrations/sqlite/versions/0003_session_model.py` 与 `migrations/sqlite/sql/0003_session_model/`；
   - `src/conflua/infrastructure/persistence/migrations.py` 保持 `MIGRATION_HEAD = "relax_session_runtime_20261129"`、`UPGRADEABLE_REVISIONS = {"baseline_20261128"}`；同步更新 `migrations/README.md`；
   - **开发库就地对齐（`data/conflua.db`）**：当前开发库 `sessions` 已有 `model` 列且 `alembic_version` 为 `session_model_20261129`，就地将 `alembic_version` 更新回 `relax_session_runtime_20261129` 并确认 `sessions` 含 `model` 列与外键/完整性检查正常。
2. **领域模型、ORM 与 Mapper**：
   - `src/conflua/domain/rooms/models/rooms.py`：`Session` 增加 `model: str | None = None`；
   - `src/conflua/infrastructure/persistence/schema/models.py`：`SessionRecord` 增加 `model: Mapped[str | None] = mapped_column(Text)`；
   - `src/conflua/infrastructure/persistence/schema/mappers.py`：`session_from_model` 映射 `"model": record.model`。
3. **Repository（`ports.py` & `repositories/members.py`）**：
   - `save_observation(...)` 增加可选关键字参数 `session_model: str | None = None`：
     - `model_changed = SessionRecord.model.is_distinct_from(session_model) if session_model is not None else false()`；
     - 在 `SessionRecord` 更新 `where` 条件中加入 `model_changed`，并在 `.values(...)` 中使用 `model=func.coalesce(session_model, SessionRecord.model)`（确保当未启动的 Antigravity 会话 summary 返回 `model=None` 时保留已持久化的 `model`，绝不覆写清空）；
   - 新增 `update_session_model(self, room_id: str, session_id: str, model: str | None) -> bool`：
     - 当 `model` 非空时，更新 `SessionRecord.model`（仅在 `is_distinct_from(model)` 时写入），返回是否实际变更（`bool`）。
4. **`MemberService`（`src/conflua/application/members/service.py`）**：
   - `_create_member`（新建/加成员绑定）与 `_bind`（绑定已有会话）：构造 `Session(...)` 时传入 `model=info.model`（若同 `room_id` 下已存在旧 `Session` 且 `info.model is None`，保留既有 `model`）；
   - `list_sessions`（构造 `SessionCandidate` 时）：一并传入 `model=info.model`；
   - `record_observations` 与 `refresh_session_presence`：调用 `repos.members.save_observation(...)` 时透传 `session_model=info.model if info is not None else None`；
   - `model_catalog()` 与 `update_model()`：成功获取 `catalog` 后，若 `catalog.current_model` 非空，调用私有辅助方法 `_sync_session_model(room_id, session_id, catalog.current_model)`（短写事务更新 `SessionRecord.model`；若实际变更，则向该房间内绑定此 `session_id` 的活跃频道追加 `repos.events.append(room_id, channel_id, "session", session_id)`，让所有打开该频道的浏览器经现有事件流自动刷新 `RoomMetadata.sessions`）。

### 二、前端：按 `seq: 161` 拆分展示位置
1. **`web/src/services/roomApi.ts`**：`Session` 类型新增 `model?: string | null`。
2. **`web/src/domains/room/memberSessionName.ts`**：
   - 新增并导出 `memberSessionModel(member, members, sessions): string | undefined`（与 `memberSessionName`、`memberSessionRuntime` 风格一致，返回 `trim()` 后非空的 `session?.model`）；
   - 在 `web/tests/domains/room/memberSessionName.test.ts` 补齐单测。
3. **`web/src/domains/room/RoomComposer.vue`（`@` 成员列表：纯横向紧凑卡片，无模型小字）**：
   - `#capability-options` 在 `memberPicker` 时附加 `.member-picker-options`，改为响应式横向卡片网格（如 `display: grid; grid-template-columns: repeat(auto-fill, minmax(min(100%, 144px), 1fr)); gap: 6px; padding: 6px;`）；
   - 每张成员卡片仅展示单行 `<AppIcon :name="option.icon" class="member-marker" />` + 成员名称（单行省略，**不展示模型小字**），选中态 `[aria-selected="true"]` 清晰高亮；
   - `$` 技能列表维持原纵向展示，`ArrowUp`/`ArrowDown` 键盘选择不变（不劫持 `ArrowLeft`/`ArrowRight`）。
4. **`web/src/domains/room/MemberPanel.vue` & `web/src/domains/room/room.css`（左侧成员树形列表小字展示成员模型）**：
   - 引入 `memberSessionModel`，在左侧成员树形列表的 Agent 成员节点上以弱化小字（`var(--font-size-caption)`、单行省略、`:title` 展示完整模型名、`font-weight: 400`）展示 `memberSessionModel(item.value.member, snapshot.members, snapshot.sessions)`；无模型时不渲染空行，确保树形连线（`.sidebar-tree-guide`）与状态/悬停编辑删除按钮对齐自然。

## 检查与风险

- 后端（Windows 环境统一 `--no-sync`）：
  - `uv run --locked --no-sync mypy src tests migrations`
  - `uv run --locked --no-sync ruff check .`
  - `uv run --locked --no-sync ruff format --check .`
  - `uv run --locked --no-sync pytest tests/unit/interfaces/test_member_models.py tests/unit/infrastructure/persistence/`（及迁移测试）
- 前端：
  - `cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`
- 风险：`MemberService` 测试中如有手写假 `MemberRepository` / `FakeMemberRepository`，需同步补齐 `save_observation(..., session_model=None)` 默认参数与 `update_session_model` 方法（注意用 `git grep save_observation` 与 `update_session_model` 全仓核对假对象）。

## 交接依据

- 协议入口：`C:/Users/leon/.gemini/config/plugins/specflow/skills/specflow/SKILL.md` 与 `references/task-coordination.md`。
- 分配与授权：总计划 `docs/plan/20261129-agent-allowed-models.md`（修订 4）；因 `开发2` 托管会话连续受重启打断，仲裁收回并转派 `开发1`（`0SCCFQ5M400X4`）；分配编号：`T06-20261129-dev1-03`（收尾接手）；阶段：Implementation。
- 已完成部分（无须重做）：`0003_session_model` 迁移、`migrations.py`、`rooms.py`、`schema/{models,mappers}.py`、`members/{ports,service}.py`、`repositories/members.py`、`tests/unit/application/test_member_models.py`（7/7 已绿）与 `web/src/services/roomApi.ts`。
- 本次接手仅需完成最后 3 处：
  1. `tests/unit/infrastructure/test_sqlite_database.py`（第 193–197 行：`baseline_20261128` 不含 `sessions.model`，仅在 `revision == "head"` 时对比完整最新 ORM 列集合，并保留旧库升级至 `head` 后的列检查与成员关联断言）；
  2. `web/src/domains/room/memberSessionName.ts` & `web/tests/domains/room/memberSessionName.test.ts`（新增并单测 `memberSessionModel(member, members, sessions)`）；
  3. `web/src/domains/room/RoomComposer.vue`（`@` 成员选择列表附加 `.member-picker-options` 改为横向多列卡片网格，第 1 行图标+成员名，第 2 行弱化小字展示 `option.model` 单行省略、无则不占位；`$` 技能列表与 `ArrowUp`/`ArrowDown` 不变）。
- 可写回报位置：本文「接收与进展」「交付与审查」章节（禁止执行 `git commit`/`git push`）。
- 回报渠道：写入本文记录并跑通定向后端测试与前端全套门禁后，通过 Conflua `message_publish` `@架构`（`0SCCZAP1M01ZR`）汇报交付摘要。

## 接收与进展

- `T06-20261129-dev2-01` 已于 2026-11-29 12:24 交付并 accepted（`@` 成员图标替换已落地）。
- `T06-20261129-dev2-02`：已收到方案 B 的任务派发消息（频道 `seq: 148`，基线 `d715459` + 当前工作区已接受差异；不触碰 T05/其他无关文件，不执行 `git commit`/`git push`）。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-29 12:23:55 | T06-20261129-dev2-01 / 开发2 | 完成 `RoomComposer.vue` `@` 成员现有图标替换，已通过架构审查 accepted。 | 频道 `seq: 125`、`seq: 127` |
| 2026-11-29 12:47:30 | T06-20261129-dev2-02 / 开发2 | 已核对后端迁移/仓储/服务与前端组件，正式开工实施 `0003_session_model`、`sessions.model` 单一事实源与 `@` 横向成员卡片列表。 | 本文「接收与进展」 |
| 2026-11-29 13:47:51 | `T06-20261129-dev1-03` / 开发1 | 接收迁移测试、会话模型取值和成员卡片收尾。开发2确认停止写入，已完成的后端实现作为接手基线。 | 频道 `seq: 158`、`seq: 159`，基线 `d715459` 加当前工作区差异 |
| 2026-11-29 14:01:16 | `T06-20261129-dev1-03` / 开发1 | 完成合并迁移和成员展示位置调整，开发检查通过 | 频道 `seq: 162`、`seq: 163`，本文「交付与审查」 |

## 交付与审查

- `T06-20261129-dev1-03` 在 `d715459` 的共享工作区交付，等待架构复审。
- `0002_relax_session_runtime` 重建 `sessions` 时一并添加可空 `model` 列。迁移测试按版本核对列集合，验证 `baseline_20261128` 到 `head` 的数据保留、旧模型值默认为 `NULL` 和成员外键约束。
- 已核对 `data/conflua.db`。检查开始时版本已是 `relax_session_runtime_20261129`，`sessions.model` 为可空 `TEXT`。`PRAGMA integrity_check` 返回 `ok`，`PRAGMA foreign_key_check` 无违规。
- 左侧 Agent 成员项从当前房间快照读取模型，使用单行省略并提供完整悬停提示。`@` 卡片展示现有图标与成员名称，支持方向键选项切换。Chrome 使用组件夹具验证模型有无时的展示、`@` 网格和 `$` 纵向技能列表，期间没有 API 请求。
- `uv run --locked --no-sync alembic heads` 返回唯一 `relax_session_runtime_20261129`。指定的迁移与成员模型单测共 18 项通过，mypy 通过（296 个文件），Ruff 检查与格式检查通过。前端 typecheck、lint、format 及 Vitest 全部通过（42 个文件，304 项测试），`git diff --check` 通过。
- 按频道 `seq: 165`，`RoomComposer.vue` 的 `@` 成员候选项复用全宽列表行样式。Chrome 组件夹具验证成员单列逐行排列、成员图标、上下方向键选择、左侧模型小字和 `$` 纵向技能列表。`web/` 下的 `pnpm run typecheck`、`pnpm run lint`、`pnpm run format`、`pnpm run test` 均通过（42 个文件，304 项测试）。
- 按频道 `seq: 169`，`@` 成员弹层宽度上限为 240 px，输入区更窄时随输入区缩小。Chrome 组件夹具验证桌面宽度、280 px 视口下的收缩、单列排列和上下方向键选择。前端类型、Lint、格式检查和 Vitest 复跑通过（42 个文件，304 项测试）。
