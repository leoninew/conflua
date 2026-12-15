# Intent / 意图：worktree-branch-lifecycle

最后修改时间: 2026-12-15 20:51:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景与痛点**：
  1. 当前创建 Worktree 频道时，起点提交固定取房间主目录的当前 `HEAD`，无法从指定基准分支（如 `master`、`release/x`、`origin/develop`）切出独立 Worktree 频道，用户必须手动切主目录分支才能拉新任务。
  2. 数据库 `channels` 表虽已记录 `branch` 与 `base_commit`，但未记录创建时选用的基准分支名 `base_branch`；右侧频道详情面板仅展示 `workingPath`，未展示分支与基准分支名称。
  3. 当前删除 Worktree 频道仅做数据库软删与可选关闭会话，完全不清理磁盘上的 Worktree 目录和对应的 `conflua/<slug>` 分支，导致目录和分支持续堆积、同名英文短名无法复用；但粗暴删除又存在未提交改动丢失与未合并提交误删风险。
- **目标**：
  1. **基准分支创建能力**：创建 Worktree 频道时支持指定基准分支（默认取房间主目录当前分支，支持修改为任意合法本地/远程分支或引用），并持久记录到 `channels.base_branch`。
  2. **频道详情展示**：右侧频道详情面板对 Worktree 频道展示分支名（`branch`）与基准分支名（`baseBranch`）。
  3. **策略 3 删除清理闭环**：删除 Worktree 频道时提供只读预检与分级可控清理——可选移除 Worktree 目录（默认不勾选；脏工作区一律拦截不提供强删），勾选后按合并状态处理关联分支（已合并/无新提交默认勾选安全删；未合并默认保留并标注提交数，仅在用户显式二次确认时允许强制删除）。
  4. **全端一致**：同步覆盖数据库双端迁移（SQLite + PostgreSQL）、HTTP API、Web、Python Client、CLI、MCP 与 Conflua Skill 文档。
- **约束**：
  - 基准分支与 Worktree 清理**仅适用于 Worktree 频道**；普通频道共享房间主目录，继续保持完全不执行 Git 操作，不在右侧面板展示静态分支。
  - 归档频道（可恢复）与删除整个项目（Room）仍不自动删除磁盘 Worktree 目录和分支。
  - 删除 Worktree 目录前必须先关闭关联会话，严禁强制删除含未提交/未跟踪改动（dirty）的工作目录，严禁删除用户在目录内手动切换出的外部非频道分支。

## Scope / 范围

### 包含
1. **数据存储与模型（SQLite + PostgreSQL 双端迁移）**：
   - `channels` 表新增可空列 `base_branch`（历史记录与普通频道为 `NULL`）；同步更新 Alembic 双端迁移脚本、`MIGRATION_HEAD` / `POSTGRESQL_MIGRATION_HEAD`、`migrations/README.md`、ORM 模型、领域模型 `Channel`、HTTP DTO 与前端类型。
2. **创建 Worktree 频道：基准分支**：
   - 新增只读接口 `GET /api/room/{room_id}/worktree-context`，读取房间主目录（`room.workspace_path`）的 Git 仓库状态、当前分支（detached HEAD 返回短 commit SHA）及可用本地/远程分支列表。
   - 扩展 `POST /api/room/{room_id}/channel`（`CreateChannel.baseBranch`）：非 worktree 传入时拒绝；传入时按 Git 引用严格解析提交（不存在直接报错，不静默回退到 HEAD）；留空时沿用房间主目录 `HEAD` 并在主目录处于命名分支时自动记录其分支名到 `base_branch`。
   - Web `ChannelCreateDialog.vue` 勾选「创建 Git worktree」后按需加载房间 Git 上下文，展示「基准分支」文本框（默认填入当前分支或短 SHA，支持输入建议与自由输入，异步返回不覆盖用户已编辑值），并在预览中同时展示目录、新分支与基准分支。
3. **右侧频道详情面板展示**：
   - `MessageDetails.vue` 对 Worktree 频道展示「分支」（`channel.branch`）与「基准分支」（`channel.baseBranch`，历史为空时不展示该行）。
4. **删除 Worktree 频道：策略 3（预检 + 分级可控）**：
   - 新增只读预检接口 `GET /api/channel/{channel_id}/worktree-removal-preview`，检测目录存在性、linked worktree 身份、工作区脏状态、当前签出分支是否仍为 `channel.branch`、分支是否被其他 worktree 占用，以及相对主目录 `HEAD` / 创建时 `baseBranch` / `baseCommit` 是否已合并或无新提交。
   - 扩展 `DELETE /api/channel/{channel_id}` 参数：`remove_worktree` / `delete_branch` / `force_delete_branch`（默认均为 `false`）。前置只读校验不通过（如脏工作区、未授权未合并分支、分支已被外部切换、活跃频道要求保留会话）时直接 409/422 拒绝且不删除频道；软删后按「关闭会话 → 移除目录（已不存在则幂等 prune）→ 删除分支（已不存在则幂等跳过）」顺序执行，后置失败统一通过 `channel_delete_partial`（扩展 `worktreeCleanupFailure`）回报。
   - Web `RoomDeleteDialog.vue` 对 Worktree 频道加载预检摘要，默认不勾选「同时移除 Git worktree 目录」，脏目录禁止勾选并说明原因；勾选移除目录时联动关闭活跃会话，并按分支合并状态展示默认安全删或需显式二次确认的强制删除未合并分支选项，同时支持展示 `worktreeCleanupFailure` 部分失败状态。
5. **Client / CLI / MCP / Skill 同步**：
   - `ConfluaClient`、CLI（`conflua channel create/delete/worktree-preview`、`conflua room worktree-context`、`conflua worktree create --base-branch`）、MCP（`channel_create`、`channel_delete`、`room_worktree_context`、`channel_worktree_removal_preview`）与 `plugins/conflua/skills/conflua/SKILL.md` 同步透传与更新。

### 不包含
- 不为普通频道提供 `git checkout` 切分支能力；
- 不提供「直接签出已有分支而不新建 `conflua/<slug>`」的 Worktree 创建模式；
- 不提供强制删除脏工作区（`git worktree remove --force`）能力；
- 归档频道、恢复频道及删除整个项目（Room）不自动删除 Worktree 目录或 Git 分支；
- 不迁移或回填历史已有 Worktree 频道的 `base_branch` 值。

## Acceptance criteria / 验收标准

- **A01（双端迁移与通道模型）**：SQLite 与 PostgreSQL 迁移均可从 `0003_task_timing` 平滑升级到 `0004_channel_base_branch`，为 `channels` 增加可空列 `base_branch` 且保留已有数据；`Channel` JSON 与仓储读写完整透传 `baseBranch`（旧记录与普通频道为 `null`），`mypy migrations` 与持久化/Schema 审计测试通过。
- **A02（基准分支查询与 Worktree 创建）**：
  - `GET /api/room/{room_id}/worktree-context` 返回房间主目录的 Git 状态、当前分支（detached HEAD 返回短 commit）及有序去重分支列表；非 Git 目录或非仓库根优雅返回 200 状态标识而非 500；
  - `POST /api/room/{room_id}/channel` 支持可选 `baseBranch`：非 worktree 传入报 `worktree_base_branch_requires_worktree`，非法/不存在引用报 `worktree_base_branch_invalid` / `worktree_base_branch_not_found` 且绝不回退 HEAD；合法基准分支从该引用提交切出 `conflua/<slug>` 并记录 `baseBranch` 与 `baseCommit`；留空时默认取房间主目录当前 HEAD 并在命名分支下自动记录 `baseBranch`；
  - Web 创建弹窗仅在勾选 Worktree 时按需加载基准分支默认值（不覆盖已手改值），展示目录/分支/基准分支预览，并将 `baseBranch` 纳入表单校验与 `unknown` 态恢复。
- **A03（右侧频道详情展示）**：右侧频道详情面板（`MessageDetails.vue`）对 Worktree 频道展示 `分支`（`branch`）和 `基准分支`（`baseBranch` 有值时展示）；普通频道不展示静态分支行。
- **A04（Worktree 删除预检与前置安全护栏）**：
  - `GET /api/channel/{channel_id}/worktree-removal-preview` 准确识别目录存在性、linked worktree 身份、工作区脏状态（含 modified/staged/untracked）、分支偏离（手动 `git checkout` 切到他分支）、他处占用及合并状态（同时认可无新提交 `HEAD == base_commit`、已合入主目录 `HEAD`、已合入创建时 `base_branch`）；
  - `DELETE /api/channel/{channel_id}` 在 `remove_worktree=true` 时，对脏目录、非本仓目录、活跃频道传 `close_session=false`、以及 `delete_branch=true` 遇分支偏离/他处占用/未合并且 `force_delete_branch=false` 均在 DB 软删前拒绝（409/422），频道保持原样；目录或分支已手动删除时幂等通过。
- **A05（策略 3 删除执行、部分失败与 Web 交互）**：
  - 校验通过时按「DB 软删 → 关闭会话 → 移除 Worktree 目录 → 删除分支」顺序执行；已合并/无新提交分支可安全删（含合入 `base_branch` 而非 `HEAD` 的场景），未合并分支仅在 `force_delete_branch=true` 时强制删除；若关会话失败则跳过目录/分支清理；任一后置步骤失败均通过 `channel_delete_partial`（含 `sessionCloseFailures` 与 `worktreeCleanupFailure`）明确回报；
  - Web `RoomDeleteDialog.vue` 展示预检摘要，默认不勾选「同时移除 Git worktree 目录」，脏目录禁用移除并提示原因；勾选移除时联动锁定关闭活跃会话，并根据合并状态展示默认安全删或需显式勾选的未合并强删确认；部分失败时锁定弹窗并清晰展示未清理路径/分支；中英文 i18n 完整同步。
- **A06（Client / CLI / MCP / Skill 同步）**：`ConfluaClient`、CLI（`conflua channel create/delete/worktree-preview`、`conflua room worktree-context`、`conflua worktree create --base-branch`）、MCP（`channel_create`、`channel_delete`、`room_worktree_context`、`channel_worktree_removal_preview`）与 `plugins/conflua/skills/conflua/SKILL.md` 完整透传参数与返回契约，且通过对应单测。
- **A07（质量门禁与测试）**：后端 `mypy src tests`、`mypy migrations`、`ruff check .`、`ruff format --check .`、`pytest tests/unit scripts/test_agent.py` 与前端 `typecheck`、`lint`、`format`、`test`、`build` 及 `git diff --check` 全部通过，覆盖新增路径与边界单测。

## Workload and decomposition / 工作量与拆分

- 本变更跨越数据库双端迁移、Git 适配与频道服务、CLI/MCP/Skill 接口层以及前端 Web 弹窗与详情面板，范围清晰、目录边界明确，拆分为 **3 个子任务 + 1 个整体验证收口**（其中 `T01` 与 `T03` 依据总计划锁定的 HTTP JSON 契约可完全并行，`T02` 依赖 `T01` 的领域规则与接口实现）：
  - `T01`：`backend-worktree-core-and-http`（双端迁移、领域规则、`GitWorktrees`、`ChannelService`、HTTP 路由与部分失败异常 + 后端单测；验收 A01、A02、A04、A05、A07）
  - `T02`：`cli-mcp-and-skill-parity`（Python Client、CLI、本机 `worktree_local`、MCP 注册、Skill 文档 + 接口单测；前置依赖 `T01`；验收 A06、A07）
  - `T03`：`web-worktree-branch-ui`（前端 API/Error 契约、创建弹窗基准分支、右侧详情分支展示、删除弹窗策略 3 交互、双语 i18n + 前端单测；与 `T01` 并行；验收 A02、A03、A04、A05、A07）

## Questions and decisions / 未决问题与决定

全部需求决策已在频道 `0SHPEDF7G00FC` 与 `用户`（`0SHPEDYP0018G`）确认完毕：
1. **创建语义**（`seq: 3`）：仅在切出 Worktree 频道时提供「基准分支」能力，不给普通频道做 `git checkout`，不做直接签出已有分支模式。
2. **删除清理策略**（`seq: 5`、`seq: 7`）：采用策略 3（只读预检 + 分级可控）；「同时移除 Git worktree 目录」默认**不勾选**；脏工作区（未提交/未跟踪改动）**一律拦截拒绝移除目录**，不提供强制删脏目录；未合并分支默认保留并提示未合并提交数，仅用户显式二次确认时允许 `git branch -D` 强制删除。
3. **基准分支默认来源**（`seq: 5`）：统一取**房间主目录**（`room.workspace_path`）的当前分支（detached HEAD 时回填短 commit SHA）。
4. **渠道范围**（`seq: 5`）：同步覆盖 Web + HTTP API + CLI + MCP（及 Skill 文档）。
5. **持久化与详情展示**（`seq: 5`）：数据库 `channels` 表新增 `base_branch` 列记录基准分支名称，右侧频道详情面板展示分支名与基准分支名。

## Risks and review / 风险与审查记录

- **风险 1（跨基准分支与 Squash Merge 的合并判断）**：`git branch -d` 仅检查分支是否合入主目录当前 `HEAD`；当用户从 `master` 切出并合回 `master` 而主目录停在 `develop` 时，需先经后端 `merge-base --is-ancestor` 核实已合入 `base_branch` 或无新提交（`branch_tip == base_commit`），再执行安全受控删除；Squash Merge 场景则通过策略 3 的显式二次确认出口覆盖。
- **风险 2（Windows 文件句柄锁定与部分失败）**：活跃 Agent 进程占用 worktree 目录会导致 `git worktree remove` 失败；必须先关闭关联会话再移除目录，若会话关闭失败则跳过目录/分支清理，并在 `channel_delete_partial` 中如实回报 `sessionCloseFailures` 与 `worktreeCleanupFailure`。前端 `web/src/services/api.ts` 需同步放宽 `channel_delete_partial` 解析条件，避免仅出现 `worktreeCleanupFailure`（无 `sessionCloseFailures`）时被吞成普通错误。
- **风险 3（Git 参数注入与外部目录误删）**：基准分支名与删除目标路径均需做严格规范校验并使用 `--end-of-options` / `--` 传参；删除目录前必须核验其 `--git-common-dir` 与房间主仓库一致且绝不等于主仓库根目录自身。
- **用户确认与授权**：频道 `0SHPEDF7G00FC` `seq: 1` 发起评估，`seq: 3` 确定基准分支 + 删除分支处理方向，`seq: 5` 确认 4 项核心决定，`seq: 7` 确认 2 项安全默认细节并授权按 SpecFlow 记录任务（尚未授权派发实施或 `git commit`）。
