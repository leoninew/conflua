# Plan / 实施计划：20270102-git-graph-collab-and-mobile

最后修改时间: 2027-01-02 18:14:00

## Review status / 审查状态

Accepted

## Context and decisions / 上下文与技术决策

- **关联意图**：[20270102-git-graph-collab-and-mobile.md](../intent/20270102-git-graph-collab-and-mobile.md)
- **频道任务主单**：`T11`（`0SQEQ64VC04GN`，父任务，主责 `产品`）
- **基线提交**：`develop @ 86e3bdfd`（Stage 1 `d9ffafbf` 与 Stage 2 `86e3bdfd` 均已验收提交）
- **核心技术决策**：
  1. **Worktree 分支占用唯一事实源（`checkedOutWorktree`）**：
     - 在 `crates/conflua-workspace/src/dto.rs` 新增：
       ```rust
       #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
       #[serde(rename_all = "camelCase")]
       pub struct WorkspaceGitCheckedOutWorktree {
           pub root_id: Option<String>,
           pub channel_id: Option<String>,
           pub channel_name: Option<String>,
           pub label: String,
           pub is_main: bool,
           pub is_current_root: bool,
       }
       ```
     - 在 `WorkspaceGitRefItem` 与 `WorkspaceGitCommitRef` 各自新增 `#[serde(default, skip_serializing_if = "Option::is_none")] pub checked_out_worktree: Option<WorkspaceGitCheckedOutWorktree>`。
     - 解析策略：在 `crates/conflua-workspace/src/service.rs`（或 `local_git_history.rs` 辅助方法）对 `git_refs` / `git_log` / `git_commit_detail` 实时执行 `git worktree list --porcelain`（复用既有 `parse_worktree_list_porcelain`，不依赖可能陈旧的短期缓存以确保新建/切换 worktree 后即时准确），提取每条非 detached 且带本地分支名（去掉 `refs/heads/` 前缀或匹配 `GitWorktreeInfo.branch`）的 worktree，按 `normalize_workspace_identity(&wt.path)` 与传入的房间 `roots: &[WorkspaceRoot]` 逐一匹配：
       - 命中房间 `root` 时：`root_id = Some(root.root_id)`、`channel_id = root.channel_id`、`channel_name = root.channel_name`、`label = root.label`、`is_main = root.kind == WorkspaceRootKind::Main`、`is_current_root = root.root_id == current_root.root_id`；
       - 未命中房间 `root`（外部手工 linked worktree）时：`root_id = None`、`channel_id = None`、`channel_name = None`、`label = worktree 目录 basename（空时兜底 "worktree"）`、`is_main = false`、`is_current_root = false`（绝不暴露主机绝对路径）；
       - 仅对 `kind == WorkspaceGitRefKind::Local` 的引用附加该字段，Remote 与 Tag 保持 `None`（JSON 省略）。
  2. **新建 Worktree 频道预填链路（零后端改动）**：
     - 既有后端 `Worktree::resolve_base` 已支持 `base_branch` 接受任意有效 commit-ish（本地分支、远端分支、Tag、Commit SHA），前端 `validateWorktreeBaseBranch` 亦兼容；
     - 在 `web/src/domains/channel/useChannelCreation.ts` 导出 `ChannelCreatePrefill`（`{ useWorktree?: boolean; baseBranch?: string; worktreeName?: string }`）；
     - `useChannelMutations.ts` 扩展 `openChannelCreate(prefill?: ChannelCreatePrefill)` 暴露只读 `channelCreatePrefill` ref，在 `closeChannelCreate` / `openCreatedChannel` 时清零；
     - `ChannelCreateDialog.vue` 新增可选 prop `prefill?: ChannelCreatePrefill`，在 `props.open` 变为 `true` 且 `reset()` 完毕后、若 `step === "form"` 且 `worktreeSupported` 为真则应用 `useWorktree` / `baseBranch` / `worktreeName`（既有 `useChannelCreation.ts:94` 已判定 `!baseBranch.value.trim()` 才自动填默认分支，因此不会覆盖预填 `baseBranch`，同时仍正常拉取 `branchSuggestions`）。
  3. **桌面端引用 Commit 到聊天**：
     - 在 `web/src/domains/workspace/workspaceContextMenu.ts` 新增纯函数 `formatWorkspaceCommitReference({ shortSha, subject })`，将换行与多余空白折叠后返回 `` `<shortSha>` <subject> ``（超长 subject 截断至 120 字符加 `…`），不与文件路径引用规则冲突；
     - `WorkspaceGitGraphView.vue` / `WorkspaceGitCommitDetail.vue` 接收 `:can-quote-to-chat` 与 `:can-create-worktree-channel`，向上透传 `@quote-commit`、`@switch-channel`、`@create-worktree-channel` 经 `WorkspaceEditorStage.vue` 至 `RoomPage.vue`；
     - `RoomPage.vue` 的 `handleQuoteWorkspaceCommit` 复用 `composerFocus.focusInChat({ kind: "insertText", text })` 并切回 `sidebarView = "channels"`；`handleSwitchChannelFromGitGraph` 调用 `dataSync.selectChannel(channelId)` 并切回 `sidebarView = "channels"`；`handleCreateWorktreeChannelFromGitGraph` 调用 `mutations.openChannelCreate({ useWorktree: true, baseBranch })`。
  4. **移动端（`<= 720px`）纯只读 Git Graph 与 `mobileBack.ts` 逐层返回栈**：
     - `MobileWorkspaceBrowser.vue` 维护本地 `mobileHistoryMode`（形成 `files | changes | history` 三态，不侵入桌面 `WorkspaceSidebarMode` 类型），在 `.mwb-toolbar-actions` 新增只读历史切换按钮，复用现有多根 `AppSheet` 与 `usePullToRefresh`；
     - `MobileGitGraphList.vue` 复用 `useWorkspaceGitGraph` 与 `WorkspaceGitGraphSvgCell`（窄几何：`laneWidth: 12`、`rowHeight: 52`、`paddingX: 8`、`nodeRadius: 3.5`，并限制泳道轨道容器最大宽度以防挤压提交卡片），每行触控高度 `>= 52px`，支持分支分组 `AppSheet`、远程开关、搜索、增量加载更多；
     - `MobileGitCommitSheet.vue` 基于 `AppSheet`（自带 `useBackHandler`），展示提交元信息、SHA 一键复制、可点击 Parent 跳转、Merge 多父 `Parent 1 / Parent 2` 切换以及复用 `WorkspaceGitChangedFiles.vue`（纯只读无右键写菜单，支持树/列表与筛选）；
     - 关键返回栈与显隐协同：`RoomPage.vue` 传入 `MobileWorkspaceBrowser` 的 `:active="active && mobile && activeMainTab === 'files' && !mobileViewerOpen"`。当用户在 `MobileGitCommitSheet` 中点选文件打开 `MobileWorkspaceViewer`（`viewKind: "commit-diff"`）时，保持 `selectedCommitSha` 不清零；此时 `MobileWorkspaceBrowser` 的 `active` 瞬时变为 `false`，`MobileGitCommitSheet` 自动收起且让出 `mobileBack` 顶层权给 `MobileWorkspaceViewer`；当用户按返回关闭 `MobileWorkspaceViewer` 后，`active` 恢复 `true`，`MobileGitCommitSheet` 自动无缝复现；再次按返回关闭 `MobileGitCommitSheet` 回到 `MobileGitGraphList`；再按返回退回 `files` 模式或关闭浏览器内搜索/根抽屉。全程零 z-index 冲突且天然兼容 Android 物理返回键与移动浏览器返回。

## Workstreams & task breakdown / 任务拆分、边界与依赖

| 子任务 | 频道任务 | 负责人 | 直接前置依赖 | 对应任务书 | 可写文件边界（互不重叠） |
| --- | --- | --- | --- | --- | --- |
| `S3T1` | `T12`（`0SQEQ743G07Y8`） | `后端开发` | 无 | [S3T1-backend-worktree-ref-metadata.md](../task/20270102-git-graph-collab-and-mobile/S3T1-backend-worktree-ref-metadata.md) | `crates/conflua-workspace/src/{dto.rs, local_git_history.rs, service.rs}`、`crates/conflua-http/src/routes/misc.rs`（仅测试如需补充） |
| `S3T2` | `T13`（`0SQEQ763005BR`） | `前端开发` | 无（与 `S3T1` 并行，按共享 JSON 契约对接） | [S3T2-desktop-collab-worktree-quote.md](../task/20270102-git-graph-collab-and-mobile/S3T2-desktop-collab-worktree-quote.md) | `web/src/services/workspaceFilesApi.ts`、`web/src/domains/channel/{useChannelCreation.ts, ChannelCreateDialog.vue}`、`web/src/domains/room/{useChannelMutations.ts, useRoomResourceMutations.ts, RoomDialogsHost.vue, RoomPage.vue}`（桌面段）、`web/src/domains/workspace/{workspaceContextMenu.ts, WorkspaceEditorStage.vue, WorkspaceGitGraphView.vue, WorkspaceGitCommitDetail.vue, workspaceI18n.ts}`、`web/src/i18n/{zh-CN.ts, en.ts}` 及配套 desktop/channel/api 测试（严禁修改 `MobileWorkspace*.vue`） |
| `S3T3` | `T14`（`0SQEQ7V28064P`） | `前端开发` | `T13`（`S3T2`） | [S3T3-mobile-readonly-git-graph.md](../task/20270102-git-graph-collab-and-mobile/S3T3-mobile-readonly-git-graph.md) | `web/src/domains/workspace/{MobileWorkspaceBrowser.vue, MobileGitGraphList.vue, MobileGitCommitSheet.vue, MobileWorkspaceViewer.vue, WorkspaceGitChangedFiles.vue, index.ts, workspaceI18n.ts}`、`web/src/domains/room/RoomPage.vue`（移动端事件对接）、`web/src/i18n/{zh-CN.ts, en.ts}` 及配套 mobile 测试 |
| `S3T4` | `T15`（`0SQEQ8T34042N`） | `验收审查` | `T12`（`S3T1`）、`T14`（`S3T3`） | [S3T4-verification-and-browser-e2e.md](../task/20270102-git-graph-collab-and-mobile/S3T4-verification-and-browser-e2e.md) | 只读审查与实测 + 归档 `docs/verification/20270102-git-graph-collab-and-mobile.md` 与任务书/总计划审查记录 |

- **集成责任**：主责（`产品`）负责 Wave 1（`T12` + `T13` 并行）交付后的真实 Diff 审查与契约核对，放行 Wave 2（`T14`），随后审查 `T14` 真实 Diff 并移交 Wave 3（`T15`）做全仓门禁与双视口 Chrome DevTools E2E 独立验收，全部 `Accepted` 后执行 Stage 3 本地 `git commit`。

## Verification entrypoints / 检查入口

1. **后端门禁**：
   - `cargo fmt --all --check`
   - `cargo clippy --workspace --all-targets -- -D warnings`
   - `cargo test --workspace --locked`
2. **前端门禁**：
   - `cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`
3. **Python 与仓卫生门禁**：
   - `git diff --check`
   - `mypy` / `ruff check` / `ruff format --check` / `pytest`
4. **双视口 Chrome DevTools 隔离集成测试**：
   - 启动隔离 `conflua-server`（独立端口 `19081` + 临时 SQLite/data 目录，绝不碰宿主 `9081`）与 Vite 开发服务器（`19080`）；
   - **桌面端（`1440×900`）**：创建带真实 Worktree 频道的测试项目房间，实测 Worktree 占用徽标、右键跳转 Worktree 频道、在 Git Graph 切换根、基于分支与基于提交打开预填的 `ChannelCreateDialog` 并实际建出新 Worktree 频道、提交右键与详情头「引用提交到聊天」插入输入框；
   - **移动端（`390×844`）**：切换移动视口，实测「文件」页签切换到 `history` 模式、多根切换、分支 `AppSheet` 筛选、远程开关、搜索、点选 Commit 打开 `MobileGitCommitSheet`（复制 SHA、Parent 跳转、Merge 多父切换、树/列表切换）、点选文件打开全屏 `MobileWorkspaceViewer`（`commit-diff` Inline Diff + hunk 跳转 + 自动换行）、逐层返回还原 `MobileGitCommitSheet` → 历史列表，以及核验移动端零写按钮/零写请求。

## Risks and rollback / 风险与回退

- **风险 1**：`git worktree list --porcelain` 在 Windows 大小写路径或长短路径下可能与 `WorkspaceRoot.path` 字符串不完全一致。
  - **缓解**：统一使用仓库已有 `normalize_workspace_identity` 进行跨平台路径归一化匹配，并补齐单元测试验证主仓、Conflua Worktree 频道及外部 linked worktree 三种匹配场景。
- **风险 2**：移动端窄屏（`360px`–`390px`）遇到多分支并排泳道可能挤压提交标题与作者信息。
  - **缓解**：移动端 SVG 采用紧凑几何参数并给轨道列设置合理最大宽度上限（如 `max-width: 96px` + 横向裁切/自适应），保证右侧两行信息卡片始终保有充足可读宽度且整行热区 `>= 48px`。
- **风险 3**：`MobileGitCommitSheet` 与 `MobileWorkspaceViewer` 共存时 `mobileBack.ts` 返回顺序或 Focus Trap 冲突。
  - **缓解**：严格复用 `RoomPage.vue` 的 `:active="... && !mobileViewerOpen"` 驱动 `MobileGitCommitSheet` 的 `:open`，保留 `selectedCommitSha` 而不销毁状态，并用单测与移动视口浏览器 E2E 实测逐层返回。
- **回退策略**：Stage 3 全部改动在验收通过前仅存于工作区；若需回退可直接基于 `86e3bdfd` 恢复，不影响已提交的 Stage 1 / Stage 2。

## Review log / 审查记录

- `S3T1`–`S3T4` 已全部完成并经独立真实 Diff 审查、全仓多语言门禁（`git diff --check` / Rust 580 passed / Web 247 files 1665 passed / Python 217 passed）与隔离双视口 Chrome DevTools MCP 端到端验收一次全通（桌面 `1440×900` Worktree 协同与引用 Commit 到聊天 + 移动 `390×844` 纯只读 Git Graph 与全屏 Inline `commit-diff` 逐层返回；Console 0 非预期错误 / Network 0 个 5xx / 移动端 0 写按钮与 0 写请求 / 宿主 `9081` 零干扰）。详见验收报告 [20270102-git-graph-collab-and-mobile.md](../verification/20270102-git-graph-collab-and-mobile.md)（`Accepted`）。
