# Verification / 验证：已归档频道查看、恢复与删除

最后修改时间: 2026-12-04 22:07:30

## Review status / 审查状态

Accepted。主责 `架构（0SE4YYGHR02DC）` 已完成真实 diff 审查、依据用户 `seq:17`/`seq:19`/`seq:20`/`seq:24`/`seq:34`/`seq:36` 反馈迭代，以及针对独立 `测试（0SE5NBR1G00SC）` 在 `seq:31`/`seq:33`/`seq:35`/`seq:43` 提出全部问题的逐项修复；独立 `测试` 已于 `seq:45` 完成最终复验并同意放行（基线 `develop@048e468`，P0/P1/P2 清零）。

## Scope and integration / 范围与集成

- **意图与计划对齐**：完全覆盖[意图](../intent/20261204-archived-channel-view.md)（A01–A06）与[总计划](../plan/20261204-archived-channel-view.md)（`R1`），无范围缩水或破坏性契约偏离。
- **子任务集成核对**：
  - **T01（频道任务 `T2`，分配 `R1-T01-02`，执行者 `后端开发` / AGY `gemini-4-hydrogen`）**：32 个后端/CLI/MCP/Skill/测试文件，完成按 `status` 筛选查询、`ChannelSnapshot` 补齐 `status`/`archivedAt`、全量写入口 `channel_archived` 只读守卫、`POST /channel/{id}/unarchive`（含 `worktree` 缺失拒绝 `channel_directory_missing` 与重名校验 `channel_name_conflict`）以及修复归档频道软删。已审查接受。
  - **T02（频道任务 `T3`，分配 `R1-T02-02`，执行者 `前端开发` / Codex `group/gpt-6.1`）**：19 个前端源码/i18n/单测文件，完成左侧 `ChannelBar` 折叠「已归档 (N)」区、Store/路由只读直达与活跃频道记忆隔离、工作区全组件（聊天、任务列表、DAG、任务详情、消息详情、成员树）`readonly` 复用与运行态副作用停用、`ChannelUnarchiveDialog` 与 `RoomDeleteDialog` 复用。已审查接受。
  - **主责合流审查顺手修正与 `seq:17` 反馈迭代（T03 / `T4`）**：
    1. `web/src/domains/room/RoomPage.vue`：`MemberPanel` 在归档态改为沿用 `activeAgents`（归档不会软删成员），避免将归档前已移除的历史成员放入侧栏导致点击按成员筛选时触发后端 `GET /snapshot?member_id=...` 404；同步收口 `activeMembers` 过滤、`onRestored` 弹窗关闭时机与超近 5 项旧归档频道直达 URL `lookup` 回退。
    2. `web/src/domains/channel/ChannelBar.vue`：移除归档区顶部分隔线；默认仅展示最近 5 项归档频道（总归档数 > 5 时展示搜索框）；搜索栏改为调用后端 `GET /api/room/{room_id}/channel?status=archived&keyword=...&limit=5` 防抖过滤，并与 `.sidebar-list-item`（左 `28px` / 右 `8px`）对齐；切换聊天室时重置折叠与筛选状态。
    3. `web/src/style.css`：在 `.app-input-control::-webkit-search-cancel-button` 全局禁用浏览器原生搜索清除叉号，消除与 `AppClearButton` 重复的两个 `×` 按钮。
    4. `src/conflua/`（`ports.py` / `channels.py` 仓储 / `service.py` / `routes.py` / `client.py`）：`GET /api/room/{room_id}/channel` 扩展可选 `keyword`（忽略大小写子串匹配，兼容 SQLite 与 PostgreSQL）与 `limit` 参数，并附带 `X-Conflua-Total-Count` 响应头供前端展示真实归档总数。
  - **独立测试审查（`T5`，`测试` Codex `group/gpt-6.1`）与全量修复**：
    1. **P1（归档会话读取改写历史）**：`MemberService.candidates` 与 `model_catalog` 接入 `active_only=True`；`record_observations` 与 `_sync_session_model` 在写事务内复核频道状态为 `active`，避免后台观测或运行时查询改写已归档频道历史；新增正向单测 `test_record_observations_preserves_archived_channel_history`。
    2. **P2（SQL 常规字符串对比收敛与 `COUNT`/`LIMIT` 下推，任务 `#6`）**：按用户 `#34`/`#36` 决策移除 `SQLAlchemyChannelRepository` 中的 `_needs_unicode_fallback` 与 Python 侧 `casefold` 回退，统一以 `literal_contains(func.lower(ChannelRecord.name), func.lower(literal(keyword)))` 执行纯 SQL 子串匹配，在 SQLite（`instr`）与 PostgreSQL（`strpos`）下均将过滤、排序、`COUNT(*)` 与 `LIMIT` 完整下推数据库。
    3. **P2（跨客户端目录同步）**：`ChannelService.delete`/`archive`/`unarchive` 通过 `_record_directory_event` 向房间内全部活跃频道广播 `"room"` 目录事件，前端 `RoomPage.vue` 在收到任意 `"room"` 事件时刷新房间频道目录。
    4. **P2（旧归档保留高亮、回补防乱序与软删缓存失效）**：`useChannelsStore` 增加 `lookedUpByRoom` 与 `retainArchived` 保留窗口外通过直达 URL 或搜索结果进入的旧归档频道（在 `RoomPage.vue` 的 `openChannel`/原地归档时登记，使 `ChannelBar.vue` 保持选中高亮且重载不丢失恢复链接）；引入按房间递增的 `roomVersions` + `AbortController` 丢弃乱序回补及迟到返回的 `searchArchived`/`lookup` 响应；强制刷新 `load(roomId, true)` 时不再无条件并回搜索残留项，且在归档总数为 0 时清空或在总数大于 0 时通过 `fetchChannel` 复核 `lookedUpByRoom`，确保存在时保留、远程或本地软删后自动剔除；补齐 4 项正向 Vitest Store 回归用例。
    5. **P2（CLI/Skill 对齐 & 测试准入合规）**：CLI `channel list` 补齐 `--keyword`/`--limit`；`SKILL.md` 同步参数并注明 `channel_update` 保留兼容码 `channel_unavailable`；移除 `tests/unit/interfaces/test_runtime_interfaces.py` 中违反 `tests/README.md` 的新增 CLI/MCP 入口驱动用例。
  - **用户 `#36` 交互优化（任务 `#7`，执行者 `前端开发` / Codex `group/gpt-6.1`）**：
    - `useChannelArchive.ts` 移除 `canArchiveChannel` 对当前选中频道的排除限制，使左上角频道列表对已选中的活跃非默认频道同样沿用 hover/focus-visible 展示「归档」按钮（默认频道与已归档频道仍不可归档）；
    - `ChannelBar.vue` 增强选中行「归档」按钮对比度与右侧空间预留；
    - `RoomPage.vue` 在原地归档当前频道（成功或 `channel_archive_partial`）后切入只读归档态、停用实时副作用、同步归档字段并重取快照更新成员状态，同时保留部分失败弹窗；`useChannelArchive.test.ts` 已补齐正向覆盖。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `GET /api/room/{room_id}/channel` 默认仅返活跃，`status=archived\|all` 按 `archived_at DESC, id DESC` 返回且过滤软删（`test_repository_sql.py`、`test_channel_service.py`、FastAPI `TestClient` 实测）；前端 `ChannelBar.vue` 与 `stores/channels.ts` 单测验证折叠入口、直达解析与 `remember()`/`entryChannelId()` 仅记住活跃频道。 |
| A02 | 通过 | 核对 `RoomPage.vue`、`MessageTimeline.vue`、`TaskPanel.vue`、`TaskDagView.vue`、`TaskDetails.vue`、`MemberPanel.vue`、`MessageDetails.vue` diff：归档态停用事件流、技能加载、消息队列轮询与未读推进，替换输入栏为只读横幅，隐藏全部写操作并完整保留聊天/任务列表/DAG/筛选/跳转能力。 |
| A03 | 通过 | 核对全部后端写服务（消息、队列、任务、成员/分组/会话控制、清屏、图片、上下文写入、终端 WS）均接入 `resolve_active_channel` / `active_only=True` 返回 409/4409 `channel_archived`；FastAPI `TestClient` 实测移除 `worktree` 目录后 `/snapshot`、`/task`、`/metadata` 均返回 200。 |
| A04 | 通过 | `ChannelService.delete()` 已移除对 `archived` 的静默空返回并追加 `"room"` 事件；FastAPI `TestClient` 实测 `DELETE /api/channel/{id}` 返回 204 且从 `status=all` 消失；前端复用 `RoomDeleteDialog` 删除后回退 `room-entry`。 |
| A05 | 通过 | `POST /api/channel/{id}/unarchive` 经单测与 `TestClient` 实测：缺失 `worktree` 目录返回 409 `channel_directory_missing`、重名返回 409 `channel_name_conflict`、改名恢复返回 200 `status="active", archivedAt=null` 且不复活旧会话；前端 `ChannelUnarchiveDialog.vue` 完整处理冲突改名与缺失目录提示。 |
| A06 | 通过 | `ConfluaClient`、CLI、MCP、`plugins/conflua/skills/conflua/SKILL.md` 及 `web/src/i18n/{zh-CN,en}.ts` 全部同步；后端与前端全量门禁、测试与生产构建均通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run ruff check .` | 通过（`All checks passed!`） |
| `uv run ruff format --check .` | 通过（`761 files already formatted`） |
| `uv run mypy src` | 通过（`Success: no issues found in 263 source files`） |
| `uv run --locked pytest` | 通过（`790 passed in 4.81s`） |
| `cd web && corepack.cmd pnpm run typecheck` | 通过（`vue-tsc --build` 零错误） |
| `cd web && corepack.cmd pnpm run lint` | 通过（`eslint .` 零错误） |
| `cd web && corepack.cmd pnpm run format` | 通过（`All matched files use Prettier code style!`） |
| `cd web && corepack.cmd pnpm run test` | 通过（`59 passed (59)`, `454 passed (454)`） |
| `cd web && corepack.cmd pnpm run build` | 通过（`vite build --mode prod` 成功，仅有既有的主包 > 500 kB chunk 提示） |
| FastAPI `TestClient` 端到端契约脚本 | 通过（`E2E_HTTP_CONTRACT_OK`：覆盖列表筛选、快照状态、只读 409、缺失 worktree 可读不可恢复 409、重名冲突 409、改名恢复 200、归档软删 204） |
| `git diff --check` / `git diff --check 048e468` | 通过（无空白/冲突标记问题） |

## Risks and conclusion / 风险与结论

- **结论**：变更已达到交付标准，前后端契约一致、全量自动化门禁与真实 HTTP 端到端路径全部通过。
- **待人工在真浏览器抽查项**：移动端抽屉下折叠「已归档」分区与只读横幅的视觉间距、以及桌面键盘焦点遍历（单元测试与构建已通过，未在本轮启动真实桌面浏览器交互点击）。
- **建议提交信息**（待用户确认后提交）：
  `feat(channel): support viewing, restoring, and deleting archived channels`
