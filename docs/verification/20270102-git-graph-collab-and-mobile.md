# Verification / 验证：20270102-git-graph-collab-and-mobile

最后修改时间: 2027-01-02 18:14:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **审查基线与对象**：`develop @ 86e3bdfd`（工作目录 `D:/SourceCodes/mywork/conflua`），对照 [意图文档](../intent/20270102-git-graph-collab-and-mobile.md)（`A01`–`A05`）与 [总计划](../plan/20270102-git-graph-collab-and-mobile.md)（Stage 3 主控任务 `T11`），对 `S3T1`–`S3T3` 全部 **32 个修改文件 + 3 个新增前端源码/测试文件**（`MobileGitGraphList.vue`、`MobileGitCommitSheet.vue`、`mobileGitGraph.test.ts`）完成真实 Diff 独立审查、全仓 Rust/Web/Python 质量门禁核验，以及隔离环境（独立端口 `19081`/`19080`）**桌面端（`1440×900`）+ 移动端（`390×844`）双视口 Chrome DevTools MCP 端到端实测**。
- **各子任务交付与安全红线核对**：
  - **S3T1（`T12` · 后端 `checkedOutWorktree` 元数据）**：覆盖 `crates/conflua-workspace/src/{dto.rs, local_git_history.rs, service.rs}` 与 `crates/conflua-http/src/routes/misc.rs` 共 4 个 Rust 文件。实查确认：
    - `WorkspaceGitCheckedOutWorktree`（`rootId` / `channelId` / `channelName` / `label` / `isMain` / `isCurrentRoot`）作为可选字段注入 `WorkspaceGitRefItem` 与 `WorkspaceGitCommitRef`（`skip_serializing_if = "Option::is_none"`）；
    - `checked_out_worktrees_by_branch` 实时调用 `git worktree list --porcelain`（不依赖陈旧缓存），对每个 root 与 worktree 路径同时执行词法 `normalize_workspace_identity` 与 `std::fs::canonicalize` 双路径归一匹配；
    - 外部手工 linked worktree 仅返回 `worktree_basename(&wt.path)`（`rootId: null` / `channelId: null` / `channelName: null` / `isMain: false` / `isCurrentRoot: false`），**绝不泄露外部主机绝对路径**；远程分支、Tag 与未检出本地分支完全省略该字段；零新增 HTTP 写接口。
  - **S3T2（`T13` · 前端 API 契约 + 桌面端 Worktree 频道协同与引用 Commit 到聊天）**：
    - [workspaceFilesApi.ts](../../web/src/services/workspaceFilesApi.ts) 补齐 `WorkspaceGitCheckedOutWorktree` 类型与 `ensureContract` 运行时守卫，与后端 1:1 对齐；
    - [ChannelCreateDialog.vue](../../web/src/domains/channel/ChannelCreateDialog.vue) 与 [useChannelMutations.ts](../../web/src/domains/room/useChannelMutations.ts) 的 `prefill` 严格在 `step === "form" && worktreeSupported` 时生效，并在关闭弹窗或创建完成后清空，在直聊房间、`unknown` 恢复态及普通无 prefill 新建频道下零回归；
    - [WorkspaceGitGraphView.vue](../../web/src/domains/workspace/WorkspaceGitGraphView.vue)、[WorkspaceGitCommitDetail.vue](../../web/src/domains/workspace/WorkspaceGitCommitDetail.vue)、[WorkspaceEditorStage.vue](../../web/src/domains/workspace/WorkspaceEditorStage.vue)、[workspaceContextMenu.ts](../../web/src/domains/workspace/workspaceContextMenu.ts) 与 [RoomPage.vue](../../web/src/domains/room/RoomPage.vue) 完整打通 Worktree 占用徽标、右键切根/切频道/预填新建 Worktree 频道（创建后自动刷新根与图谱）、以及右键菜单与详情头部「引用提交到聊天」（非归档频道可用）。
  - **S3T3（`T14` · 移动端纯只读 Git Graph 与全屏 Inline Commit Diff）**：
    - 逐文件核查 [MobileWorkspaceBrowser.vue](../../web/src/domains/workspace/MobileWorkspaceBrowser.vue)、[MobileGitGraphList.vue](../../web/src/domains/workspace/MobileGitGraphList.vue)、[MobileGitCommitSheet.vue](../../web/src/domains/workspace/MobileGitCommitSheet.vue) 与 [MobileWorkspaceViewer.vue](../../web/src/domains/workspace/MobileWorkspaceViewer.vue)：**100% 纯只读，零任何 `postWorkspaceGit*` 写接口导入或写操作控件**，`WorkspaceGitChangedFiles` 显式关闭右键菜单与快照/单文件历史写联动；
    - [RoomPage.vue](../../web/src/domains/room/RoomPage.vue) 以 `:active="active && mobile && activeMainTab === 'files' && !mobileViewerOpen"` 驱动 `MobileWorkspaceBrowser` / `MobileGitCommitSheet`，`MobileGitCommitSheet.onSheetClose()` 带 `props.active && props.open` 守卫，确保全屏 `commit-diff` 打开/返回时完整保留 `selectedCommitSha` 并无缝逐层回退。
  - **i18n 与环境红线**：[en.ts](../../web/src/i18n/en.ts) 与 [zh-CN.ts](../../web/src/i18n/zh-CN.ts) 新增 16 组双语键 1:1 完整且无未转义 `@`；隔离实测全程使用独立端口 `19081`/`19080` 与临时目录，测试后已停进程并删除临时目录，宿主端口 `9081`（PID `29384`）及 `~/.conflua` 全程零干扰；本阶段未执行 `git commit`。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | [dto.rs](../../crates/conflua-workspace/src/dto.rs)、[local_git_history.rs](../../crates/conflua-workspace/src/local_git_history.rs)、[service.rs](../../crates/conflua-workspace/src/service.rs)、[misc.rs](../../crates/conflua-http/src/routes/misc.rs) 完整落地 `checkedOutWorktree` 契约与双路径归一；隔离后端实测 `GET /workspace/git/refs?root_id=main` 准确区分主仓（`main`: `isMain: true, isCurrentRoot: true`）、Conflua Worktree 频道（`conflua/wt-alpha`: `rootId: "channel:..."`, `channelName: "WT Alpha"`）及外部 linked worktree（`ext/manual-wt`: `label: "repo-ext-wt"`, 零主机绝对路径），且 `feature/alpha`、`feature/wt-base`、`origin/*` 省略该字段；Rust 全量门禁（580 passed）全绿。 |
| A02 | 通过 | 桌面端 `1440×900` Chrome DevTools 实测：被其他 Worktree 占用的本地分支正确展示 `ws-gg-worktree-badge` 与 Tooltip（`WT Alpha` / `repo-ext-wt` / `Main`）；右键「View this worktree in Git Graph」顺利在 `repo (main)` 与 `WT Alpha (conflua/wt-alpha)` 之间切换图谱根并实时翻转 `isCurrentRoot` 徽标；右键「Switch to worktree channel (WT Alpha)」切至目标频道对话区；分支右键（`feature/wt-base`）与提交右键（`40bc9620`）均弹出预勾选 `Create Git worktree` 且预填 `Base branch` 的 `ChannelCreateDialog`，实测创建 `WT Beta` 频道后无需手动刷新即在文件树、Repo 下拉与图谱节点出现 `conflua/wt-beta` + `WT Beta` 徽标；关闭后普通「New channel」弹窗零 prefill 残留。 |
| A03 | 通过 | 桌面端 `1440×900` Chrome DevTools 实测：提交右键菜单「Quote commit to chat」（`40bc9620`）与 `WorkspaceGitCommitDetail` 头部图标按钮「Quote commit to chat」（`0d6240ec`）点击后均自动切回聊天侧栏并聚焦输入框，精准插入 `` `40bc9620` refactor: move util to src/core/util.ts `` 与 `` `0d6240ec` Merge branch 'feature/alpha' into main ``；归档频道守卫经 `RoomPage.vue` 与单测双重确认。 |
| A04 | 通过 | 移动端 `390×844`（`mobile,touch` 仿真）Chrome DevTools 实测：进入「文件」页签点击「Show commit history」加载 `MobileGitGraphList`，6 条提交行高均为 `53px`（`>= 48px`）、窄轨道 SVG 泳道 `28px` / 右侧卡片 `320px`、`docOverflow: false` / `listOverflow: false`；多根 `AppSheet`（4 个根切换）、分组分支 `AppSheet`（本地含 Worktree 徽标 + 远端分组筛选 `feature/alpha`）、`Show remotes` 开关与关键词搜索（`"util"` → `40bc9620`）全通；点击 Merge Commit `0d6240ec` 打开 `MobileGitCommitSheet`，复制 SHA、`Parent 1 (6b71cb06) / Parent 2 (a2da7fe9)` 切换（`src/core/alpha.ts` ↔ `README.md`）、树/列表切换与 Parent 跳转（`0d6240ec → 6b71cb06 → 40bc9620`）全通；点击 `README.md` 打开全屏 `MobileWorkspaceViewer`（`commit-diff`、`a2da7fe9 → 0d6240ec` 副标题、`isInline: true` Monaco Inline Diff、`1 / 1` hunk 跳转、自动换行）；点击返回无缝还原 `MobileGitCommitSheet`（保留 `0d6240ec` 与 Parent 2）→ 再关闭回到历史列表；移动端全过程 31/31 HTTP `200` 且 **0 写按钮 / 0 个 `POST /workspace/git/*` 写请求**。 |
| A05 | 通过 | `git diff --check`、Rust（`fmt`/`clippy`/`test` 580 passed）、Web（`typecheck`/`lint`/`format`/`test` 247 files / 1665 passed）、Python（`mypy`/`ruff`/`pytest` 217 passed）全绿；双视口隔离实测 Console **0 非预期错误**、Network **0 个 5xx**、后端 0 WARN/ERROR/panic，中英文（`en` + `zh-CN`）现场切换零裸键；临时进程 `19081`/`19080` 与临时目录均已彻底清理，宿主端口 `9081` 完好无干扰。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `git diff --check` | **通过**（exit 0，0 空白/冲突标记问题）。 |
| `cargo fmt --all --check` | **通过**（exit 0）。 |
| `cargo clippy --workspace --all-targets -- -D warnings` | **通过**（exit 0，0 警告）。 |
| `cargo test --workspace --locked` | **通过**（exit 0，42 个测试套，**580 passed, 0 failed, 4 ignored**，含 `conflua-workspace` 33 passed 及新增 `checked_out_worktree_metadata_covers_main_channel_external_and_omits_others` 与 HTTP 集成测试；4 项 ignored 为既定 `conflua-gate` 压测）。 |
| `cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test` | **通过**（exit 0：`vue-tsc --build` 0 错、`eslint .` 0 错、`prettier --check .` 全通过、Vitest **247 test files / 1665 tests passed**）。 |
| `uv run --locked --no-sync mypy ... && ruff check . && ruff format --check . && pytest tests/unit/packaging scripts/test_agent.py` | **通过**（exit 0：`mypy` 14 source files 0 issues、`ruff check` 全通过、`ruff format --check` 1067 files、`pytest` **217 passed, 2 skipped**，2 项 skipped 为 Windows POSIX symlink 平台跳过）。 |
| Chrome DevTools MCP 桌面端（`1440×900`）+ 移动端（`390×844`）隔离双视口 E2E（`127.0.0.1:19081` + `127.0.0.1:19080`） | **一次全通，零阻塞/中危缺陷**：<br>1. **桌面端（`1440×900`）**：核验 `conflua/wt-alpha`（`WT Alpha`）、`ext/manual-wt`（`repo-ext-wt`，不泄露绝对路径）与 `main`（`Main`）三类 Worktree 占用徽标及 Tooltip；右键「View this worktree in Git Graph」切根与徽标即时翻转；右键「Switch to worktree channel (WT Alpha)」切至目标频道；基于分支 `feature/wt-base` 预填并实际创建 `WT Beta` Worktree 频道后图谱与文件树自动刷新出 `conflua/wt-beta` + `WT Beta` 徽标；基于提交 `40bc9620` 预填验证后取消，普通「New channel」无残留；提交右键菜单与详情头部「Quote commit to chat」均自动切聊天并插入 `` `<shortSha>` <subject> ``；<br>2. **移动端（`390×844x2,mobile,touch`）**：进入「文件」页签切换 `history` 模式，核验 6 行 `53px`（`>= 48px`）触控行、窄轨道 `28px` SVG 与 `320px` 卡片零溢出；多根 `AppSheet`（4 根切回 `repo`）、分组分支 `AppSheet`（筛选 `feature/alpha`）、`Show remotes` 开关、关键词搜索（`"util"` → `40bc9620`）；Merge Commit `0d6240ec` 打开 `MobileGitCommitSheet`（复制 SHA、`Parent 1 / Parent 2` 切换、树/列表切换、Parent 跳转 `0d6240ec → 6b71cb06 → 40bc9620`）；打开 `README.md` 全屏 `MobileWorkspaceViewer`（`commit-diff`、`a2da7fe9 → 0d6240ec`、`Inline Diff`、hunk 跳转、自动换行）；逐层返回无缝还原 `MobileGitCommitSheet` → 关闭返回历史列表；移动会话 31/31 请求均为 `GET [200]`，零写按钮与零写请求；<br>3. **中英文与稳定性**：切至 `简体中文` 实测「查看提交历史 / 选择工作区 / 选择分支或标签 / 远程分支 / 搜索提交」零裸键；正式操作流程 Console **0 错误 0 警告**、Network **0 个 5xx**、后端 0 WARN/ERROR/panic；测试完毕 `19081`/`19080` 监听数为 `0`、临时目录已删除、宿主 `9081`（PID `29384`）完好。 |

## Risks and conclusion / 风险与结论

- **验收结论**：**`Accepted`**。Stage 3（`20270102-git-graph-collab-and-mobile`）的 `A01`–`A05` 全部满足，真实 Diff、安全与只读红线、全仓多语言门禁及桌面/移动双视口 Chrome DevTools E2E 一次全通，无阻塞或中危缺陷；可交由主责 `@产品` 执行 Stage 3 本地 `git commit`（按用户授权不自动 `git push`）并完成本轮三阶段收口。
- **剩余风险与后续关注项（非阻塞）**：
  1. 移动端 `MobileGitGraphList` 的下拉刷新（`usePullToRefresh`）与 Android 物理返回键（Capacitor `mobileBack.ts`）已在桌面 Chrome 移动仿真与 Vitest 组件单测中完成返回栈与状态恢复验证，后续在真机 Android APK 冒烟时可顺带抽检触摸手势阻尼与系统返回手感；
  2. 多于 100 条提交的移动端「加载更多」按钮已通过 `mobileGitGraph.test.ts` 与 `useWorkspaceGitGraph.test.ts` 分页单测覆盖，本次隔离测试仓共 6 条提交未触达单页上限，大仓库翻页性能可在日常使用中持续观察。
