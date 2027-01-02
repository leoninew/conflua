# Plan / 计划：git-graph-explore-and-compare

最后修改时间: 2027-01-02 16:30:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：[20270102-git-graph-explore-and-compare.md](../intent/20270102-git-graph-explore-and-compare.md)（`Accepted`）
- 所属频道与主控任务：`0SQDP1MM804VP` / Stage 1 主控任务 `T1`（`0SQDVJC6807AZ`）
- 验收标准映射：`A01`–`A05`
- 工作目录与基线：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `15909926`）

## Technical decisions / 技术设计与决策

### 1. 锁定前后端只读 HTTP API 契约（`S1T1` 与 `S1T2` 共享单一真源）

所有接口均挂载在 `/api/room/{room_id}/workspace/git/...`，均为纯 `GET` 只读接口，响应体严格使用 `camelCase`，错误信封沿用 `{"code","error","requestId"}`，全部复用 `LocalWorkspaceGitReader::run_git`（含 `GIT_OPTIONAL_LOCKS=0`、`GIT_TERMINAL_PROMPT=0`、`core.quotepath=false`、超时护栏与 Windows `CREATE_NO_WINDOW`），且对既有调用方 100% 向后兼容。

#### 1.1 扩展 `GET /api/room/{room_id}/workspace/git/log`

- **查询参数**（新增项全部可选，默认保持旧行为）：
  - `root_id?: string`（默认 `"main"`）
  - `branch?: string`（保留旧参数兼容）
  - `branches?: string`（**新增**：逗号分隔的多个 ref 短名或 `fullName`，去空项与去重后最多 `20` 个；若同时传 `branch` 与 `branches` 则合并去重；单项经 `validate_git_ref_name` 校验，非法返回 `422 workspace_git_invalid_ref`，超 `20` 项返回 `422 validation_error`，仓库不存在返回 `404 workspace_git_ref_not_found`）
  - `include_remotes?: boolean`（默认 `true`；无任何 `branch`/`branches` 时决定是否加 `--remotes` 及展示远端徽标；当选中了任意远端分支时始终展示远端徽标）
  - `q?: string`（提交信息关键词，最长 `200` 字符，禁 NUL）
  - `author?: string`（**新增**：作者姓名/邮箱关键词，最长 `200` 字符，禁 NUL；传递 `--fixed-strings --regexp-ignore-case --author=<author>`）
  - `path?: string`（**新增**：相对路径，最长 `2000` 字符，经 `normalize_relative_path(raw, false)` 严格校验禁止 `..`/绝对路径/`.git`/控制字符；作为 `--follow -- <path>` 传入 `git log` 以追踪单文件重命名历史，目录路径亦正常工作）
  - `order?: "topo" | "date" | "author-date"`（**新增**：默认 `"topo"`；分别对应 `--topo-order`、`--date-order`、`--author-date-order`；非法值返回 `422 validation_error`）
  - `first_parent?: boolean`（**新增**：默认 `false`；为 `true` 时传入 `--first-parent`）
  - `limit?: usize`（默认 `100`，`1..=500`）
  - `skip?: usize`（默认 `0`，`0..=100000`）
- **细则**：
  - 精确 SHA 回退（当 `skip == 0 && parsed.is_empty()` 且 `q` 为合法 4..=40 hex 时）**仅在 `author` 为空且 `path` 为空时执行**，避免绕过作者/路径过滤条件；多分支模式下 `is_commit_in_scope` 检查 commit 是否为任一选中分支的祖先。
  - 响应体保持既有 `WorkspaceGitLogResponse` 结构完全不变。

#### 1.2 扩展 `GET /api/room/{room_id}/workspace/git/commits/{sha}` 与 `/diff`

- **新增查询参数**：`parent_index?: usize`（默认 `0`）。
- **校验规则**：
  - 解析 commit 后读取 `parents` 列表；
  - 若 `parents.is_empty()`（根提交）：仅 `parent_index == 0` 合法（对比 `--root`），`parent_index > 0` 返回 `422 validation_error`；
  - 若 `!parents.is_empty()`：`parent_index < parents.len()` 合法，否则返回 `422 validation_error`。
- **响应增量字段（向后兼容）**：
  - `WorkspaceGitCommitDetailResponse` 新增 `parentIndex: number`、`parentSha: string | null`；`files` / `totalFiles` / `truncated` / `stats` 基于 `parents[parent_index]` 计算。
  - `WorkspaceGitCommitDiffResponse` 新增 `parentIndex: number`；`parentSha` 与 `originalContent` 均取自 `parents[parent_index]`。

#### 1.3 新增 `GET /api/room/{room_id}/workspace/git/commits/{sha}/file`

- **查询参数**：`root_id?: string`（默认 `"main"`）、`path: string`（必填，经 `normalize_relative_path(path, false)` 校验）。
- **行为**：校验 `sha` 并解析 commit，调用 `read_rev_blob(&root.path, &resolved_sha, &rel_path, max_file_bytes)` 读取 blob；不存在返回 `404 workspace_file_not_found`；使用 `git cat-file -s <sha>:<path>` 获取真实 `size`（兜底 `bytes.len() as u64`）；应用 `detect_binary` 与 2 MiB 截断守卫（二进制或截断时 `content: ""`、`lineEnding: "none"`）。
- **响应 `200 OK`（`WorkspaceGitCommitFileResponse`）**：
  ```json
  {
    "rootId": "main",
    "sha": "<40-char>",
    "shortSha": "<8-char>",
    "path": "src/main.rs",
    "content": "...",
    "size": 1234,
    "isBinary": false,
    "truncated": false,
    "encoding": "utf-8",
    "lineEnding": "lf",
    "languageHint": "rust"
  }
  ```

#### 1.4 新增 `GET /api/room/{room_id}/workspace/git/compare`

- **查询参数**：
  - `root_id?: string`（默认 `"main"`）
  - `base: string`（必填，commit SHA `4..=40` hex，非法返回 `422 workspace_git_invalid_ref`，不存在返回 `404 workspace_git_commit_not_found`）
  - `head: string`（必填，commit SHA `4..=40` hex **或**字面量 `"WORKING"` 表示当前工作区含 staged/unstaged/untracked 状态）
- **行为**：
  - `head != "WORKING"`：解析 `base_sha` 与 `head_sha`，通过 `git diff --no-commit-id -r -M --name-status -z <base> <head>` 和 `--numstat -z <base> <head>` 汇总文件清单与总增删行（上限 `max_git_files = 2000`，过滤 `.git` 路径），返回 `baseCommit` 与 `headCommit` 完整摘要（含 `refs` 与 `isHead`）。
  - `head == "WORKING"`：执行 `git diff -M --name-status -z <base>` 与 `--numstat -z <base>`，并合并 `git status --porcelain=v2 -z -uall` 中的 untracked 文件（状态 `U`，文本文件统计新增行数、二进制文件 `isBinary: true` 且 `insertions/deletions: null`，跳过 `.git` 路径）；`headSha: null`、`headIsWorking: true`、`headCommit: null`。
- **响应 `200 OK`（`WorkspaceGitCompareResponse`）**：
  ```json
  {
    "rootId": "main",
    "baseSha": "<40-char>",
    "headSha": "<40-char or null>",
    "headIsWorking": false,
    "baseCommit": { "...WorkspaceGitCommitSummary..." },
    "headCommit": { "...WorkspaceGitCommitSummary or null..." },
    "files": [ "...WorkspaceGitCommitFileChange..." ],
    "totalFiles": 12,
    "truncated": false,
    "stats": { "insertions": 120, "deletions": 45 }
  }
  ```

#### 1.5 新增 `GET /api/room/{room_id}/workspace/git/compare/diff`

- **查询参数**：`root_id?: string`（默认 `"main"`）、`base: string`（必填 SHA）、`head: string`（必填 SHA 或 `"WORKING"`）、`path: string`（必填相对路径）、`old_path?: string`（可选相对路径）。
- **行为**：
  - 原始侧读取 `<base_sha>:<effective_old_path | rel_path>`；
  - 修改侧在 `head == "WORKING"` 时经 `resolve_sandboxed_path` 读取当前磁盘文件（禁止越权与软链逃逸，2 MiB 截断守卫），否则读取 `<head_sha>:<rel_path>`；
  - 两侧均不存在返回 `404 workspace_file_not_found`；复用 `detect_binary`、`infer_language_hint`、`build_unified_diff`。
- **响应 `200 OK`（`WorkspaceGitCompareDiffResponse`）**：
  ```json
  {
    "rootId": "main",
    "baseSha": "<40-char>",
    "headSha": "<40-char or null>",
    "headIsWorking": false,
    "path": "src/main.rs",
    "oldPath": null,
    "status": "M",
    "languageHint": "rust",
    "originalExists": true,
    "modifiedExists": true,
    "originalContent": "...",
    "modifiedContent": "...",
    "isBinary": false,
    "truncated": false,
    "unifiedDiff": "..."
  }
  ```

### 2. 前端架构与模块边界

- **纯逻辑层（`S1T2`）**：
  - `workspaceFilesApi.ts`：新增/扩展请求函数与强类型运行时守卫（走 `workspaceBaseUrl` + `apiClient`，自动兼容远端 peer proxy）。
  - `gitGraphLayout.ts`：新增 `isUncommitted` / `dashed` 字段与 `buildUncommittedGraphRowLayout`，保持既有 DAG 分页续算零变化。
  - `gitFileTree.ts`：零 Vue 依赖纯函数 `buildGitChangedFileTree(files, filterQuery)`，自动折叠单目录链、目录优先排序、返回展开目录默认集合与文件计数。
  - `useWorkspaceGitGraph.ts`：统一管理多分支、排序、`firstParent`、防抖作者筛选、文件路径过滤、Merge `parentIndex`、未提交选中态与双提交对比态（独立 `AbortController` 与 `requestSeq` 防竞态）。
  - `useWorkspaceMultiRoot.ts` & `workspacePaths.ts`：扩展 `WorkspaceTabViewKind`（`+ "commit-file" | "commit-compare-diff"`）并增加 `openCommitFile`、`openCommitCompareDiff`、`openGitGraphForPath`（通过 `gitGraphNavigationRequest` 信号与 `WorkspaceGitGraphView` 解耦联动，无需侵入 `RoomPage.vue`）。
- **视图层（`S1T3`）**：
  - 拆分 `WorkspaceGitBranchFilter.vue`（多选搜索 Popover）与 `WorkspaceGitChangedFiles.vue`（复用于 Commit 详情、Compare 对比与 Uncommitted Changes 的树/列表 + 过滤 + 右键菜单组件），避免把 `WorkspaceGitGraphView.vue` / `WorkspaceGitCommitDetail.vue` 堆成巨石文件。
  - 详情区支持底部/右侧分栏与拖拽分隔条（宽度/高度限幅、持久化至 `localStorage`）；移动端 `MobileWorkspaceBrowser.vue` / `MobileWorkspaceViewer.vue` 零改动。

### 3. 隔离集成测试策略（`S1T4`）

- 严禁停止或干扰宿主端口 `9081` 的在运 Conflua 实例及生产数据库。
- 在临时目录创建带丰富 Git 历史（多分支、Merge 提交、重命名文件、未提交 staged/unstaged/untracked 改动）的测试仓库与独立 SQLite 数据库，以独立端口（如 `CONFLUA_SERVER__PORT=19081`、`CONFLUA_PLUGIN_SYNC__ENABLED=false`、`CONFLUA_REMOTE_ACCESS__ENABLED=false`）启动新编译的 `conflua-server`，并启动 Vite 开发服务器（`VITE_API_PROXY_TARGET=http://127.0.0.1:19081`、`VITE_DEV_PORT=19080`）。
- 通过 Chrome DevTools MCP 打开 `http://localhost:19080`，创建指向该测试 Git 仓库的临时房间并打开 Git Graph，逐项实操验证所有 Stage 1 功能点，核查 Console 零未捕获错误、Network 零 5xx 报错，测试完成后关闭临时进程并清理临时目录。

### 4. 回退策略

- 本阶段全部后端改动为纯只读 `GET` 接口与向后兼容字段扩展，不修改数据库 Schema，不改动任何 Git 写逻辑或移动端组件；任一任务均可独立回退。

## Implementation steps / 实施步骤

1. **并行波次 1（`S1T1` + `S1T2`）**：`后端开发` 落地后端扩展/新增接口与 Rust 测试，`前端开发` 同步落地 API 契约、泳道/文件树模型与状态机单测；零文件重叠。
2. **串行波次 2（`S1T3`）**：`S1T2` 完成后，主责审 diff 并放行 `前端开发` 推进 `S1T3` 界面组件、单文件历史入口与 i18n/组件单测。
3. **合流验收与浏览器 E2E 波次 3（`S1T4`）**：`S1T1` 与 `S1T3` 均完成后，由 `验收审查` 核验真实 diff、运行全仓 `make check` / `make test`，并在隔离后端 + Vite dev server 上通过 Chrome DevTools MCP 完成端到端集成测试，归档 `docs/verification/20270102-git-graph-explore-and-compare.md`；主责复核通过后按授权执行 Stage 1 本地 `git commit`。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：Rev 1，工作目录 `D:/SourceCodes/mywork/conflua`（`develop` `15909926`），用户授权来源频道 `0SQDP1MM804VP` 消息 `#6`、`#7`。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| S1T1 | T2 (`0SQDVR0DG07Q6`) | [S1T1-backend-log-compare-snapshot.md](../task/20270102-git-graph-explore-and-compare/S1T1-backend-log-compare-snapshot.md) | 无 | `crates/conflua-workspace` + `crates/conflua-http` 只读增强/新增接口与测试（`A01`） |
| S1T2 | T3 (`0SQDVR31006ES`) | [S1T2-frontend-api-graph-state.md](../task/20270102-git-graph-explore-and-compare/S1T2-frontend-api-graph-state.md) | 无 | `workspaceFilesApi.ts` + `gitGraphLayout.ts` + `gitFileTree.ts` + `useWorkspaceGitGraph.ts` + `useWorkspaceMultiRoot.ts` 与单测（`A02`） |
| S1T3 | T4 (`0SQDVVJXG07AP`) | [S1T3-frontend-ui-detail-tree-file-history.md](../task/20270102-git-graph-explore-and-compare/S1T3-frontend-ui-detail-tree-file-history.md) | S1T2 (`T3`) | Git Graph 多维筛选/Uncommitted/双提交对比/可调树形详情/历史快照/单文件历史 UI、i18n 与测试（`A03`, `A04`） |
| S1T4 | T5 (`0SQDVYGDW06ZK`) | [S1T4-verification-and-browser-e2e.md](../task/20270102-git-graph-explore-and-compare/S1T4-verification-and-browser-e2e.md) | S1T1 (`T2`), S1T3 (`T4`) | 真实 diff 审查、全仓门禁、Chrome DevTools + dev server 集成测试与验证报告（`A05`） |

- 集成顺序与责任：`S1T1` 仅修改 `crates/`，`S1T2` / `S1T3` 仅修改 `web/`，前后端零文件冲突；每个任务完成后向主责 `产品`（`0SQDP37F40493`）回报，主责核验真实 diff 后推进下一波次并在 `S1T4` 全部绿灯后收口提交。

## Checks and review / 检查与审查记录

- **Rust 质量门禁**：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked`
- **Web 质量门禁**：`cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`
- **浏览器 E2E 集成测试**：隔离端口 `conflua-server` + Vite dev server + Chrome DevTools MCP 实测核心交互链路
- **审查记录**：
  - 2027-01-02 首轮独立验收（`S1T4` / `验收审查`）：后端 `S1T1` 与全仓 Rust/Web/Python 门禁全绿，隔离 Chrome DevTools 浏览器 E2E 拦截 3 项前端问题（首开未触发 `loadChanges` 缺失 Uncommitted 行、退出对比残留 `compareAnchorSha` 吞首次 `Esc`、`onClearAllFilters` 未清防抖定时器），定向回报修复。
  - 2027-01-02 二轮复验（`S1T4` / `验收审查`）：3 项修复真实 diff、Web 全量门禁（246 文件 / 1639 测试）与隔离浏览器回归全通过，`A01`–`A05` 全部达成，验证报告已归档至 [20270102-git-graph-explore-and-compare.md](../verification/20270102-git-graph-explore-and-compare.md)（`Accepted`）。
