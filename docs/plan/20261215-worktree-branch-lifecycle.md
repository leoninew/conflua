# Plan / 计划：worktree-branch-lifecycle

最后修改时间: 2026-12-15 21:19:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261215-worktree-branch-lifecycle.md`（审查状态：`Accepted`）
- 覆盖验收标准：`A01`、`A02`、`A03`、`A04`、`A05`、`A06`、`A07`
- 仓库基线：`8b5c02f`（分支 `conflua/1215-branch`，工作区 `D:/SourceCodes/mywork/conflua-1215-branch`）

## Technical decisions / 技术设计与决策

### 1. 数据库双端迁移与通道模型（对应 A01）
- **SQLite 迁移**：
  - 新增 `migrations/sqlite/versions/0004_channel_base_branch.py`（`revision = "sqlite_channel_base_branch_20261215"`，`down_revision = "sqlite_task_timing_20261203"`）
  - 新增 `migrations/sqlite/sql/0004_channel_base_branch/01_channel_base_branch.up.sql`：`ALTER TABLE channels ADD COLUMN base_branch TEXT;`
- **PostgreSQL 迁移**：
  - 新增 `migrations/postgresql/versions/0004_channel_base_branch.py`（`revision = "postgresql_channel_base_branch_20261215"`，`down_revision = "postgresql_task_timing_20261203"`）
  - 新增 `migrations/postgresql/sql/0004_channel_base_branch/01_channel_base_branch.up.sql`：`ALTER TABLE channels ADD COLUMN base_branch TEXT;`
- **迁移头与文档同步**：
  - 更新 `src/conflua/infrastructure/persistence/migrations.py` 的 `MIGRATION_HEAD` 与 `POSTGRESQL_MIGRATION_HEAD`，以及 `migrations/README.md` 版本说明。
- **ORM / 领域模型 / Mapper**：
  - `ChannelRecord`（`src/conflua/infrastructure/persistence/schema/models.py`）新增 `base_branch: Mapped[str | None] = mapped_column(Text)`；
  - `Channel`（`src/conflua/domain/rooms/models/rooms.py`）新增 `base_branch: str | None = None`（JSON 别名自动为 `baseBranch`）；
  - `new_channel`（`src/conflua/domain/rooms/channels.py`）新增 `base_branch: str | None = None` 参数；
  - `channel_from_model`（`mappers.py`）与 `ChannelRepository.insert`（`repositories/channels.py`）基于 `Channel.model_fields` / `model_dump` 自动映射，同步核验单元测试与 `test_schema_audit.py`、`test_sqlite_database.py`、`test_postgresql_persistence.py`。

### 2. 领域校验与 Git 适配扩展（对应 A02、A04、A05）
- **`src/conflua/domain/rooms/worktrees.py`**：
  - 新增 `normalize_worktree_base_branch(value: str) -> str`：去首尾空白，拒绝空串、空白符、控制字符、`-` 开头（防 Git 参数注入）、`@`、`..`、`@{`、`//`、首尾 `/`、末尾 `.`、`~^:?*[\` 以及 `.` 开头或 `.lock` 结尾的路径段；非法抛出 `RoomInputError("基准分支或引用不符合 Git 命名规范", code="worktree_base_branch_invalid")`。
- **`WorktreeDriver`（`src/conflua/application/channels/ports.py`）与 `GitWorktrees`（`src/conflua/infrastructure/git/worktrees.py`）**：
  - 保留既有 `inspect`、`available`、`create`、`verify` 向后兼容，新增结构化方法与结果 dataclass：
    1. `context(source: str) -> WorktreeRepositoryContext`：检查 `source` 是否 Git 仓库及仓库根目录、读取当前分支（`symbolic-ref --quiet --short HEAD`）、`HEAD^{commit}` 与短 SHA（`rev-parse --short HEAD`）、去重有序分支列表（当前分支置顶，后接排序本地分支 `refs/heads/*` 与远程追踪分支 `refs/remotes/*` 并排除 `*/HEAD`）；非 Git / 非根 / 无提交 / 无 git 时返回带 `error_code` 的结果而不抛 500。
    2. `resolve_base(source: str, base_branch: str | None) -> ResolvedWorktreeBase`：先校验 `source` 为仓库根目录；当 `base_branch` 非空时用 `git rev-parse --verify --end-of-options <base_branch>^{commit}` 解析提交（找不到抛出 `RoomInputError(..., code="worktree_base_branch_not_found")`，**绝不回退 HEAD**），记录 `base_branch=base_branch`；当 `base_branch` 为 `None` 时解析 `HEAD^{commit}` 并读取当前分支名（detached HEAD 时 `base_branch=None`）。
    3. `preview_removal(source: str, path: str, *, branch: str | None, base_branch: str | None, base_commit: str | None) -> WorktreeRemovalState`：
       - 检查 `Path(path)` 是否存在；若存在，验证 `--show-toplevel` 匹配 `path`、与 `source` 共享 `--git-common-dir` 且规范路径不等于 `source`（防止误删主仓库）；
       - 检查脏状态：`git -C <path> status --porcelain=v1 --untracked-files=normal`（非空即 `is_dirty=True` 并计数）；
       - 检查当前签出分支：`git -C <path> symbolic-ref --quiet --short HEAD`，比对 `branch` 得到 `branch_matches_channel`；
       - 检查 `branch` 是否存在于 `refs/heads/<branch>`，并经 `git -C <source> worktree list --porcelain` 判断是否正被其他 worktree 签出（`branch_checked_out_elsewhere`）；
       - 判断分支是否可安全删除（`is_branch_merged_or_unchanged`）：满足以下任意一条即为 `True`（`unmerged_commit_count = 0`）：
         1. `base_commit` 存在且 `branch_tip == base_commit`；
         2. `git merge-base --is-ancestor <branch_tip> HEAD` 返回 0；
         3. `base_branch` 存在且可解析为有效 commit，且 `git merge-base --is-ancestor <branch_tip> <base_branch>^{commit}` 返回 0。
       - 否则 `is_branch_merged_or_unchanged = False`，用 `git rev-list --count <branch_tip> --not <有效基准提交集合>` 计算 `unmerged_commit_count`（至少为 1）。
    4. `remove_worktree(source: str, path: str) -> None`：目录存在时执行 `git -C <source> worktree remove -- <path>`（**严禁传 `--force`**）；目录不存在时执行 `git -C <source> worktree prune` 幂等清理元数据；超时抛 `worktree_operation_uncertain`，失败抛 `worktree_remove_failed`。
    5. `delete_branch(source: str, branch: str, *, force: bool, safe_verified_tip: str | None = None) -> None`：分支不存在时幂等返回；若 `force=True` 执行 `git branch -D -- <branch>`；若 `force=False`：优先执行 `git branch -d -- <branch>`，仅当调用前已确认 `branch` 指向 `safe_verified_tip` 且已合入 `base_branch` 或等于 `base_commit`（非主目录 `HEAD`）时复核当前 ref tip 仍等于 `safe_verified_tip` 后执行 `git branch -D -- <branch>`，避免跨基准分支误拒。

### 3. HTTP JSON 契约与错误码锁定（供 `T01`、`T02`、`T03` 严格对齐）

#### 3.1 `GET /api/room/{room_id}/worktree-context`
- HTTP `200`，响应 DTO `RoomWorktreeContext`（camelCase）：
  ```json
  {
    "isGitRepo": true,
    "isRepositoryRoot": true,
    "currentBranch": "develop",
    "headCommit": "8b5c02f...",
    "headShortCommit": "8b5c02f",
    "branches": ["develop", "master", "origin/develop"],
    "errorCode": null
  }
  ```
- 房间不存在时返回 `404 room_not_found`；非 Git 目录/非仓库根/无 git/无提交返回 `200`，`errorCode` 取 `"worktree_git_unavailable" | "worktree_repository_root_required" | "worktree_git_failed"`。

#### 3.2 `POST /api/room/{room_id}/channel`
- 请求体 `CreateChannel` 新增可选字段 `baseBranch?: string | null`；
- 响应体 `Channel` 新增字段 `baseBranch: string | null`；
- 新增错误码（422 `RoomInputError`）：
  - `worktree_base_branch_requires_worktree`
  - `worktree_base_branch_invalid`
  - `worktree_base_branch_not_found`

#### 3.3 `GET /api/channel/{channel_id}/worktree-removal-preview`
- 仅限 worktree 频道（普通频道返回 `422 channel_not_worktree`；频道不存在返回 `404 channel_not_found`）；
- HTTP `200`，响应 DTO `WorktreeRemovalPreview`（camelCase）：
  ```json
  {
    "channelId": "0SH...",
    "workingPath": "D:/.../conflua-ai-mcp",
    "branch": "conflua/ai-mcp",
    "baseBranch": "develop",
    "baseCommit": "8b5c02f...",
    "directoryExists": true,
    "isValidWorktree": true,
    "isDirty": false,
    "uncommittedChangesCount": 0,
    "currentBranch": "conflua/ai-mcp",
    "branchMatchesChannel": true,
    "branchExists": true,
    "branchCheckedOutElsewhere": false,
    "unmergedCommitCount": 0,
    "isBranchMergedOrUnchanged": true,
    "canRemoveWorktree": true,
    "worktreeBlockReason": null,
    "canDeleteBranch": true,
    "requiresForceDeleteBranch": false,
    "branchBlockReason": null
  }
  ```
- `worktreeBlockReason` 枚举值：`null | "worktree_dirty" | "worktree_identity_mismatch" | "worktree_git_unavailable" | "worktree_git_failed"`；
- `branchBlockReason` 枚举值：`null | "worktree_branch_missing" | "worktree_branch_switched" | "worktree_branch_in_use" | "worktree_git_unavailable" | "worktree_git_failed"`。

#### 3.4 `DELETE /api/channel/{channel_id}`
- 查询参数：
  - `close_session: bool = True`（既有）
  - `remove_worktree: bool = False`
  - `delete_branch: bool = False`
  - `force_delete_branch: bool = False`
- 前置校验（**DB 软删之前**，拒绝时频道与成员原样保留）：
  - `force_delete_branch=True` 且 `delete_branch=False` → `422 worktree_force_delete_requires_delete_branch`
  - `delete_branch=True` 且 `remove_worktree=False` → `422 worktree_delete_branch_requires_remove_worktree`
  - 非 worktree 频道传 `remove_worktree=True` → `422 channel_not_worktree`
  - 活跃 worktree 频道存在绑定 agent 会话且 `remove_worktree=True` 且 `close_session=False` → `409 worktree_remove_requires_close_session`
  - 预检目录不合法/脏工作区 → `409 worktree_identity_mismatch` / `409 worktree_dirty`
  - `delete_branch=True` 且分支存在时：分支已切换 → `409 worktree_branch_switched`；分支在他处占用 → `409 worktree_branch_in_use`；存在未合并提交且 `force_delete_branch=False` → `409 worktree_branch_unmerged`
- 执行顺序：前置校验 → DB 软删（频道/成员/pending 投递 + 目录事件）→ 关闭未引用会话 →（若会话全部关闭成功）移除 Worktree 目录（不存在则幂等 prune）→（若上步成功且 `delete_branch=True` 且分支存在）删除分支。
- **部分失败契约扩展（`ChannelDeletionPartialError` → `channel_delete_partial`）**：
  - 新增可选 `worktreeCleanupFailure`（未请求清理或清理成功时省略/`null`）；`sessionCloseFailures` 仍保持数组（仅 worktree 清理失败时为 `[]`）：
    ```json
    {
      "code": "channel_delete_partial",
      "error": "频道已删除，但部分关联会话或 Worktree 资源未能完成清理",
      "requestId": "req_...",
      "outcome": "partial",
      "channelId": "0SH...",
      "sessionCloseFailures": [],
      "worktreeCleanupFailure": {
        "stage": "worktree",
        "code": "worktree_remove_failed",
        "message": "...",
        "path": "D:/.../conflua-ai-mcp",
        "branch": "conflua/ai-mcp"
      }
    }
    ```
  - `stage` 取值：`"worktree" | "branch"`；`code` 覆盖 `worktree_cleanup_skipped_session_open`、`worktree_remove_failed`、`worktree_branch_delete_failed`、`worktree_operation_uncertain`、`worktree_git_unavailable`；出现 `worktree_operation_uncertain` 或 `SessionCloseUnknownError` 时返回 `503`，其余部分失败返回 `409`。

### 4. Client / CLI / MCP / Skill 同步（对应 A06）
- `src/conflua/interfaces/_client_rooms.py`：
  - 新增 `room_worktree_context(room_id: str)` 与 `channel_worktree_removal_preview(channel_id: str)`；
  - `channel_create(..., base_branch: str | None = None)` 透传 `"baseBranch"`；
  - `channel_delete(channel_id: str, close_session: bool = True, remove_worktree: bool = False, delete_branch: bool = False, force_delete_branch: bool = False)` 透传 query 参数并在 `close_session or remove_worktree` 时使用 `BATCH_RUNTIME` 超时。
- CLI：
  - `src/conflua/interfaces/cmds/channel.py`：`channel create` 新增 `--base-branch`；`channel delete` 新增 `--remove-worktree/--no-remove-worktree`、`--delete-branch/--no-delete-branch`、`--force-delete-branch`；新增 `channel worktree-preview <channel_id>`；
  - `src/conflua/interfaces/cmds/room.py`：新增 `room worktree-context <room_id>`；
  - `src/conflua/interfaces/cmds/worktree.py` 与 `worktree_local.py`：`conflua worktree create` 新增可选 `--base-branch`，复用 `normalize_worktree_base_branch` 与 `resolve_base`。
- MCP（`src/conflua/interfaces/mcp.py`）：
  - `room_worktree_context` 与 `channel_worktree_removal_preview` 加入 `READ_TOOLS`、`UNSCOPED_TOOLS`、`_STRICT_TOOLS`；
  - `channel_create` 与 `channel_delete` 自动从 `ConfluaClient` 签名暴露新参数；
  - 核对 `_STRICT_TOOLS` / `_OPEN_WORLD_TOOLS` 与既有 MCP 契约测试。
- Skill（`plugins/conflua/skills/conflua/SKILL.md`）：同步补充 `base_branch`、`room_worktree_context`、`channel_worktree_removal_preview`、`channel_delete` 清理参数及 `worktreeCleanupFailure` 恢复规则。

### 5. Web 界面与国际化（对应 A02、A03、A04、A05）
- **API 与 Store 层**：
  - `web/src/services/channelApi.ts`：扩展 `Channel.baseBranch`、`CreateChannel.baseBranch`、`DeleteChannelOptions`（`removeWorktree` / `deleteBranch` / `forceDeleteBranch`），新增 `RoomWorktreeContext`、`WorktreeRemovalPreview`、`fetchRoomWorktreeContext`、`fetchWorktreeRemovalPreview`（删除传 `removeWorktree` 时沿用 `HTTP_TIMEOUT_MS.batchRuntime`）；
  - `web/src/services/api.ts`：扩展 `WorktreeCleanupFailure` 与 `ChannelDeletionPartial.worktreeCleanupFailure`，将 `channel_delete_partial` 识别条件放宽为「`sessionCloseFailures` 非空 **或** `worktreeCleanupFailure` 存在」；
  - `web/src/stores/channels.ts`：`remove` 透传完整 `DeleteChannelOptions`。
- **创建频道弹窗（`ChannelCreateDialog.vue`、`useChannelCreation.ts`、`worktreeName.ts`）**：
  - `worktreeName.ts` 新增 `validateWorktreeBaseBranch` 与 `previewWorktreeBranchName` 纯函数（与后端 `normalize_worktree_base_branch` 保持一致）；
  - `useChannelCreation.ts` 新增 `baseBranch`、`worktreeContext`、`worktreeContextLoading`、`baseBranchTouched`：仅在 `useWorktree` 为 `true` 时懒加载 `fetchRoomWorktreeContext(roomId)`，未编辑时回填 `currentBranch ?? headShortCommit ?? ""`，并将 `baseBranch` 纳入 `sessionStorage` pending 恢复与提交载荷；
  - `ChannelCreateDialog.vue` 勾选 Worktree 后在短名之上展示「基准分支」输入框（配 `<datalist>` 建议列表、清晰字段错误与清空按钮），预览文案升级为展示目录、新分支 `conflua/<slug>` 与基准分支（存在时）。
- **右侧频道详情面板（`MessageDetails.vue`）**：
  - 在 `v-if="isWorktreeChannel(channel)"` 区块内新增「分支」（`channel.branch` 有值时展示）与「基准分支」（`channel.baseBranch` 有值时展示），普通频道不展示。
- **删除频道弹窗（`RoomDeleteDialog.vue`、`roomDeleteDialog.ts`、`useResourceDelete.ts`）**：
  - 打开 Worktree 频道删除弹窗时调用 `fetchWorktreeRemovalPreview(channel.id, signal)`（带加载态、错误态与 `AbortController` 清理）；
  - 展示精炼的 Worktree 状态卡片/摘要（路径、分支、脏工作区提示或未合并提交数提示、外部切分支/目录已不存在提示）；
  - 选项区：
    1. `[ ] 同时移除 Git worktree 目录`（**默认不勾选**；预检加载中/失败或 `!preview.canRemoveWorktree` 时禁用并展示具体阻塞原因；勾选且目标为活跃频道时自动勾选并锁定「关闭未引用会话」）；
    2. 勾选上项后动态更新顶部说明文案（不再显示“工作目录不受影响”）；
    3. 勾选上项且 `preview.branchExists` 时显示分支处理：
       - `canDeleteBranch && !requiresForceDeleteBranch`：默认勾选 `[x] 同时删除分支 {branch}`；
       - `canDeleteBranch && requiresForceDeleteBranch`：醒目标示有 `{count}` 个未合并提交，**默认不勾选**，提供二次确认 `[ ] 强制删除未合并分支 {branch}（不可恢复）`；
       - `!canDeleteBranch`（如外部已切换分支或他处占用）：不提供删除勾选并展示只读原因说明。
  - 部分失败态同时渲染 `sessionCloseFailures` 与 `worktreeCleanupFailure`（清晰展示阶段、路径、分支与本地化错误原因）。
- **双语 i18n**：同步更新 `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts`（含全部新标签、提示、确认文案与后端错误码映射）。

## Implementation steps / 实施步骤

1. **并行执行 `T01`（后端核心 + 双端迁移 + HTTP API）与 `T03`（Web 界面 + i18n）**：
   - `T01` 仅修改 `migrations/`、`src/conflua/domain/`、`src/conflua/application/`、`src/conflua/infrastructure/`、`src/conflua/interfaces/http/` 与后端单测，严格遵守本计划第 1–3 节契约；
   - `T03` 仅修改 `web/`，严格对齐本计划第 3、5 节锁定的 HTTP JSON 与错误码契约；
2. **执行 `T02`（Client / CLI / MCP / Skill，依赖 `T01` 验收通过）**：
   - 仅修改 `src/conflua/interfaces/_client_rooms.py`、`src/conflua/interfaces/cmds/`、`src/conflua/interfaces/worktree_local.py`、`src/conflua/interfaces/mcp.py`、`plugins/conflua/skills/` 及接口单测，复用 `T01` 落地的领域规则与 HTTP 接口；
3. **主责集成审查与整体验证（频道 `T4`）**：
   - 审查 `T01`、`T02`、`T03` 真实 diff 与跨端契约一致性；
   - 运行全量后端检查/测试、前端检查/测试/构建与 `git diff --check`；
   - 按需执行 `uv run --no-project python scripts/refresh_plugin.py` 刷新本机插件；
   - 生成并填写 `docs/verification/20261215-worktree-branch-lifecycle.md`。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：`r1` ｜ 协调根 `D:/SourceCodes/mywork/conflua-1215-branch` ｜ 主责 `产品`（`0SHPEG7EM02CG`，频道 `0SHPEDF7G00FC`）
- 阶段授权：频道 `0SHPEDF7G00FC` `seq: 5` 确认 4 项核心决定，`seq: 7` 确认 2 项安全默认细节并授权按 SpecFlow 记录任务，`seq: 9` 授权按 Lead 规范拉起 `antigravity + gemini-4-neon (high)` 成员开展并行开发、统筹与验收（未授权自动 `git commit`）。
- 频道任务板同步：动态负责人与执行状态登记在频道 `0SHPEDF7G00FC`（`T1`=`0SHPPDM7W00P2` 对应 `T01`、`T2`=`0SHPPEDRR03XR` 对应 `T02`、`T3`=`0SHPPF8XG02AF` 对应 `T03`、`T4`=`0SHPPFXN801GF` 对应整体验证与收口）。

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01 | `docs/task/20261215-worktree-branch-lifecycle/T01-backend-worktree-core-and-http.md` | 无（基线 `8b5c02f`） | SQLite/PostgreSQL `0004_channel_base_branch` 迁移、领域校验、`GitWorktrees`、`ChannelService`、HTTP 路由与 `ChannelDeletionPartialError` 扩展 + 后端单测（A01、A02、A04、A05、A07） |
| T02 | `docs/task/20261215-worktree-branch-lifecycle/T02-cli-mcp-and-skill-parity.md` | `T01`（需 `T01` 已验收的领域规则、Git 驱动与 HTTP 契约） | `ConfluaClient`、CLI（`channel`/`room`/`worktree`）、MCP 工具暴露与注解、`plugins/conflua/skills/conflua/SKILL.md` + 接口单测（A06、A07） |
| T03 | `docs/task/20261215-worktree-branch-lifecycle/T03-web-worktree-branch-ui.md` | 无（基线 `8b5c02f`，遵循本计划第 3 节锁定契约，可与 `T01` 并行） | `channelApi`/`api`/`channels` store 适配、创建弹窗基准分支、右侧详情分支展示、删除弹窗策略 3 预检与分级确认及部分失败展示、中英文 i18n + 前端单测（A02、A03、A04、A05、A07） |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 后端开发（`0SHPQM4GM00BH`） | `A01-T01` | 基线 `8b5c02f` + 后端/迁移 25 文件工作区变更 | 主责核查真实 diff 与双端迁移，独立复跑 `mypy`（src/tests/migrations）、`ruff`、`pytest`（1142 passed）全部通过 |
| T02 | accepted | 后端开发（`0SHPQM4GM00BH`） | `A01-T02` | 基线 `8b5c02f` + 客户端/CLI/MCP/Skill 9 文件变更 | 主责逐文件审查 diff 并验证 CLI 冒烟、MCP 契约与全量 1181 项后端/脚本测试通过 |
| T03 | accepted | 前端开发（`0SHPQNE2W01KB`） | `A01-T03` | 基线 `8b5c02f` + `web/` 19 文件工作区变更 | 主责审查真实 diff 并独立复跑 `format`/`lint`/`typecheck`/112 文件 842 单测/`build` 全通，顺手补齐 `worktreeName.ts` 分段尾点校验与后端对齐 |

- 集成顺序与责任：`T01`（后端核心 + 迁移 + HTTP）与 `T03`（`web/`）可写范围完全互斥，可并行执行；`T02`（`interfaces/` 客户端/CLI/MCP 与 `plugins/`）在 `T01` 验收后串行接入以共享 `domain/rooms/worktrees.py` 与 `infrastructure/git/worktrees.py` 的新签名。三项交付后由主责统一审查 diff 并完成 `T4` 整体验证。
- 分配历史：
  - `2026-12-15 20:55:30`：`T01`（频道 `T1`）分配给 `后端开发`（`0SHPQM4GM00BH`，`A01-T01`，`antigravity/gemini-4-neon/high`）；`T03`（频道 `T3`）分配给 `前端开发`（`0SHPQNE2W01KB`，`A01-T03`，`antigravity/gemini-4-neon/high`）；依据频道 `0SHPEDF7G00FC` `seq: 9`。
  - `2026-12-15 21:11:30`：`T01`、`T03` 均验收通过；`T02`（频道 `T2`）正式派发给 `后端开发`（`0SHPQM4GM00BH`，`A01-T02`），依据频道 `0SHPEDF7G00FC` `seq: 9`。

## Checks and review / 检查与审查记录

- **后端检查入口**：
  - `uv run --locked --no-sync mypy src tests`
  - `uv run --locked --no-sync mypy migrations`
  - `uv run --locked --no-sync ruff check .`
  - `uv run --locked --no-sync ruff format --check .`
  - `uv run --locked --no-sync pytest tests/unit scripts/test_agent.py`
  - 专项迁移/契约测试：`tests/unit/domain/test_worktrees.py`、`tests/unit/application/test_channel_service.py`、`tests/unit/interfaces/http/test_channels_routes.py`、`tests/unit/interfaces/test_worktree_local.py`、`tests/unit/infrastructure/test_sqlite_database.py`、`tests/unit/infrastructure/test_postgresql_persistence.py`、`tests/unit/infrastructure/test_schema_audit.py`
- **前端检查入口**（`web/`）：
  - `corepack.cmd pnpm run typecheck`
  - `corepack.cmd pnpm run lint`
  - `corepack.cmd pnpm run format`
  - `corepack.cmd pnpm run test`
  - `corepack.cmd pnpm run build`
- **插件与卫生检查**：
  - `uv run --no-project python scripts/refresh_plugin.py`（验证阶段同步本机插件）
  - `git diff --check`
- **审查结论**：`T01`、`T02`、`T03` 均已验收通过，整体验证记录见 `docs/verification/20261215-worktree-branch-lifecycle.md`（待用户终审与授权提交）。
