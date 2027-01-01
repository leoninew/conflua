# Intent / 意图：ctxmenu-workspace-file-workbench

最后修改时间: 2027-01-01 21:45:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **所属阶段**：[PC 端 / GUI 鼠标右键菜单分阶段实施蓝图](../design/20270101-pc-context-menu-roadmap.md) — **阶段一 / Flow 1.4**（前置依赖：Flow 1.1、Flow 1.2；可与 Flow 1.3 并行）。
- **痛点与目标**：
  - 只读工作区文件工作台（`web/src/domains/workspace/`）是目前 PC 端最接近 IDE 的区域，但顶部标签栏、多根文件树、搜索结果、Git 变更列表与 Markdown 预览页均无上下文菜单：无法右键批量关标签页、复制路径、在资源管理器高亮定位文件、在子目录启终端或将文件路径一键引用到聊天框；
  - 本任务在严格坚守**只读边界**的前提下，为工作区文件台补齐完整、克制、与多 Agent 协作深度联动的右键菜单体系。

## Scope / 范围

- **纳入本轮范围**：
  1. **多根工作区 Store 能力补齐**（`web/src/domains/workspace/useWorkspaceMultiRoot.ts`）：
     - 新增 `closeOtherTabs(tabKey)`、`closeTabsToRight(tabKey)`、`closeAllTabs()`（正确中止被关标签页的进行中请求并更新 `activeTabKey`）；
     - 新增 `collapseRootSubdirs(rootId)` 与单目录刷新辅助，支撑文件树右键动作。
  2. **顶部文件 / 预览 / Diff 标签栏右键**（`WorkspaceEditorStage.vue`）：
     - 关闭、关闭其他标签页、关闭右侧标签页（右侧无标签时禁用）、关闭全部标签页；
     - 分隔线：刷新内容、查看源码 / 打开预览（Markdown/SVG）、查看源文件（Diff Tab 且目标文件存在时）；
     - 分隔线：复制相对路径、引用路径到聊天框（活跃非归档频道可用）；
     - 分隔线（仅本机桌面态）：在外部 IDE 中打开、在资源管理器中显示（文件 Reveal，复用 Flow 1.2）；
     - 右键非当前 Tab 不强制切换该 Tab。
  3. **多根文件树与跨根搜索结果右键**（`WorkspaceFileTree.vue`、`WorkspaceTreeBranch.vue`、`WorkspaceMultiRootSidebar.vue`）：
     - **根目录节点**：刷新此根目录、折叠下级目录、复制目录路径 \|（本机桌面态）在外部 IDE 中打开、在资源管理器中打开、在终端中打开；
     - **子目录节点**：刷新此目录、复制相对路径 \|（本机桌面态）在资源管理器中打开、在终端中打开（复用 Flow 1.2 `rootId + relativePath`）；
     - **文件节点与搜索结果项**：打开（Markdown/SVG 提供「打开预览」与「查看源码」）、查看变更 Diff（当该文件在 Git 变更中存在时） \| 复制相对路径、复制文件名、**引用路径到聊天框** \|（本机桌面态）在外部 IDE 中打开、在资源管理器中显示（文件 Reveal）。
  4. **Git 变更列表右键**（`WorkspaceChangesList.vue`）：
     - 变更文件行：查看 Diff、查看源文件（文件未被删除时） \| 复制相对路径、**引用路径到聊天框** \|（本机桌面态）在外部 IDE 中打开、在资源管理器中显示；
     - 变更根分组头：刷新变更 \|（本机桌面态）在外部 IDE 中打开、在资源管理器中打开、在终端中打开。
  5. **Markdown 预览页右键**（`WorkspaceMarkdownView.vue`）：
     - 有非空文本选区：优先「复制选中内容」；
     - 命中代码块：复制代码；
     - 命中图片：预览大图 / 复制图片地址；
     - 空白区：查看源码、刷新 \|（本机桌面态）在外部 IDE 中打开。
  6. **「引用路径到聊天框」协作闭环**（`RoomPage.vue`、`RoomComposer.vue`）：
     - 触发后自动将左面板切回 `频道` 视图、切至 `chat` 主页签，将文件路径插入当前频道输入框光标处并聚焦（归档只读频道下该菜单项禁用或隐藏）。
  7. **i18n 与单元测试**：补齐中英双语工作区右键文案与完整单测（Tab 批量关闭、树/搜索/变更/Markdown 菜单构建、只读边界与「引用路径到聊天框」联动）。
- **明确不纳入范围**：
  - **严格只读**：不提供任何文件新建、重命名、删除、编辑保存或 Git 暂存/提交/回滚菜单项；
  - 不替换 Monaco 源码/Diff 编辑器的内置右键菜单（Monaco 定制快捷动作留待 Flow 3.1）；
  - 不改动移动端（`MobileWorkspaceBrowser` / `MobileWorkspaceViewer`）。

## Acceptance criteria / 验收标准

- **A01（标签栏完整管理）**：右键任意标签页可执行关闭、关闭其他、关闭右侧、关闭全部、刷新、切换预览/源码、复制相对路径及本机外部 IDE / 资源管理器显示；右键非当前标签不强切激活态。
- **A02（多根树、搜索与变更全覆盖）**：根目录、子目录、文件、搜索结果、Git 变更项右键菜单项准确响应 Git 变更态、删除文件态与本机/远端目标态（切至远端主机或纯浏览器时自动隐藏本机外部工具项）。
- **A03（引用路径到聊天框闭环）**：在活跃频道点击「引用路径到聊天框」自动切回聊天视图并将路径写入输入框且聚焦；归档只读频道妥善禁用。
- **A04（只读红线与门禁全绿）**：零文件写盘/Git 写操作；`web` `typecheck`、`lint`、`format`、`test` 及 `pnpm run build` 全绿，独立成提交。

## Workload and decomposition / 工作量与拆分

- 单一计划，核心范围集中于 `web/src/domains/workspace/` 及 `RoomPage.vue` 少量事件接线，可与 Flow 1.3 并行推进、独立验收与提交。

## Questions and decisions / 未决问题与决定

- **D01（严格保留只读定位）**：延续 `20261225-workspace-file-workbench` 既定红线，所有实际修改诉求通过右键「在外部 IDE 中打开」承接。
- **D02（路径引用格式）**：插入聊天输入框的相对路径采用规范化正斜杠路径（如 `` `src/main.rs` `` 或含空格时反引号包裹），确保现有消息路径直达正则可双向识别点击回跳。

## Risks and review / 风险与审查记录

- **风险**：当 `WorkspaceEditorStage` 处于 Diff Tab 且文件已在工作区被删除（`modifiedExists === false`）时，「查看源文件」与「在资源管理器中显示」应自动禁用或回退打开目录，避免误报文件不存在错误。
- **授权来源**：频道 `0SQ61NJM406A0` `seq:2`–`seq:3` 用户采纳并授权分阶段独立实施。
