# Task / 子任务 T03：frontend-monaco-and-workbench-core

最后修改时间: 2026-12-26 21:13:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20261225-workspace-file-workbench.md](../../intent/20261225-workspace-file-workbench.md)
  - 总计划：[20261225-workspace-file-workbench.md](../../plan/20261225-workspace-file-workbench.md)（修订 5 · 全量只读工作台）
  - 频道任务：`T4`（ID `0SMXZ38S4052C`，父任务 `T1` / `0SMXZ0Z4M05P7`）
- **交付目标与验收**：
  - 引入并配置 `monaco-editor` 离线按需懒加载与 Vite worker 打包，构建独立的**多根只读工作区**前端领域模块与 API 客户端（左侧多根侧边栏 `WorkspaceMultiRootSidebar.vue` + 右侧纯文件 Tab 全宽全高只读舞台 `WorkspaceEditorStage.vue`），支持类 VS Code Multi-Root 目录树、跨根快速检索、标题栏单图标切换变更列表、顶部直出文件/预览/Diff Tab 与跨根消歧、Markdown 独立预览 Tab（移除分栏）、只读 Monaco 源码浏览与 Monaco DiffEditor（**本期不引入编辑、保存、脏状态与冲突弹窗**），覆盖验收 **`A03`、`A06`、`A07`**。
- **可写范围与前置依赖**：
  - 前置依赖：无（按总计划 `C01` 项目级多根只读工作区接口契约与 `T01`、`T02` 并行开发）。
  - 可写文件边界：
    - 修改 `web/package.json`、`web/pnpm-lock.yaml`、`web/vite.config.ts`（如需显式分包/worker 规则）
    - 新增 `web/src/services/workspaceFilesApi.ts`（对接 `/api/room/{room_id}/workspace/{roots,tree,search,file,git/changes,git/diff}` 全部 `GET` 只读接口）
    - 新增 `web/src/domains/workspace/`（`monacoLoader.ts`、`useWorkspaceMultiRoot.ts`、`WorkspaceMultiRootSidebar.vue`、`WorkspaceEditorStage.vue`、`WorkspaceFileTree.vue`、`WorkspaceChangesList.vue`、`WorkspaceMarkdownView.vue`、`WorkspaceMonacoEditor.vue`、`WorkspaceDiffView.vue` 及 scoped CSS；本期仅做 PC 桌面端，不新增移动端文件组件）
    - 新增 `web/tests/` 下 `workspace` 对应单元测试
  - 共享约束：本任务**不修改** `web/src/App.vue`、`web/src/domains/room/`、`web/src/domains/settings/`、`web/src/services/shell/`、`web/src/services/keyboardShortcuts.ts` 与 `web/src/i18n/{zh-CN,en}.ts`（由 `T04` 统一收口集成；`T03` 组件文案可先通过 props/回退英文键或明确定义 `workspace.*` key 约定并在交付说明中列出清单供 `T04` 收口）。
- **实施步骤与检查入口**：
  1. 在 `web/` 安装锁定 `monaco-editor`，封装 `monacoLoader.ts`（动态导入 + Vite `?worker` 离线配置 + `conflua-light` / `conflua-dark` 主题跟随，确保聊天首屏零引入 Monaco）。
  2. 实现 `workspaceFilesApi.ts`（复用 `apiClient`，严格类型校验与错误码透传，自动兼容多 PC `/local/remote-proxy`、LAN 与 Gate）。
  3. 实现 `WorkspaceMultiRootSidebar.vue`（承接左面板切至 `文件` 后的主体；标题栏右侧提供「文件 / 变更」单图标切换按钮 + 刷新按钮，移除添加目录 `+` 按钮与下方「目录 / 变更」胶囊条）：
     - 目录模式：标题栏下方直接展示跨根搜索框 `Ctrl+P` 与多根折叠树（主工作区为根节点 1，各活跃 Worktree 频道追加为同级根节点，支持单根懒加载与聚焦当前频道所属根）；
     - 变更模式（切换图标高亮激活）：标题栏下方直接按根节点扁平列出相对 `HEAD` 的全部改动文件与 `+N/-M`（不设暂存筛选条与暂存子分组，含非 Git 根优雅提示）。
  4. 实现 `WorkspaceEditorStage.vue`（右侧纯净全屏只读舞台，顶部 `50px` Tab 栏直接专供打开的文件、Markdown 预览与 Diff 使用，不含 `聊天室`/`流程` 与保存/脏状态）：
     - 多 Tab 按 `(rootId, path, viewKind: "preview"|"source"|"diff")` 唯一键管理，跨根打开同名文件时自动附带轻量根标识胶囊（如 `file-wb` / `主工作区`）；
     - Markdown 与 VS Code 一致移除分栏模式：点击 `.md` 默认打开独立渲染预览 Tab（`预览 <filename>`，复用 `markdown-it` + `codeHighlight.ts`），工具栏提供「查看源码」在另一独立 Tab 以只读 Monaco 打开原文，源码 Tab 亦提供「打开预览」；
     - Git 变更项默认以全宽只读 Monaco `DiffEditor` Tab 打开（并排/行内切换、上下改动导航、查看源文件）；
     - 源码/配置以 `readOnly: true`（`domReadOnly: false`）只读 Monaco 打开，支持查找、折叠、选中复制与行号跳转高亮，并提供「刷新」与「在外部 IDE 打开」。
  5. 补齐 `workspaceFilesApi` 与核心组件单测并运行：
     - `cd web && corepack pnpm run typecheck && corepack pnpm run lint && corepack pnpm run format && corepack pnpm run test && corepack pnpm run build`

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-file-workbench`（分支 `conflua/file-workbench`，基线 `41de43a3`）
- 实际变更与偏差：
  - 依赖：`web/package.json`、`web/pnpm-lock.yaml`（锁定安装 `monaco-editor@0.58.0`）。`web/vite.config.ts` 无需改动（Vite 原生完成异步 chunk 与 `?worker` 路径改写）。
  - API 客户端：`web/src/services/workspaceFilesApi.ts`（纯 `GET` 只读封装 `C01` 全部 6 个接口：`fetchWorkspaceRoots`、`fetchWorkspaceTree`、`searchWorkspaceFiles`、`fetchWorkspaceFile`、`fetchWorkspaceGitChanges`、`fetchWorkspaceGitDiff`，复用 `apiClient` 自动兼容 `/local/remote-proxy`、LAN 与 Gate；`changes` 保持扁平 `files[]`，`diff` 无 `scope` 参数）。
  - 领域模块 `web/src/domains/workspace/`（14 文件，100% 只读且仅 PC 桌面端，零编辑/保存/脏标记/冲突逻辑，零移动端组件）：
    - `monacoRuntime.ts`：集中静态 `?worker` 导入（适配 `monaco-editor@0.58.0` package `exports` 映射 `monaco-editor/editor/editor.worker?worker` 与 `monaco-editor/language/{json,css,html,typescript}/*.worker?worker`），仅由 `monacoLoader.ts` 动态 `import("./monacoRuntime")` 按需加载。
    - `monacoLoader.ts`：离线懒加载封装、`conflua-light` / `conflua-dark` 主题定义与 `MutationObserver` 实时跟随、只读编辑器/Diff 配置（`readOnly: true`、`domReadOnly: false`、`originalEditable: false`）。
    - `workspacePaths.ts`：路径规范化、Markdown 判定、Monaco 语言推断、`(rootId, path, viewKind)` Tab 键、根徽标短名、体积/状态字样与变更统计工具。
    - `workspaceI18n.ts`：`WORKSPACE_TRANSLATE_KEY`、`WORKSPACE_DEFAULT_MESSAGES`、`WORKSPACE_I18N_KEYS`（共 70 个 `workspace.*` key，支持 `vue-i18n` `$t`/`$te` 或注入翻译函数，未接入 `T04` 前回退英文默认文案）。
    - `useWorkspaceMultiRoot.ts`：多根状态管理 composable（`sidebarMode: "files" | "changes"`、单根/目录懒加载缓存、跨根防抖搜索、扁平 Git 变更与树状态角标映射、`(rootId, path, viewKind)` 多 Tab、跨根同名自动消歧 `needsRootDisambiguation`、切换房间自动取消在途请求并重置、`buildExternalOpenPayload`）。
    - `WorkspaceMultiRootSidebar.vue`：左面板「文件」主体（头部右侧仅保留「文件/变更」单图标切换按钮——变更态蓝色高亮——与刷新按钮；无 `+` 添加目录按钮、无「目录/变更」胶囊条；暴露 `focusSearch()`）。
    - `WorkspaceFileTree.vue` + `WorkspaceTreeBranch.vue`：VS Code 式 Multi-Root 折叠树（主工作区为根 1，Worktree 频道为同级根并高亮当前活跃频道，单层懒加载，文件右侧显示 `M`/`A`/`D`/`U`/`R` 状态）。
    - `WorkspaceChangesList.vue`：按根分组的相对 `HEAD` 扁平变更列表与 `+N/-M`（零暂存筛选条与暂存子分组，含非 Git 根降级提示与全仓无变更空态）。
    - `WorkspaceEditorStage.vue`：右侧全宽全高纯净只读舞台（顶部 `50px` Tab 栏专供打开的文件/预览/Diff，带 `2px` 蓝色激活下划线与跨根同名轻量根胶囊；次级 `42px` 子栏放根徽标 + 面包屑 + 只读动作；二进制/超限保护卡；底部 `28px` 状态栏）。
    - `WorkspaceMarkdownView.vue`：独立全宽居中 Markdown 预览 Tab（无分栏），复用 `markdown-it`（`html: false`）与 `@/domains/room/codeHighlight`，支持代码块复制与安全相对链接跳转。
    - `WorkspaceMonacoEditor.vue`：只读 Monaco 源码浏览（支持查找、折叠、选中复制、行号跳转高亮；暴露 `revealLine`/`focus`）。
    - `WorkspaceDiffView.vue`：只读 Monaco `DiffEditor`（并排/行内切换、HEAD vs Working Tree 双侧标题栏、上下改动导航；暴露 `nextChange`/`previousChange` 并 emit `hunk-change`）。
    - `index.ts`：统一公共导出入口。
  - 单元测试：`web/tests/services/workspaceFilesApi.test.ts`、`web/tests/domains/workspace/{workspacePaths,useWorkspaceMultiRoot,workspaceComponents}.test.ts`。
  - 边界确认：未修改 `App.vue`、`domains/room/`、`domains/settings/`、`services/shell/`、`keyboardShortcuts.ts`、`i18n/{zh-CN,en}.ts`、`AppIcon.vue` 及主仓 `D:/SourceCodes/mywork/conflua`。
  - 关键偏差修正：实测 `monaco-editor@0.58.0` `package.json` `exports` 仅导出 `./*` → `./esm/vs/*.js` 且 Vite 要求 `?worker` 为静态导入，因此抽离异步加载模块 `monacoRuntime.ts` 并使用 `monaco-editor/editor/editor.worker?worker` 等导出路径。
- 供 `T04` 接入的 `workspace.*` i18n key 清单（70 项，完整定义与默认英文文案见 `web/src/domains/workspace/workspaceI18n.ts`）：
  - `workspace.sidebar.*`：`title`、`toggleChanges`、`toggleFiles`、`refresh`、`searchPlaceholder`、`clearSearch`、`searchLoading`、`searchEmpty`、`searchError`、`searchTruncated`、`rootsLoading`、`rootsEmpty`、`rootsError`、`retry`、`treeLoading`、`treeEmpty`、`treeError`、`treeTruncated`、`changesLoading`、`changesError`、`changesEmptyTitle`、`changesEmptyHint`、`changesTruncated`、`nonGitRepoTitle`、`nonGitRepoHint`、`rootMainBadge`、`rootWorktreeBadge`、`rootChangesCount`、`rootDirectoryLabel`
  - `workspace.stage.*`：`emptyTitle`、`emptyHint`、`tabPreviewPrefix`、`tabDiffSuffix`、`closeTab`、`markdownBadge`、`readonlyBadge`、`viewSource`、`openPreview`、`viewSourceFile`、`refresh`、`openExternalIde`、`diffSideBySide`、`diffInline`、`diffPrevChange`、`diffNextChange`、`diffOriginalLabel`、`diffModifiedLabel`、`diffHunkCounter`、`diffEmpty`、`loadingFile`、`loadingDiff`、`loadingEditor`、`loadFileError`、`loadDiffError`、`loadEditorError`、`binaryTitle`、`binaryHint`、`truncatedTitle`、`truncatedHint`、`diffBinaryHint`、`diffTruncatedHint`、`statusPreview`、`statusSource`、`statusDiff`、`statusRoot`、`statusReadonlyMode`、`statusChanges`
  - `workspace.markdown.*`：`copyCode`、`copiedCode`、`empty`
- 检查结果：
  - `corepack pnpm run typecheck`：通过（0 errors）
  - `corepack pnpm run lint`：通过（0 errors）
  - `corepack pnpm run format`：通过（All matched files use Prettier code style）
  - `corepack pnpm run test`：通过（188 test files / 1201 tests passed）
  - `corepack pnpm run build`：通过（当前 `T03` 尚未挂载至 `App.vue`，主聊天产物零 Monaco 静态引用；`dist/assets/index-DXt_pkwb.js`）
  - 独立 Vite Release 构建探针（同时打包 `index.html` 与挂载 `WorkspaceMultiRootSidebar` + `WorkspaceEditorStage` 的虚拟入口，`base: "/static/"`）：
    - 独立异步 chunk：`monacoRuntime-Gk668E-W.js`（4,236.95 kB / gzip 1,096.52 kB）、`monacoRuntime-DEiXf3CR.css`（191.54 kB / gzip 28.53 kB）、`codicon-MIjLT6Vj.ttf`（154.52 kB）
    - 5 个离线 worker 已改写为 `/static/assets/*`：`editor.worker-Dmi6ECmB.js`、`json.worker-D3GCTToh.js`、`html.worker-CnkCuvt5.js`、`css.worker-CyawC0NT.js`、`ts.worker-ZsO55BPK.js`
    - 主入口 `main-BEqYonta.js` 核验：`MonacoEnvironment` / `editor.worker` / `monacoRuntime` 均为 `false`
    - 外网 CDN（`jsdelivr` / `unpkg` / `cdnjs`）扫描：0 命中
  - `git diff --check`：通过（无空白/冲突问题）
- 风险与阻塞：无；真实浏览器内 Monaco 交互、Worker 运行与明暗主题切换待 `T04` 接入 `RoomPage` 及 `T05` 集成验收时复核。
