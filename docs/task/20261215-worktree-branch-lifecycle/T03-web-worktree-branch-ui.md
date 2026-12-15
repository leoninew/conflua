# Task / 子任务 T03：web-worktree-branch-ui

最后修改时间: 2026-12-15 21:08:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：
  - 意图：`docs/intent/20261215-worktree-branch-lifecycle.md`（`Accepted`）
  - 总计划：`docs/plan/20261215-worktree-branch-lifecycle.md`（任务 `T03`，方案修订 `r1`，对应频道任务 `T3`=`0SHPPF8XG02AF`）
- 交付与验收：完成前端 API/错误契约适配、创建频道弹窗基准分支输入与预览、右侧频道详情面板分支与基准分支展示、删除频道弹窗策略 3 预检与分级确认及部分失败展示、双语 i18n 与前端单元测试（验收归属：`A02`、`A03`、`A04`、`A05`、`A07`）。
- 工作范围与直接依赖：
  - **直接前置任务**：无（基线 `8b5c02f`，依据总计划第 3 节锁定的 HTTP JSON 契约，可与 `T01` 完全并行）。
  - **可写文件范围**（仅限 `web/` 目录，严禁修改后端、迁移与插件文件）：
    - `web/src/services/api.ts`
    - `web/src/services/channelApi.ts`
    - `web/src/stores/channels.ts`
    - `web/src/domains/channel/worktreeName.ts`
    - `web/src/domains/channel/useChannelCreation.ts`
    - `web/src/domains/channel/ChannelCreateDialog.vue`
    - `web/src/domains/room/MessageDetails.vue`
    - `web/src/domains/room/roomDeleteDialog.ts`
    - `web/src/domains/room/RoomDeleteDialog.vue`
    - `web/src/domains/room/useResourceDelete.ts`
    - `web/src/i18n/zh-CN.ts`
    - `web/src/i18n/en.ts`
    - 前端单测：`web/tests/services/api.test.ts`、`web/tests/services/channelApi.test.ts`、`web/tests/stores/channels.test.ts`、`web/tests/domains/channel/worktreeName.test.ts`、`web/tests/domains/channel/useChannelCreation.test.ts`、`web/tests/domains/room/RoomDeleteDialog.test.ts`、`web/tests/i18n.test.ts`（及按需补充 `ChannelCreateDialog.test.ts` / `MessageDetails.test.ts`）
  - **共享契约约束**：严格对齐总计划第 3 节锁定的接口路径、camelCase JSON 字段、query 参数名及错误码；遵守前端表单校验规范（字段级本地校验、明确错误反馈、提交后按变更清除、不加冗余“可选/optional”文案）。
- 技术方案与检查：
  1. **API / Error / Store 契约适配**：
     - `web/src/services/channelApi.ts`：
       - `Channel` 新增 `baseBranch?: string | null`；`CreateChannel` 新增 `baseBranch?: string`；
       - 新增 `RoomWorktreeContext`、`WorktreeRemovalPreview`、`fetchRoomWorktreeContext(roomId, signal?)`、`fetchWorktreeRemovalPreview(channelId, signal?)`；
       - `DeleteChannelOptions` 扩展 `removeWorktree?: boolean`、`deleteBranch?: boolean`、`forceDeleteBranch?: boolean`，`deleteChannel` 透传 `remove_worktree` / `delete_branch` / `force_delete_branch` query 参数并在 `closeSession || removeWorktree` 时使用 `HTTP_TIMEOUT_MS.batchRuntime`；
     - `web/src/services/api.ts`：
       - 新增 `WorktreeCleanupFailure` 类型（`stage: "worktree" | "branch"`, `code: string`, `message: string`, `path?: string | null`, `branch?: string | null`）；
       - `ChannelDeletionPartial` 新增 `worktreeCleanupFailure?: WorktreeCleanupFailure`；
       - 解析 `channel_delete_partial` 时允许 `sessionCloseFailures` 为空数组，只要 `sessionCloseFailures.length > 0 || worktreeCleanupFailure !== undefined` 即解析为 `channelDeletionPartial`；
     - `web/src/stores/channels.ts`：`remove` 透传完整 `DeleteChannelOptions`。
  2. **创建频道弹窗（基准分支，A02）**：
     - `worktreeName.ts` 新增 `validateWorktreeBaseBranch(value: string)`（匹配后端 `normalize_worktree_base_branch` 规则，返回 `validation.worktreeBaseBranch`）与 `previewWorktreeBranchName(channelName, worktreeName)`（返回 `conflua/<slug>`）；
     - `useChannelCreation.ts`：
       - 新增 `baseBranch`、`baseBranchTouched`、`worktreeContext`、`worktreeContextLoading`、`worktreeContextError`；
       - 仅在 `useWorktree` 勾选时通过 `AbortController` 懒加载 `fetchRoomWorktreeContext(roomId)`；回包后仅当 `!baseBranchTouched.value` 时填入 `context.currentBranch ?? context.headShortCommit ?? ""`；
       - `baseBranch` 纳入 `sessionStorage` pending 草稿保存与恢复，仅在 `useWorktree && baseBranch.trim()` 时随 `CreateChannel` 提交；
     - `ChannelCreateDialog.vue`：
       - 勾选 Worktree 后展示「基准分支」输入框（配 `<datalist>` 展示 `worktreeContext.branches` 建议、支持自由输入、字段级错误与清空按钮；若 `worktreeContext` 提示非 Git 仓库或非仓库根，展示明确温和提示）；
       - 预览区同步展示目录 `<parent>/<repo>-<slug>`、新分支 `conflua/<slug>` 以及基准分支（存在时）。
  3. **右侧频道详情面板（A03）**：
     - `web/src/domains/room/MessageDetails.vue`：在 `v-if="isWorktreeChannel(channel)"` 区块中，保留现有「工作目录」，新增展示「分支」（`v-if="channel.branch"`）与「基准分支」（`v-if="channel.baseBranch"`），长分支名支持换行/溢出处理；普通频道不展示。
  4. **删除频道弹窗（策略 3，A04、A05）**：
     - `roomDeleteDialog.ts`、`RoomDeleteDialog.vue`、`useResourceDelete.ts`：
       - `DeleteOptions` 扩展 `removeWorktree?: boolean`、`deleteBranch?: boolean`、`forceDeleteBranch?: boolean`；
       - 当 `target?.kind === 'channel' && target.node.workspaceKind === 'worktree'` 打开弹窗时，使用 `AbortController` 加载 `fetchWorktreeRemovalPreview(target.node.id, signal)`；
       - 展示 Worktree 预检摘要（工作目录、分支、脏改动数、未合并提交数、目录已缺失或外部已切分支提示）；
       - `[ ] 同时移除 Git worktree 目录`（**默认不勾选**）：预检加载中/失败或 `!preview.canRemoveWorktree`（如 `worktree_dirty` / `worktree_identity_mismatch`）时禁用并展示阻塞原因；勾选时若为活跃频道，自动勾选并锁定「关闭未引用会话」；勾选时顶部确认文案切换为明确说明将移除工作目录（不再提示“工作目录不受影响”）；
       - 勾选移除目录且 `preview.branchExists` 时显示分支处理：
         - `canDeleteBranch && !requiresForceDeleteBranch`：默认勾选 `[x] 同时删除分支 {branch}`；
         - `canDeleteBranch && requiresForceDeleteBranch`：显示未合并提交数警告，**默认不勾选**，提供二次确认 `[ ] 强制删除未合并分支 {branch}（不可恢复）`；
         - `!canDeleteBranch`（如 `worktree_branch_switched` / `worktree_branch_in_use`）：仅展示原因说明，不提供删分支勾选；
       - 部分失败视图同时展示 `sessionCloseFailures` 与 `worktreeCleanupFailure`（阶段、路径、分支及本地化错误说明）。
  5. **双语 i18n 与检查入口**：
     - 同步补齐 `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts`（确保 `i18n.test.ts` 双语键集 100% 对称）；
     - 检查命令（在 `web/` 下）：
       - `corepack.cmd pnpm run typecheck`
       - `corepack.cmd pnpm run lint`
       - `corepack.cmd pnpm run format`
       - `corepack.cmd pnpm run test`
       - `corepack.cmd pnpm run build`
  6. **风险提示**：
     - 核对 `RoomDeleteDialog.vue` 在切换/关闭目标时的异步竞态清理，避免前一个频道的预检结果串到后一个弹窗；
     - 核对 `ChannelCreateDialog.vue` 在打开已有 `unknown` 态草稿时不会用懒加载返回值覆盖已恢复的 `baseBranch`。

## Handoff and reception / 交接与接收

- 分配与授权：权威总计划 `docs/plan/20261215-worktree-branch-lifecycle.md`（`r1`），频道任务 `T3`（`0SHPPF8XG02AF`），分配编号 `A01-T03`，执行者 `前端开发`（`0SHPQNE2W01KB`），授权依据频道 `0SHPEDF7G00FC` `seq: 9`
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua-1215-branch`，基线 `8b5c02f`，无前置依赖
- 回报位置与渠道：写入本文档「进展与交付」章节，并在频道 `0SHPEDF7G00FC` 定向回报主责 `产品`（`0SHPEG7EM02CG`）
- 接收记录：`2026-12-15 20:57:00` 由 `前端开发`（`0SHPQNE2W01KB`）接收 `A01-T03`（基线 `8b5c02f`，频道任务 `T3`=`0SHPPF8XG02AF` 已置 `in_progress`），直接开始实施。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全部 `web/` 实施与自测，无阻塞，待主责审查验收（未执行 `git commit`，未修改 `web/` 之外任何后端/迁移/插件文件）。
- 交付：
  1. **API / Error / Store 契约适配**：
     - `web/src/services/api.ts`：新增 `WorktreeCleanupFailure` 与 `isWorktreeCleanupFailure`，扩展 `ChannelDeletionPartial.worktreeCleanupFailure`；放宽 `channel_delete_partial` 解析为 `sessionCloseFailures.length > 0 || worktreeCleanupFailure !== undefined`。
     - `web/src/services/channelApi.ts`：扩展 `Channel.baseBranch`、`CreateChannel.baseBranch`、`DeleteChannelOptions`（`removeWorktree` / `deleteBranch` / `forceDeleteBranch`）；新增 `RoomWorktreeContext`、`WorktreeRemovalPreview`、`fetchRoomWorktreeContext(roomId, signal?)`、`fetchWorktreeRemovalPreview(channelId, signal?)`；`deleteChannel` 透传 `remove_worktree` / `delete_branch` / `force_delete_branch` 并在 `closeSession || removeWorktree` 时沿用 `HTTP_TIMEOUT_MS.batchRuntime`。
     - `web/src/stores/channels.ts`：复核 `remove` 已完整透传 `DeleteChannelOptions`，并在仅含 `worktreeCleanupFailure` 的 `channelDeletionPartial` 下正常驱逐频道缓存（补齐对应单测）。
  2. **创建频道弹窗基准分支（A02）**：
     - `web/src/domains/channel/worktreeName.ts`：新增 `validateWorktreeBaseBranch`（对齐后端 `normalize_worktree_base_branch` 规则）与 `previewWorktreeBranchName`（`conflua/<slug>`）。
     - `web/src/domains/channel/useChannelCreation.ts`：新增 `baseBranch`、`baseBranchTouched`、`worktreeContext`、`worktreeContextLoading`、`worktreeContextError`；仅在勾选 Worktree 且非 `unknown` 态时通过 `AbortController` 懒加载房间主目录 Git 上下文，回填 `currentBranch ?? headShortCommit ?? ""` 且不覆盖已手改输入或 `unknown` 态恢复草稿；将 `baseBranch` 纳入 `sessionStorage` 恢复与提交载荷。
     - `web/src/domains/channel/ChannelCreateDialog.vue`：勾选 Worktree 后在短名之上展示「基准分支」输入框（配 `<datalist>` 建议、清空按钮、字段级校验与非 Git/非根/分离头指针温和提示），预览区同步展示目录、新建分支与基准分支（无冗余“可选/optional”文案）。
  3. **右侧频道详情面板（A03）**：
     - `web/src/domains/room/MessageDetails.vue`：在 `v-if="isWorktreeChannel(channel)"` 区块新增「分支」（`channel.branch` 非空时展示）与「基准分支」（`channel.baseBranch` 非空时展示），长分支名支持换行与 Tooltip；普通频道不展示。
  4. **删除频道弹窗策略 3 与部分失败展示（A04、A05）**：
     - `web/src/domains/room/roomDeleteDialog.ts`、`web/src/domains/room/RoomDeleteDialog.vue`、`web/src/domains/room/useResourceDelete.ts`：
       - 打开 Worktree 频道删除弹窗时经 `AbortController` 加载 `fetchWorktreeRemovalPreview`（切换目标/关闭时中止并清理防串台），展示路径、分支、目录缺失、脏改动数、切分支/占用与未合并提交数摘要；
       - 「同时移除 Git worktree 目录」**默认不勾选**，预检加载中/失败或 `!canRemoveWorktree`（如脏目录）时禁用并展示阻塞原因，仍允许仅删除频道；勾选时对活跃频道自动勾选并锁定「关闭未引用会话」，并切换顶部确认文案（不再提示“工作目录不受影响”）；
       - 勾选移除目录且分支存在时按合并态分级呈现：已合并/无新提交默认勾选安全删；未合并默认不勾选并醒目标注提交数，需显式勾选二次确认才传 `deleteBranch=true, forceDeleteBranch=true`；分支偏离或他处占用仅展示只读原因；
       - 部分失败视图同时渲染 `sessionCloseFailures` 与 `worktreeCleanupFailure`（阶段、本地化原因、目录与分支）。
  5. **双语 i18n 与单元测试（A07）**：
     - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`：完整补齐新文案与全部新增后端错误码映射，中英文键集与插值参数 100% 对称。
     - 单测更新与新增：`web/tests/services/api.test.ts`、`web/tests/services/channelApi.test.ts`、`web/tests/stores/channels.test.ts`、`web/tests/domains/channel/worktreeName.test.ts`、`web/tests/domains/channel/useChannelCreation.test.ts`、`web/tests/domains/room/RoomDeleteDialog.test.ts`、`web/tests/domains/room/MessageDetails.test.ts`（新增）、`web/tests/i18n.test.ts`。
- 版本和证据：基线 `8b5c02f`（分支 `conflua/1215-branch`，工作区 `D:/SourceCodes/mywork/conflua-1215-branch`）；另只读核对并行 `T01` 落地的 `src/conflua/application/dto/channels.py`、`src/conflua/interfaces/http/channels/routes.py`、`src/conflua/interfaces/http/exception_handlers.py`，接口路径、camelCase JSON 字段、query 参数名及 `worktreeCleanupFailure` 结构 100% 对齐。
- 检查和验收（均在 `web/` 下执行，且在全新 worktree 先执行 `corepack.cmd pnpm install --frozen-lockfile`）：
  - `corepack.cmd pnpm run format`（`prettier --check .`）：退出码 `0`
  - `corepack.cmd pnpm run lint`（`eslint .`）：退出码 `0`
  - `corepack.cmd pnpm run typecheck`（`vue-tsc --build`）：退出码 `0`
  - `corepack.cmd pnpm run test -- --reporter=default --silent=false --no-color`：**112 passed (112)，842 passed (842)**，测试过程无 Vue/Vitest 警告
  - `corepack.cmd pnpm run build`（`vue-tsc --build && vite build --mode prod`）：退出码 `0`（`dist/index.html`、`dist/assets/index-*.css`、`dist/assets/index-*.js` 构建完成）
  - `git diff --check web/ docs/task/20261215-worktree-branch-lifecycle/T03-web-worktree-branch-ui.md`：退出码 `0`
- 风险与未完成项：
  - 本次验证覆盖了静态检查、构建、API/Store/Composable/纯逻辑单测以及 `MessageDetails.vue` 的 SSR 渲染单测，尚未在真实浏览器运行态中联调启动后的后端执行端到端点击操作（按授权边界未启动开发服务器，留待主责 `T4` 集成阶段按需联调验证）。
