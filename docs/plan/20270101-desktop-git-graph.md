# Plan / 计划：desktop-git-graph

最后修改时间: 2027-01-01 23:42:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：[20270101-desktop-git-graph.md](../intent/20270101-desktop-git-graph.md)（`Accepted`）
- 所属频道与主控任务：`0SQ65RWXM070M` / 阶段一 `T1`（`0SQ68RH0C0521`）、阶段二 `T6`（`0SQ6FR8K4056B`）、阶段三 `T11`（`0SQ6GA2R405CG`，待排期）
- 验收标准映射：阶段一 `A01`–`A04`，阶段二 `A05`–`A08`，阶段三 `A09`–`A10`（待排期）
- 工作目录与基线：`D:/SourceCodes/mywork/conflua-git-graph`（分支 `conflua/git-graph`，基线 `develop` `d571d62c`）

## Technical decisions / 技术设计与决策

### 1. 锁定前后端只读 HTTP API 契约（`P1-T1` 与 `P1-T2` 共享单一真源）

所有接口挂载在 `/api/room/{room_id}/workspace/git/...`，均为纯 `GET` 只读接口，响应体严格使用 `camelCase`，错误体沿用 `{"code","error","requestId"}` 统一信封。

#### 1.1 通用安全与校验规则

- `root_id`：可选，默认 `"main"`，最长 `128` 字符，不含 NUL；必须在房间 `roots` 白名单中（未知返回 `404 workspace_root_not_found`，磁盘目录缺失返回 `404 workspace_root_unavailable`，非 Git 仓库返回 `422 workspace_not_git_repo`）。
- 所有 `git` 子进程均复用 `LocalWorkspaceGitReader::run_git`（含 `GIT_OPTIONAL_LOCKS=0`、`GIT_TERMINAL_PROMPT=0`、超时控制、Windows `CREATE_NO_WINDOW`、`core.quotepath=false`）。
- **防 ref/参数注入**：
  - `sha`（路径参数）：仅允许 `4..=40` 位 ASCII 十六进制字符（`^[0-9a-fA-F]{4,40}$`），非法返回 `422 workspace_git_invalid_ref`；合法但 `git rev-parse --verify --quiet <sha>^{commit}` 找不到提交返回 `404 workspace_git_commit_not_found`。
  - `branch`（查询参数，最长 `256` 字符）：拒绝空/首字符 `-`/包含 `..`/`@{`/控制字符/空白/`~`/`^`/`:`/`?`/`*`/`[`/`\`/以 `.lock` 或 `/` 结尾或以 `/` 开头（`422 workspace_git_invalid_ref`）；语法合法但仓库内无此引用返回 `404 workspace_git_ref_not_found`；调用 `git log` 时始终用 `--` 分隔 revision 与路径段。
  - `q`（搜索关键词，最长 `200` 字符）：传递给 `git log` 时始终采用单参数 `--grep=<q>` 配合 `--fixed-strings` (`-F`) 与 `--regexp-ignore-case` (`-i`)，彻底杜绝参数注入与正则 ReDoS；当 `skip == 0`、`--grep` 无命中且 `q` 为 `4..=40` 位十六进制串并在当前筛选范围内可解析为 commit 时，回退返回该单条精确匹配提交。
  - `path` / `old_path`：严格经 `normalize_relative_path` 校验（禁止绝对路径、`..`、控制字符、`.git` 段落，最大长度 `2000`），不要求历史路径存在于当前工作区磁盘。
  - 通用 HTTP 查询参数格式错误/越界（`limit`、`skip`、布尔值、超长、NUL）统一返回 `422 validation_error`。

#### 1.2 四个只读 GET 接口明细

1. **`GET /api/room/{room_id}/workspace/git/refs`**
   - Query：`root_id?: string`（默认 `"main"`）
   - 响应 `200 OK`（`WorkspaceGitRefsResponse`）：
     ```json
     {
       "rootId": "main",
       "headBranch": "develop",
       "headSha": "d571d62c...",
       "isDetached": false,
       "refs": [
         {
           "name": "develop",
           "fullName": "refs/heads/develop",
           "kind": "local",
           "commitSha": "d571d62c...",
           "isHead": true,
           "upstream": "origin/develop",
           "remote": null
         }
       ]
     }
     ```
   - 细则：`kind` 为 `"local" | "remote" | "tag"`；annotated tag 必须 peel 到目标 commit SHA（`%(*objectname)` 优先，空时回退 `%(objectname)`，非 commit 对象忽略）；跳过 `refs/remotes/<remote>/HEAD` 符号指针；`refs` 按「当前 HEAD 分支优先 → 本地分支 → 远程分支 → Tag」（同类按提交时间倒序）排列；空仓（unborn）返回 `headSha: null`、`isDetached: false`、`refs: []`。

2. **`GET /api/room/{room_id}/workspace/git/log`**
   - Query：
     - `root_id?: string`（默认 `"main"`）
     - `branch?: string`（可选；支持 `fullName` 如 `refs/heads/develop`、`refs/remotes/origin/develop`、`refs/tags/v1.0` 或短名如 `develop`、`origin/develop`；省略或空串表示按 `include_remotes` 展示全部分支）
     - `include_remotes?: boolean`（默认 `true`；仅在 `branch` 未指定时决定是否纳入 `--remotes`；同时控制非显式筛选远程分支时 commit 行是否附带 `remote` 徽标）
     - `q?: string`（可选关键词，最长 `200`）
     - `limit?: usize`（默认 `100`，范围 `1..=500`）
     - `skip?: usize`（默认 `0`，范围 `0..=100000`）
   - 响应 `200 OK`（`WorkspaceGitLogResponse`）：
     ```json
     {
       "rootId": "main",
       "headSha": "d571d62c...",
       "headBranch": "develop",
       "isDetached": false,
       "commits": [
         {
           "sha": "d571d62c...",
           "shortSha": "d571d62c",
           "parents": ["5f88f590..."],
           "subject": "refactor(gate): simplify admin overview UI",
           "authorName": "Leon",
           "authorEmail": "leon@example.com",
           "authoredAt": "2027-01-01T12:00:00+08:00",
           "committerName": "Leon",
           "committerEmail": "leon@example.com",
           "committedAt": "2027-01-01T12:00:00+08:00",
           "refs": [
             {
               "name": "develop",
               "fullName": "refs/heads/develop",
               "kind": "local",
               "isHead": true,
               "remote": null
             }
           ],
           "isHead": true
         }
       ],
       "hasMore": true,
       "nextSkip": 100
     }
     ```
   - 细则：固定使用 `--topo-order`，请求 `--max-count=<limit+1> --skip=<skip>` 判定 `hasMore`；`commits` 中的 `refs` 由同一次 `for-each-ref` 结果按 `commitSha` 精确映射（不解析脆弱的 `%D` 文本）；未指定 `branch` 时使用 `--branches --tags` +（`--remotes` 当 `include_remotes=true`）+（`HEAD` 当 `headSha` 非空），避免混入 `refs/stash` 与 `refs/notes`；空仓返回 `commits: []`、`hasMore: false`、`nextSkip: 0`。

3. **`GET /api/room/{room_id}/workspace/git/commits/{sha}`**
   - Query：`root_id?: string`（默认 `"main"`）
   - 响应 `200 OK`（`WorkspaceGitCommitDetailResponse`）：
     ```json
     {
       "rootId": "main",
       "sha": "d571d62c...",
       "shortSha": "d571d62c",
       "parents": ["5f88f590..."],
       "subject": "refactor(gate): simplify admin overview UI",
       "body": "Optional commit message body",
       "authorName": "Leon",
       "authorEmail": "leon@example.com",
       "authoredAt": "2027-01-01T12:00:00+08:00",
       "committerName": "Leon",
       "committerEmail": "leon@example.com",
       "committedAt": "2027-01-01T12:00:00+08:00",
       "refs": [],
       "isHead": true,
       "files": [
         {
           "path": "crates/conflua-gate/src/admin/page.html",
           "oldPath": null,
           "status": "M",
           "insertions": 12,
           "deletions": 28,
           "isBinary": false
         }
       ],
       "totalFiles": 1,
       "truncated": false,
       "stats": {
         "insertions": 12,
         "deletions": 28
       }
     }
     ```
   - 细则：文件清单通过 `git diff-tree --root -m --first-parent --no-commit-id -r -M --name-status -z <sha>` 与 `--numstat -z` 获取（原生统一覆盖根提交、普通提交与 Merge 提交首父 diff）；`isBinary` 在 numstat 增删为 `-` 时为 `true`；过滤 `.git` 内部段；文件数上限复用 `max_git_files`（`2000`），超限时 `truncated: true`、`totalFiles` 保留全量计数；`stats` 为全部非二进制变更文件的增删行数总和。

4. **`GET /api/room/{room_id}/workspace/git/commits/{sha}/diff`**
   - Query：`root_id?: string`（默认 `"main"`）、`path: string`（必填）、`old_path?: string`（可选，用于重命名/复制）
   - 响应 `200 OK`（`WorkspaceGitCommitDiffResponse`）：
     ```json
     {
       "rootId": "main",
       "sha": "d571d62c...",
       "parentSha": "5f88f590...",
       "path": "crates/conflua-gate/src/admin/page.html",
       "oldPath": null,
       "status": "M",
       "languageHint": "html",
       "originalExists": true,
       "modifiedExists": true,
       "originalContent": "...",
       "modifiedContent": "...",
       "isBinary": false,
       "truncated": false,
       "unifiedDiff": "..."
     }
     ```
   - 细则：复用通用 `read_rev_blob(root_path, rev_sha, rel_path, max_bytes)` 读取首父 `<parentSha>:<oldPath|path>` 与当前提交 `<sha>:<path>`；复用现有 `detect_binary`、`max_file_bytes`（2 MiB）与 `build_unified_diff`（`max_unified_diff_chars` = 512 KiB）守卫；双侧均不存在返回 `404 workspace_file_not_found`。

### 2. 前端架构与模块边界

- **API 层**：扩展 `web/src/services/workspaceFilesApi.ts`，提供 `fetchWorkspaceGitRefs`、`fetchWorkspaceGitLog`、`fetchWorkspaceGitCommitDetail`、`fetchWorkspaceGitCommitDiff` 及完整运行时类型守卫（复用 `workspaceBaseUrl` + `apiClient`，自动兼容远端 peer proxy）。
- **纯 TS SVG 泳道布局引擎**：新建 `web/src/domains/workspace/gitGraphLayout.ts`，零 Vue/DOM 依赖；实现开放轨道表（active lanes）、同色延展、分叉/合流三次贝塞尔曲线、HEAD 空心圆与 Merge 双环/填充标记，支持 `createGitGraphLayoutState()` + `appendGitGraphLayout(state, nextCommits)` 分页增量续算，保证已渲染行坐标与轨道色永不跳变。
- **状态编排 composable**：新建 `web/src/domains/workspace/useWorkspaceGitGraph.ts`，封装多根切换、分支/远端/关键词筛选、增量分页、Commit 详情加载、请求序列号 + `AbortController` 防竞态与作用域销毁清理。
- **顶栏常驻入口与 Tab 模型扩展（`P1-T3` / `P1-T4`）**：
  - 扩展 `WorkspaceTabViewKind` 支持 `"git-graph"` 与 `"commit-diff"`（`makeTabKey` 兼容既有 `"preview" | "source" | "diff"`，零破坏移动端 `MobileWorkspaceViewer`）；
  - `WorkspaceEditorStage.vue` 顶部 `.ws-tab-bar` 最右侧常驻 Git Graph 图标按钮（空态也可见；有活动 Tab 动作时显示 `1px` 竖向分隔线），点击打开或激活单个 `Git Graph` Tab（`key = "__git-graph__"`）；
  - `WorkspaceGitGraphView.vue` 实现工具栏与 5 列高密度表（`Graph` | `Description` | `Date` | `Author` | `Commit`），配合 `WorkspaceGitCommitDetail.vue` 下方/侧边可收起详情面板；
  - 点击 Commit 变更文件后调用 `workspace.openCommitDiff(rootId, commitSha, path, { oldPath, shortSha })` 打开独立 Commit Diff Tab，直接复用 `WorkspaceDiffView.vue`（扩展可选 `originalLabel` / `modifiedLabel` props 以显示 `<parentShortSha>` 与 `<commitShortSha>`）。

### 3. 第二阶段受控写操作架构与锁定契约（阶段一闭环后启动）

#### 3.1 克制红线与统一护栏

- **严禁实现**：`push --force` / `--force-with-lease`、`reset --hard`、交互式 `rebase`、逐行 Stage Hunk、`branch -D` 强删、内置三路冲突编辑器、交互式 SSH/HTTPS 输密弹窗。
- **按根串行写锁**：在 `crates/conflua-workspace/src/local_git_write.rs` 维护按仓库根规范身份（`normalize_workspace_identity(&root.path)`）与公共 gitdir 排序加锁的进程内串行互斥表，所有写命令进入前必须持锁，杜绝 `.git/index.lock` 与共享 refs 竞争。
- **非交互与参数防注入**：固定 `GIT_TERMINAL_PROMPT=0`、Windows `CREATE_NO_WINDOW`、超时控制（远端网络操作 30s、本地写操作 10s）；所有用户参数经白名单/ref/相对路径校验并配合 `--` 分隔符；commit message 经 `stdin`（`git commit -F -`）传递。
- **错误原文透传与结构化冲突**：4xx 业务失败（`409 workspace_git_conflict`、`409 workspace_git_non_fast_forward`、`409 workspace_git_detached_head`、`409 workspace_git_dirty_worktree`、`409 workspace_git_branch_unmerged`、`409 workspace_git_no_op_in_progress`、`422 workspace_git_no_upstream`、`422 workspace_git_remote_required`、`422 workspace_git_nothing_to_commit`、`422 workspace_git_merge_commit_unsupported`、`422 workspace_git_command_failed`）统一返回 `{"code","error","details"?: {"gitStderr"?: string, "conflictedFiles"?: string[]},"requestId"}`（`gitStderr` 剥离 ANSI 控制序列并截断至 4 KiB）；前端 `web/src/services/api.ts` 的 `ApiClientError` 扩展解析 `details.gitStderr` 与 `details.conflictedFiles` 以便直接展示原文。
- **远端超时**：后端远端同步（`fetch`/`pull`/`push`）子进程超时 30s、本地写操作 10s；前端远端同步 POST 请求显式传 `timeout: HTTP_TIMEOUT_MS.runtime`（60s），避免被默认 15s 客户端超时截断。
- **忙碌 Agent 二次确认**：后端在 `WorkspaceGitRootChanges` 与 `WorkspaceGitRefsResponse` 中附带 `busyAgents: [{ memberId, name, channelId, channelName }]`（实时汇总与目标根同工作目录的活跃频道中 `presence == "busy"` 的 Agent 成员）；前端在执行任何 Git 写操作前若目标根 `busyAgents.length > 0`，必须弹出 `AppDialog` 二次确认。

#### 3.2 第二阶段增量读字段与受控写接口清单

- **增量读字段（向后兼容，均挂载于现有响应）**：
  - `WorkspaceGitFileChange` 新增：`indexStatus: string`、`worktreeStatus: string`、`staged: boolean`、`unstaged: boolean`、`conflicted: boolean`。
  - `WorkspaceGitRootChanges` 新增：`upstream: string | null`、`ahead: number`、`behind: number`、`inProgressOp: "merge" | "cherry-pick" | "rebase" | "revert" | null`、`stagedCount: number`、`unstagedCount: number`、`conflictedCount: number`、`busyAgents: WorkspaceBusyAgent[]`。
  - `WorkspaceGitRefsResponse` 新增：`upstream: string | null`、`ahead: number`、`behind: number`、`inProgressOp: ...`、`busyAgents: WorkspaceBusyAgent[]`。
- **统一写响应 `WorkspaceGitWriteResult`**：
  `{ rootId, operation, summary, output, headBranch, headSha, upstream, ahead, behind, inProgressOp, conflictedFiles }`
- **P2-T1 远端同步接口**：
  - `POST /api/room/{room_id}/workspace/git/fetch`：`{ rootId?, remote?, prune?: true }`
  - `POST /api/room/{room_id}/workspace/git/pull`：`{ rootId?, mode?: "ff-only" | "merge" }`（默认 `"ff-only"`）
  - `POST /api/room/{room_id}/workspace/git/push`：`{ rootId?, remote?, setUpstream?: false }`（严禁 `--force`）
- **P2-T3 轻量暂存与提交接口**：
  - `POST /api/room/{room_id}/workspace/git/stage`：`{ rootId?, paths?: string[], all?: boolean }`
  - `POST /api/room/{room_id}/workspace/git/unstage`：`{ rootId?, paths?: string[], all?: boolean }`
  - `POST /api/room/{room_id}/workspace/git/discard`：`{ rootId?, paths: string[] }`（仅显式路径，严禁 `reset --hard`）
  - `POST /api/room/{room_id}/workspace/git/commit`：`{ rootId?, message: string }`（`stdin` 传参）
- **P2-T4 图谱分支/合并/拣选/中止接口**：
  - `POST /api/room/{room_id}/workspace/git/checkout`：`{ rootId?, ref: string }`（支持切本地分支或从远端分支创建跟踪分支，严禁 `--force`）
  - `POST /api/room/{room_id}/workspace/git/branches`：`{ rootId?, name: string, startPoint?: string, checkout?: boolean }`
  - `POST /api/room/{room_id}/workspace/git/branch/delete`：`{ rootId?, name: string }`（仅执行 `git branch -d -- <name>`，严禁 `-D`；POST body 避免分支名含 `/` 的路径编码问题）
  - `POST /api/room/{room_id}/workspace/git/merge`：`{ rootId?, ref: string }`（常规 `git merge --no-edit -- <ref>`）
  - `POST /api/room/{room_id}/workspace/git/cherry-pick`：`{ rootId?, sha: string }`（常规非 Merge 单提交 `git cherry-pick -- <sha>`）
  - `POST /api/room/{room_id}/workspace/git/abort`：`{ rootId? }`（按 `inProgressOp` 执行对应 `--abort`）

### 4. 第三阶段移动端只读 Git Graph 设计概要（暂不立即实施，已拆解建单）

- **定位**：严格只读、面向 `<= 720px` 移动浏览器（PWA）与 Capacitor Android App；100% 复用阶段一后端 4 个只读 GET API、`gitGraphLayout.ts` 与 `useWorkspaceGitGraph.ts`，零新增后端接口。
- **入口与列表（`P3-T1`）**：在 `MobileWorkspaceBrowser.vue` 顶栏新增只读历史切换按钮（`files | changes | history`），复用多根 `AppSheet` 与 `usePullToRefresh` 下拉刷新；新建 `MobileGitGraphList.vue`，采用分支 `AppSheet` 抽屉筛选、远程分支开关、搜索栏与 `>= 48px` 触控友好两行卡片 + 左侧窄轨道 SVG 泳道。
- **详情与全屏 Diff（`P3-T2`）**：新建 `MobileGitCommitSheet.vue`（基于 `AppSheet` 展示提交详情、Parent 跳转与变更文件清单）；扩展 `MobileWorkspaceViewer.vue` 支持 `viewKind: "commit-diff"` 全屏只读 Inline Diff（复用 `WorkspaceDiffView.vue` `mobile=true`），接入 `mobileBack.ts` 实现「全屏 Diff → Commit 详情 → 历史列表」逐层返回栈。

### 5. 回退策略

- 第一阶段所有新增接口均为只读 `GET`，不改数据库 Schema、不修改移动端视图组件、不改动现有文件浏览与工作区未提交 Diff 契约；第二阶段所有写操作均位于独立模块与受控 POST 路由，且增量读字段保持向后兼容，任一原子任务均可独立回退。

## Implementation steps / 实施步骤

1. **并行波次 1（`P1-T1` + `P1-T2`）**：后端落地 4 个只读 Git API 与测试，前端同步落地 API 契约守卫、纯 TS SVG 泳道布局引擎与 composable 单测；各完成后交 `验收审查` 核验真实 diff 与质量门禁。
2. **串行波次 2（`P1-T3`）**：在 `P1-T2` 验收通过后，落地顶栏常驻入口按钮、独立 `Git Graph` Tab 视图、5 列高密度表、浅深色主题与中英 i18n，交 `验收审查` 核验。
3. **阶段一收口波次 3（`P1-T4`）**：在 `P1-T1` 与 `P1-T3` 均验收通过后，落地 Commit 详情面板与历史文件 Commit Diff Tab（复用 `WorkspaceDiffView.vue`），交 `验收审查` 完成阶段一全链路验收并撰写 `docs/verification/20270101-desktop-git-graph.md`。
4. **阶段二波次 4（`P2-T1`）**：阶段一闭环后，后端先落地按根串行写执行器、状态扩展字段与 `fetch / pull / push` 接口，经 `验收审查` 核验通过。
5. **阶段二并行波次 5（`P2-T2` + `P2-T3` 后端）**：`前端开发` 落地顶栏远端同步 UI（`P2-T2`），同时 `后端开发` 落地 `stage / unstage / discard / commit` 接口（`P2-T3` 后端部分），随后 `前端开发` 完成 `WorkspaceChangesList.vue` 暂存与提交闭环，各自交 `验收审查` 核验。
6. **阶段二收口波次 6（`P2-T4`）**：后端补齐 `checkout / branches / branch/delete / merge / cherry-pick / abort`，前端基于 `reka-ui` `ContextMenu` 落地右键克制菜单与冲突兜底横幅，完成阶段二全链路验收与验证文档收口。
7. **阶段三移动端扩展（`P3-T1` → `P3-T2`，待排期，暂不部署实施）**：复用阶段一只读后端与泳道引擎，在 `MobileWorkspaceBrowser` / `MobileWorkspaceViewer` 补齐移动端只读历史列表、Commit 详情抽屉与全屏 Inline Diff 返回栈闭环。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：Rev 1，工作目录 `D:/SourceCodes/mywork/conflua-git-graph`，用户授权来源频道 `0SQ65RWXM070M` 消息 `#1`。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| P1T1 | T2 (`0SQ68SHTG05ZS`) | [P1T1-backend-readonly-git-history.md](../task/20270101-desktop-git-graph/P1T1-backend-readonly-git-history.md) | 无 | `crates/conflua-workspace` + `crates/conflua-http` 4 个 GET 接口与测试（`A01`） |
| P1T2 | T3 (`0SQ68SMG006WK`) | [P1T2-frontend-api-and-svg-layout.md](../task/20270101-desktop-git-graph/P1T2-frontend-api-and-svg-layout.md) | 无 | `workspaceFilesApi.ts` + `gitGraphLayout.ts` + `useWorkspaceGitGraph.ts` 与单测（`A02`） |
| P1T3 | T4 (`0SQ68TBH8040W`) | [P1T3-topbar-entry-and-graph-tab.md](../task/20270101-desktop-git-graph/P1T3-topbar-entry-and-graph-tab.md) | P1T2 (`T3`) | 顶栏入口 + `WorkspaceGitGraphView.vue` + i18n/主题与组件测试（`A03`） |
| P1T4 | T5 (`0SQ68VAJR06ST`) | [P1T4-commit-detail-and-monaco-diff.md](../task/20270101-desktop-git-graph/P1T4-commit-detail-and-monaco-diff.md) | P1T1 (`T2`), P1T3 (`T4`) | `WorkspaceGitCommitDetail.vue` + Commit Diff Tab 复用 `WorkspaceDiffView.vue` + 阶段一验收（`A04`） |
| P2T1 | T7 (`0SQ6FVT1M06Y0`) | [P2T1-backend-git-write-executor-and-sync.md](../task/20270101-desktop-git-graph/P2T1-backend-git-write-executor-and-sync.md) | P1T4 (`T5`) | `local_git_write.rs` 按根串行写锁 + 扩展状态 + `fetch/pull/push` API 与测试（`A05`） |
| P2T2 | T8 (`0SQ6FXEBG04EC`) | [P2T2-toolbar-remote-sync-ui.md](../task/20270101-desktop-git-graph/P2T2-toolbar-remote-sync-ui.md) | P2T1 (`T7`) | Git Graph 工具栏 `Fetch/Pull/Push`、`↓N/↑M`、忙碌 Agent 确认与刷新（`A06`） |
| P2T3 | T9 (`0SQ6FXGY404D4`) | [P2T3-changes-list-stage-and-commit.md](../task/20270101-desktop-git-graph/P2T3-changes-list-stage-and-commit.md) | P2T1 (`T7`) | `stage/unstage/discard/commit` API + PC `WorkspaceChangesList.vue` 暂存提交闭环（`A07`） |
| P2T4 | T10 (`0SQ6FYJJ007WN`) | [P2T4-graph-context-menu-and-conflict-banner.md](../task/20270101-desktop-git-graph/P2T4-graph-context-menu-and-conflict-banner.md) | P2T2 (`T8`), P2T3 (`T9`) | `checkout/branches/merge/cherry-pick/abort` + `reka-ui` 右键菜单与冲突横幅 + 阶段二验收（`A08`） |
| P3T1 | T12 (`0SQ6GB03M07KH`) | [P3T1-mobile-git-graph-entry-and-list.md](../task/20270101-desktop-git-graph/P3T1-mobile-git-graph-entry-and-list.md) | P1T4 (`T5`)（归属阶段三待排期） | `MobileWorkspaceBrowser.vue` 历史模式入口 + `MobileGitGraphList.vue` 触控列表与分支 `AppSheet`（`A09`） |
| P3T2 | T13 (`0SQ6GBRA00415`) | [P3T2-mobile-commit-detail-and-inline-diff.md](../task/20270101-desktop-git-graph/P3T2-mobile-commit-detail-and-inline-diff.md) | P3T1 (`T12`)（归属阶段三待排期） | `MobileGitCommitSheet.vue` + `MobileWorkspaceViewer.vue` `commit-diff` 全屏 Inline Diff 与 `mobileBack.ts` 返回栈（`A10`） |

- 集成顺序与责任：`P1-T1` 仅触及 `crates/`，`P1-T2` 仅触及 `web/src/services/workspaceFilesApi.ts` 及新增 `gitGraphLayout.ts` / `useWorkspaceGitGraph.ts` 与测试，零重叠可并行；每个任务完成后先经 `验收审查`（`0SQ66KW48071Q`）基于真实 diff 与质量门禁独立审查通过，主责核验并更新任务状态后推进下游（提交遵循用户确认的提交授权）。

## Checks and review / 检查与审查记录

- **Rust 质量门禁**：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked`
- **Web 质量门禁**：`cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`
- **阶段一收口全仓门禁**：`make check`、`make test`、`git diff --check`
- **审查记录**：
  - `P1-T1`（`T2`）：2027-01-01 经 `验收审查` 独立核验通过（消息 `#12`），`cargo fmt/clippy/test`（`conflua-workspace` 19/19、`conflua-http` 72+2+5+6）全绿，任务已置 `done`，待用户确认本地提交授权后独立提交。
  - `P1-T2`（`T3`）：2027-01-01 经 `验收审查` 复审独立核验通过（消息 `#14`，已闭环防抖搜索同步与同 `rootId` 根属性变更感知 2 项问题），`typecheck/lint/format/test`（1449 passed）全绿，任务已置 `done`，待用户确认本地提交授权后独立提交。
  - `P1-T3`（`T4`）：2027-01-01 经 `验收审查` 复审独立核验通过（消息 `#22`，已闭环键盘 `.self`、首屏 `rootsLoading` 防闪烁与选中行节点底色融合），`typecheck/lint/format/test`（1454 passed）全绿，任务已置 `done`，已启动 `P1-T4`（`T5`）。
  - `P1-T4`（`T5`）与阶段一全链路收口：2027-01-01 经 `验收审查` 独立核验一次通过（消息 `#29`，`A01`–`A04` 全闭环、移动端零回归），前后端全量门禁（Web 1459 passed、Rust `conflua-workspace` 19/19 + `conflua-http` 72+13）全绿，任务 `T5` 与阶段一总控 `T1` 已置 `done`，验证报告归档于 [20270101-desktop-git-graph.md](../verification/20270101-desktop-git-graph.md)；已本地提交 `c83f449a`、`1bca54a6`。
  - `P2-T1`（`T7`）：2027-01-01 经 `验收审查` 独立核验一次通过（消息 `#40`，`A05` 达标），`cargo fmt/clippy/test`（`conflua-workspace` 23/23、`conflua-http` 74+13）全绿，任务已置 `done` 并独立提交 `595f908a`。
  - `P2-T2`（`T8`）：2027-01-01 经 `验收审查` 复审独立核验通过（消息 `#45`，`A06` 达标，已闭环切根 `abortSync()`、4xx `details` 边界与无 upstream 忙碌 Agent 提示），`typecheck/lint/format/test`（1465 passed）全绿，任务已置 `done` 并独立提交 `254e56fa`。
  - `P2-T3`（`T9`）：2027-01-01 经 `验收审查` 独立核验前后端双侧均通过（前端消息 `#53` 一次通过 1468 passed；后端消息 `#54` 复审通过 26+75+13，已闭环 `git_discard` 写锁内无解引用叶子符号链接与 `--literal-pathspecs` 字面路径），`A07` 达标，任务已置 `done` 并独立提交 `a632743c`。
  - `P2-T4`（`T10`）与阶段二全链路收口：2027-01-01 经 `验收审查` 独立核验前后端双侧均通过（后端消息 `#59` 一次通过并顺手闭环 `clear_worktree_cache` 与脏工作区归类；前端消息 `#64` 复审通过，已闭环外部 IDE/左侧提交解决冲突后同步清零冲突横幅与 `executeMutation` `finally` 防竞态复位），全仓门禁（Web 1473 passed、Rust `cargo test --workspace --locked` 全绿、移动端零回归）达标，`A05`–`A08` 全闭环，任务 `T10` 与阶段二总控 `T6` 已置 `done`，验证报告归档于 [20270101-desktop-git-graph.md](../verification/20270101-desktop-git-graph.md)。
