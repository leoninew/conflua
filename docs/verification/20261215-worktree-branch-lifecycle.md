# Verification / 验证：worktree-branch-lifecycle

最后修改时间: 2026-12-15 21:19:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **意图与计划对齐**：对照 `docs/intent/20261215-worktree-branch-lifecycle.md`（`Accepted`）与 `docs/plan/20261215-worktree-branch-lifecycle.md`（`Accepted`，`r1`）完成全量真实 `git diff` 审查，所有变更严格落在规划范围之内，零越界修改，未执行 `git commit` 或覆盖本机外部已安装插件目录。
- **子任务交付与集成核对**（工作区 `D:/SourceCodes/mywork/conflua-1215-branch`，基线 `8b5c02f`，分支 `conflua/1215-branch`）：
  - **`T01`（`A01-T01`，频道 `T1` / `0SHPPDM7W00P2`，执行者 `后端开发` `0SHPQM4GM00BH`）**：交付 SQLite/PostgreSQL `0004_channel_base_branch` 双端迁移、领域校验、`GitWorktrees`、`ChannelService`、HTTP 路由与 `ChannelDeletionPartialError` 扩展及后端单测（含新增 `tests/unit/infrastructure/test_git_worktrees.py`）；主责审查全部 diff 与安全护栏并独立复跑后端检查与 1142 项单测通过，已验收（`accepted` / `done`）。
  - **`T02`（`A01-T02`，频道 `T2` / `0SHPPEDRR03XR`，执行者 `后端开发` `0SHPQM4GM00BH`）**：交付 `ConfluaClient`、CLI（`channel`/`room`/`worktree`）、本机 `worktree_local`、MCP 工具注册与注解、`plugins/conflua/skills/conflua/SKILL.md` 及新增 `tests/unit/interfaces/test_channel_worktree_interfaces.py`；主责逐文件审查 diff 并验证全部新增 CLI `--help` 与 MCP 契约一致，已验收（`accepted` / `done`）。
  - **`T03`（`A01-T03`，频道 `T3` / `0SHPPF8XG02AF`，执行者 `前端开发` `0SHPQNE2W01KB`）**：交付 `web/` 19 个修改/新增文件（API/Error 契约适配、创建弹窗基准分支与预览、右侧详情面板分支与基准分支展示、删除弹窗策略 3 预检与分级确认及 `worktreeCleanupFailure` 展示、中英文 i18n 与 8 个单测文件）；主责审查 diff 时顺手补齐了 `web/src/domains/channel/worktreeName.ts` 的分段尾点校验（`segment.endsWith(".")`）与对应单测以与后端 `normalize_worktree_base_branch` 完全对齐，独立复跑全量前端门禁与生产构建通过，已验收（`accepted` / `done`）。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | 新增 `migrations/sqlite/versions/0004_channel_base_branch.py`（`sqlite_channel_base_branch_20261215`）与 `migrations/postgresql/versions/0004_channel_base_branch.py`（`postgresql_channel_base_branch_20261215`）及 `.up.sql`；`migrations.py` 更新双端 `HEAD` 与前序升级集合；`ChannelRecord`/`Channel`/`new_channel` 透传 `base_branch`（JSON `baseBranch`）。`alembic heads`、`mypy migrations`、`test_sqlite_database.py`、`test_postgresql_persistence.py`、`test_schema_audit.py`、`tests/integration/test_schema_alignment.py` 全部通过。 |
| A02 | 通过 | `GET /api/room/{room_id}/worktree-context` 返回房间主目录 Git 状态、当前分支/短 commit 与排序去重分支列表（非 Git/非根返回 200 带 `errorCode`）；`POST /api/room/{room_id}/channel` 校验 `baseBranch`（非 worktree 报 `worktree_base_branch_requires_worktree`，非法报 `worktree_base_branch_invalid`，不存在报 `worktree_base_branch_not_found` 绝不回退 HEAD，留空沿用主目录 HEAD 并自动记录命名分支）；Web `ChannelCreateDialog.vue` + `useChannelCreation.ts` 仅在勾选 Worktree 时懒加载且不覆盖已手改/恢复草稿，预览同步展示目录、新分支与基准分支。 |
| A03 | 通过 | `web/src/domains/room/MessageDetails.vue` 对 Worktree 频道在「工作目录」下方展示「分支」（`channel.branch`）与「基准分支」（`channel.baseBranch`，为空时不显示），普通频道不展示；`web/tests/domains/room/MessageDetails.test.ts` 覆盖 3 类渲染场景。 |
| A04 | 通过 | `GET /api/channel/{channel_id}/worktree-removal-preview` 校验 linked worktree 身份（`--git-common-dir` 与 `--git-dir` 严格防护主仓库）、脏工作区计数、当前签出分支偏离、他处占用及 3 种安全合并条件（`branch_tip == base_commit` / 合入 `HEAD` / 合入 `base_branch`）；`DELETE /api/channel/{channel_id}` 在 DB 软删前完整拦截非法组合、脏目录、活跃频道保留会话、切分支/占用与未授权未合并分支（422/409，频道原样保留），目录或分支已手动删除时幂等通过。 |
| A05 | 通过 | 后端按「前置校验 → DB 软删 → 关闭会话 → 移除 Worktree（严禁 `--force`，缺失幂等 `prune`）→ 删除分支（跨基准分支复核 `safe_verified_tip`）」顺序执行；关会话失败跳过目录/分支清理，任一后置失败经 `channel_delete_partial`（`sessionCloseFailures` + `worktreeCleanupFailure`，超时返回 503，其余返回 409）回报。Web `api.ts` 放宽解析条件，`RoomDeleteDialog.vue` 展示预检摘要、默认不勾选移除目录、脏目录禁选、勾选时联动锁定关闭活跃会话并切换文案、按合并态分级确认并完整展示 `worktreeCleanupFailure`；双语 `zh-CN`/`en` 对称通过 `i18n.test.ts`。 |
| A06 | 通过 | `ConfluaClient` 新增 `room_worktree_context`、`channel_worktree_removal_preview` 并扩展 `channel_create`/`channel_delete`；CLI 补齐 `channel create --base-branch`、`channel delete` 清理选项、`channel worktree-preview`、`room worktree-context`、`worktree create --base-branch` 并通过 `--help` 冒烟；MCP 注册只读工具并暴露全部新参数 Schema 与严格参数校验；`plugins/conflua/skills/conflua/SKILL.md` 已同步更新。 |
| A07 | 通过 | 全量后端（`mypy src tests`、`mypy migrations`、`ruff check .`、`ruff format --check .`、`pytest tests/unit scripts/test_agent.py tests/integration/test_schema_alignment.py` 1181 passed）与全量前端（`typecheck`、`lint`、`format`、`test` 112 files / 842 passed、`build`）及 `git diff --check` 全部通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests` | 通过（`Success: no issues found in 451 source files`） |
| `uv run --locked --no-sync mypy migrations` | 通过（`Success: no issues found in 10 source files`） |
| `uv run --locked --no-sync ruff check .` | 通过（`All checks passed!`） |
| `uv run --locked --no-sync ruff format --check .` | 通过（`1051 files already formatted`） |
| `uv run --locked --no-sync alembic heads` | 通过（`sqlite_channel_base_branch_20261215 (head)`） |
| `uv run --locked --no-sync pytest tests/unit scripts/test_agent.py tests/integration/test_schema_alignment.py` | 通过（`1181 passed in 30.52s`） |
| CLI `--help` 冒烟（`channel create/delete/worktree-preview`、`room worktree-context`、`worktree create`） | 通过（全部选项与默认值与总计划一致） |
| `web/`: `corepack.cmd pnpm run typecheck` | 通过（`vue-tsc --build` 退出码 0） |
| `web/`: `corepack.cmd pnpm run lint` | 通过（0 errors / 0 warnings） |
| `web/`: `corepack.cmd pnpm run format` | 通过（`All matched files use Prettier code style!`） |
| `web/`: `corepack.cmd pnpm run test -- --reporter=default --silent=false --no-color` | 通过（`112 passed (112)`，`842 passed (842)`，零警告） |
| `web/`: `corepack.cmd pnpm run build` | 通过（`vite build --mode prod`，`built in 16.36s`） |
| `git diff --check` | 通过（退出码 0） |

## Risks and conclusion / 风险与结论

- **验收结论**：全部验收标准 `A01`–`A07` 均已通过，跨端契约（数据库双端迁移 / HTTP API / Web / Client / CLI / MCP / Skill）与质量门禁全部独立验证通过，准予交付用户终审。
- **未运行项与环境说明**：
  1. **真实 PostgreSQL 实库升级**：本地已通过 Alembic 离线 SQL、PostgreSQL 持久化单测及 `test_schema_alignment.py`，实际 PostgreSQL 实库升级待部署/集成环境验证；
  2. **真实浏览器与桌面端端到端点击联调**：前端已完成 842 项单元测试与生产构建，建议用户在启动本地服务后对创建弹窗（基准分支自动回填/切换）、右侧频道详情分支展示及 Worktree 删除弹窗（干净/脏目录/未合并强删）做一次端到端手感复核；
  3. **本机外部插件同步**：当前位于独立 worktree 分支 `conflua/1215-branch`（本机已安装插件指向主仓 `D:/SourceCodes/mywork/conflua`），未主动覆盖本机外部插件目录，待合回主分支或按用户指令执行 `make skill` / `make install`。
- **后续动作**：
  - 待用户确认是否创建 Git 提交（建议提交信息：`feat(worktree): support base branch creation, channel branch details, and safe worktree cleanup`）；
  - 待用户确认是否保留或清理本次临时拉起的 `后端开发`（`0SHPQM4GM00BH`）与 `前端开发`（`0SHPQNE2W01KB`）会话。
