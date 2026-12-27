# Intent / 意图：mobile-workspace-viewer

最后修改时间: 2026-12-27 18:00:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **背景与痛点**：
  - Conflua 已在 PC 桌面端（`> 720px`）落地项目级多根只读文件与 Git 变更工作台（后端 7 个纯 `GET` 接口 `/api/room/{room_id}/workspace/{roots,tree,search,file,raw,git/changes,git/diff}` 与离线按需懒加载 Monaco）。
  - 移动端（`<= 720px`，含 Mobile Web 与 Android Capacitor 壳）当前保持 4 页签（`频道 / 成员 / 聊天室 / 流程`），未接入文件查看能力：在手机上通过 LAN / Gate 远程监督 Agent 协作时，无法点击聊天消息里的文件路径核对文档/代码行，也无法快速浏览仓库目录与审阅 Git 变更 Diff。
- **目标**：
  1. **入口极简融合（方案 A）**：移动端顶栏扩展为 5 页签 **`频道 | 成员 | 聊天室 | 流程 | 文件`**；在 `聊天室` 点击消息中的项目内相对路径（含 `:line` / `#L10-L20`）时**不切换 Tab**，直接推入**全屏只读文件查看器**，返回后无缝回到原聊天滚动位置。
  2. **极简单行工具条 + 层级钻取目录 + 跨根搜索 + Git 变更清单**：
     - 进入 `文件` Tab 后，顶部工具条收敛为**单行**：左侧为工作区根选择条（多根时点开 `AppSheet` 切换主工作区 / Worktree / 全部工作区），右侧紧排 3 个图标按钮（从左到右）：**`搜索（Search）`**、`目录/变更切换（FileDiff）`、`刷新（RefreshCw）`；
     - 点击 `搜索` 图标激活高亮并在工具条下方按需展开搜索输入框，跨根搜索路径并以根标签消歧（点 `×` 或按返回键收起回单行）；
     - 目录浏览采用**单层文件夹钻取 + 可点击面包屑**（天然契合后端单层 `GET /tree`），规避移动端多层缩进挤压；
     - 变更列表按根扁平展示相对 `HEAD` 的只读改动与 `+N/-M` 统计（无暂存/未暂存筛选），支持下拉刷新（复用 `usePullToRefresh`）。
  3. **统一延迟加载只读 Monaco + Markdown / 图片复用**：
     - 全屏只读查看器无 PC 多 Tab 栏，支持站内 Markdown 相对链接压栈浏览；
     - **Markdown** 默认复用 `WorkspaceMarkdownView` 全宽阅读（移动端表格横滑、点击文内工作区图片呼起 `ImageLightbox`），右上单按钮切换源码/预览；
     - **源码查看** 复用延迟加载的只读 `WorkspaceMonacoEditor`（移动端专项调优：`domReadOnly: true` 防误弹软键盘、窄屏行号 `lineNumbersMinChars: 3`、关闭 `glyphMargin`/`folding`/`minimap`/`overviewRuler`、顶栏自动换行 Wrap 开关与复制、消息行号跳转高亮）；
     - **Git Diff** 统一复用延迟加载的只读 `WorkspaceDiffView`（强制行内单列 `renderSideBySide: false` + `hideUnchangedRegions` 折叠未改动代码段 + `domReadOnly: true` + 上下处差异跳转 + 一键查看源文件）；
     - **图片查看** 复用 `/workspace/raw` 与 `ImageLightbox`（缩放、Android 保存相册/分享，SVG 支持预览/源码切换）；二进制与超限大文件走结构化守卫提示卡，移动端隐藏外部 IDE 入口。
  4. **按需懒加载与 Android 返回键栈**：
     - 进入聊天室时不预拉工作区数据，仅在首次切入 `文件` Tab 或点击聊天路径时触发请求；Monaco 仅在打开源码/Diff 时动态加载，严禁进入首屏主 chunk；
     - 完整接入 `useBackHandler` 逐层回退：`ImageLightbox` → 查看器站内链接栈 → 关闭查看器 → 多根抽屉 → 目录钻取上级 → 关闭搜索框。

## UI prototype / 界面原型（Ardot）

- **原型画布**：Ardot 独立文件 **`Conflua 移动端文件查看`**（`cocraft://localhost/file/762547031821912?node_id=0%3A1`，Page 1），8 块 390×844 高保真画板已由用户审阅定稿（`seq:6`–`seq:11`）：
  - `2:5`：`01 · 聊天室入口与消息路径直达`
  - `2:146`：`02 · 文件 Tab · 目录钻取与多根面包屑`（单行工具条：`根切换` + `[🔍][📄±][↻]`）
  - `2:351`：`03 · 文件 Tab · 跨根搜索结果态`（点击 `🔍` 激活并展开搜索输入框）
  - `2:529`：`04 · 文件 Tab · Git 变更清单（相对 HEAD）`（单行工具条，`FileDiff` 激活态）
  - `2:723`：`05 · 全屏查看器 · Markdown 预览`
  - `2:837`：`06 · 全屏查看器 · 延迟加载只读 Monaco（行号高亮）`
  - `2:1035`：`07 · 全屏查看器 · Monaco 行内 Diff（Dark）`
  - `2:1240`：`08 · 图片灯箱、多根抽屉与关键边界态`

## Scope / 范围

- **纳入本轮范围（纯前端 `web/` + 工程文档）**：
  1. `monacoLoader.ts`、`WorkspaceMonacoEditor.vue`、`WorkspaceDiffView.vue`、`WorkspaceMarkdownView.vue` 移动端轻量调优与向后兼容扩展（PC 行为零回归）；
  2. 新增 `MobileWorkspaceBrowser.vue`（单行工具条、按需展开搜索、单层文件夹钻取与面包屑、多根 `AppSheet`、相对 `HEAD` 变更清单、下拉刷新、返回栈）；
  3. 新增 `MobileWorkspaceViewer.vue`（全屏只读查看器：内部链接栈、Markdown/图片灯箱/延迟加载只读 Monaco/行内 Diff/二进制与超限守卫态、自动换行、复制、极简状态栏、Android 返回栈）；
  4. `useRoomPanel.ts`、`RoomConversationHeader.vue`、`room-responsive.css`、`RoomPage.vue` 接入第 5 页签 `文件`、按需懒加载与聊天消息路径直达；
  5. 补齐 `workspaceI18n.ts`、`zh-CN.ts`、`en.ts` 对称文案及前端单元/集成测试与生产构建验证。
- **明确不纳入本轮范围**：
  - **零后端改动**（复用现有 7 个 `/api/room/{room_id}/workspace/*` 只读接口，零 DB Schema 迁移）；
  - 不修改 `desktop/` Rust 壳与 `mobile/` Android 原生工程；
  - 不引入任何文件编辑、保存或 Git 写操作；不在移动端显示外部 IDE 入口；不提供 PC 多 Tab 栏或并排双栏 Diff；
  - 未经用户明确授权不执行 `git commit` / `git push`。

## Acceptance criteria / 验收标准

- **A01（移动端 5 页签与视口切换零回归）**：
  - 移动端（`<= 720px`）顶栏展示 `频道 | 成员 | 聊天室 | 流程 | 文件` 5 页签；`useRoomPanel` 支持 `"files"` 且视为移动专属页签，视口拉宽至 PC（`> 720px`）时自动归一化回 `"chat"`，PC 端三栏与左面板 `频道 | 文件` 切换零回归。
- **A02（单行工具条、搜索展开、目录钻取与变更清单）**：
  - `文件` Tab 顶部为单行工具条：左为工作区根选择（多根时可打开 `AppSheet` 切换单根/全部根），右依次为 `[搜索]`、`[目录/变更切换]`、`[刷新]` 图标按钮；
  - 点击 `[搜索]` 激活并向下展开跨根搜索框（带清空/关闭与同名根胶囊消歧），关闭后恢复单行；
  - 目录浏览采用单层文件夹钻取 + 可点击面包屑，变更视图按根扁平列出相对 `HEAD` 变更与 `+N/-M` 统计，支持下拉刷新。
- **A03（聊天消息路径直达且不切 Tab）**：
  - 移动端聊天消息启用相对文件路径识别（含 `:line` / `#L10-L20`）；点击后直接打开全屏只读查看器并定位目标根与行号，不切换当前 `聊天室` Tab，关闭返回后停留在原聊天上下文。
- **A04（全屏查看器、延迟加载只读 Monaco 源码与行内 Diff）**：
  - Markdown 默认复用 `WorkspaceMarkdownView` 预览（移动端表格横滑、文内图片点开 `ImageLightbox`、相对链接压入查看器返回栈，右上切换源码/预览）；
  - 源码浏览复用延迟加载只读 `WorkspaceMonacoEditor`，移动端生效 `domReadOnly: true`、`lineNumbersMinChars: 3`、关闭 `glyphMargin`/`folding`/`minimap`/`overviewRuler`、`contextmenu: false`，支持自动换行切换、复制与行号高亮；
  - Diff 浏览复用延迟加载只读 `WorkspaceDiffView`，移动端强制 `renderSideBySide: false` + `hideUnchangedRegions: { enabled: true }` + `domReadOnly: true`，支持上下处差异跳转、自动换行与查看源文件（已删除文件禁用）；
  - 图片复用 `/workspace/raw` + `ImageLightbox`；二进制与超限大文件展示守卫提示卡且无外部 IDE 入口。
- **A05（按需懒加载、Monaco 异步分包与 Android 返回键栈）**：
  - 移动端进入房间但未切入 `文件` 且未点击聊天路径时，不触发 `/workspace/roots` 或 `/workspace/git/changes` 请求；
  - 生产构建验证主入口 chunk 仍零静态引入 Monaco，Monaco 保持独立异步 chunk 与离线 worker；
  - Android 返回键（`useBackHandler`）按 `ImageLightbox` → 查看器内部链接栈 → 关闭查看器 → 多根抽屉 → 目录钻取上级 → 收起搜索框 逐层回退，不误退出页面。
- **A06（中英文 i18n 对称与质量门禁全绿）**：
  - `workspaceI18n.ts`、`zh-CN.ts`、`en.ts` 新增键名与插值参数 100% 对称；
  - `web/` `typecheck`、`lint`、`format`、`test`、`build` 与 `git diff --check` 全部通过，并产出独立验收报告 `docs/verification/20261227-mobile-workspace-viewer.md`。

## Workload and decomposition / 工作量与拆分

- 拆分 4 个清晰子任务（`T01` 与 `T02` 可写文件零重叠并行，合流 `T03` 集成，最后由独立 `验收审查` 执行 `T04`）：
  - `T01`（频道任务 `T2`，`前端浏览开发`）：Monaco/Diff/Markdown 移动端适配 + `MobileWorkspaceBrowser.vue` + 单测
  - `T02`（频道任务 `T3`，`前端查看器开发`）：`MobileWorkspaceViewer.vue` + `useRoomPanel` / `RoomConversationHeader` / `room-responsive.css` + 中英 `i18n` + 单测
  - `T03`（频道任务 `T4`，`前端查看器开发`，依赖 `T2`、`T3`）：`workspace/index.ts` + `RoomPage.vue` 集成（第 5 页签、按需懒加载、消息路径直达）+ 集成单测
  - `T04`（频道任务 `T5`，`验收审查`，依赖 `T4`）：独立 diff 审查、全量前端门禁与分包核验、验收报告

## Questions and decisions / 未决问题与决定

- **D01（方案 A，已确认，`seq:3`）**：顶栏扩展第 5 页签 `文件` + 聊天路径点击不切 Tab 直接弹出全屏查看器。
- **D02（渲染内核，已确认，`seq:3`、`seq:6`）**：代码与 Git Diff 均统一复用延迟加载的只读 Monaco（Diff 强制行内单列 + 折叠未改动代码段，零后端改动）。
- **D03（单行工具条，已确认，`seq:7`、`seq:9`）**：目录/变更切换与搜索均收拢为图标按钮，位于刷新按钮左侧（顺序：`[🔍 搜索]` `[📄± 目录/变更]` `[↻ 刷新]`），点击搜索展开输入框，默认态与变更态保持单行工具条。
- **D04（工作区与角色安排，已确认，`seq:11`、`seq:12`）**：在当前仓库工作目录推进，由 `产品` 统筹，拉起 `antigravity + gemini-helium`（`high`）实现，拉起 `antigravity + gemini-4-neon`（`xhigh`）独立验收。

## Risks and review / 风险与审查记录

- **风险与缓解**：
  1. **移动端 Monaco 误弹软键盘与窄屏拥挤**：强制 `domReadOnly: true`、`lineNumbersMinChars: 3`、关闭 `glyphMargin`/`minimap`/`overviewRuler`、`contextmenu: false`，并在顶栏提供自动换行开关。
  2. **多组件 `useBackHandler` 栈顺序冲突**：仅在各自激活态（`open` / `active`）注册回退处理器，确保后打开的浮层（`ImageLightbox` > `MobileWorkspaceViewer` > `AppSheet` > `MobileWorkspaceBrowser`）严格按 LIFO 顺序逐层回退。
  3. **移动端窄屏切 PC 宽屏状态残留**：`isMobileOnlyMainTab("files") === true`，拉宽至桌面态自动归一化回 `"chat"`，并关闭移动端全屏查看器。
- **授权来源**：频道 `0SNGFSHXW067N` `seq:3`、`seq:5`、`seq:7`、`seq:9`、`seq:11`、`seq:12`。
