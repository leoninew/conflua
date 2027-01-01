# Intent / 意图：ctxmenu-nav-projects-channels-members

最后修改时间: 2027-01-01 21:45:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **所属阶段**：[PC 端 / GUI 鼠标右键菜单分阶段实施蓝图](../design/20270101-pc-context-menu-roadmap.md) — **阶段一 / Flow 1.3**（前置依赖：Flow 1.1、Flow 1.2；可与 Flow 1.4 并行）。
- **痛点与目标**：
  - 顶栏项目 Tab（`RoomSwitcher`）与项目总览行（`RoomOverviewItem`）当前需要悬停点击极小 `...` 图标，且缺少「在外部 IDE 中打开」；
  - 左侧频道树（`ChannelBar`）的悬停 `...` 缺少「导出 Markdown」及本机「打开资源管理器 / 终端 / 外部 IDE」（这些动作目前隐藏在右侧详情面板内，Worktree 频道操作路径过长）；
  - 左侧成员与分组树（`MemberPanel`）的高频管理（查看活动终端、发消息、打断、恢复、切托管/外部模式、复制会话 ID）均依赖悬停小按钮；
  - 本任务以单一动作真源为上述 3 类核心导航实体全面补齐 PC 右键菜单。

## Scope / 范围

- **纳入本轮范围**：
  1. **动作真源抽离（复用 `...` 与右键）**：
     - 抽取项目动作纯函数（供 `RoomSwitcher`、`RoomOverviewItem` 共用）；
     - 抽取频道动作纯函数（供 `ChannelBar` 及右键共用，对齐 `MessageDetails` 频道详情的导出与本机打开目录/终端/外部 IDE 能力）；
     - 复用 `memberSidebarAction.ts`（`buildMemberRowActions`）并补齐「复制会话 ID」动作。
  2. **顶栏项目 Tab & 项目总览行右键**（`RoomSwitcher.vue`、`RoomOverviewItem.vue`）：
     - 动作：标为已读（有未读时）、编辑、折叠/展开 \|（本机桌面态且有路径）在资源管理器中打开、在终端中打开、**在外部 IDE 中打开** \| 删除（危险）；
     - 右键非当前项目仅高亮 `.is-context-target` 并操作该项目，**绝不自动切换当前项目**；
     - 拖拽排序（`VueDraggable`）与右键互不干扰。
  3. **左侧频道树右键**（`ChannelBar.vue`）：
     - 默认频道：查看详情、标为已读（有未读时）、导出 Markdown \|（本机桌面态）打开资源管理器 / 终端 / 外部 IDE \| 清空消息（危险）；
     - 自定义活跃频道：查看详情、标为已读、编辑、导出 Markdown \|（本机桌面态）打开资源管理器 / 终端 / 外部 IDE \| 归档（满足条件时）、清空消息、删除（危险）；
     - 已归档子频道：查看详情、编辑、导出 Markdown \|（本机桌面态）打开资源管理器 / 终端 / 外部 IDE \| 恢复、删除（危险）；
     - 静态占位节点（加载中/无已归档/加载更多）不弹业务菜单；右键非当前频道**不切换当前频道**；同步补充 `RoomPage.vue` 中 `ChannelBar` 的导出与打开目录/终端/IDE 事件透传。
  4. **左侧成员与分组树右键**（`MemberPanel.vue`）：
     - Agent 成员：查看详情、发消息、查看活动终端（可用时）、筛选消息 \| 中断 / 恢复 / 切换托管或外部模式 / 编辑 / 关闭会话 / **复制会话 ID**（有 `sessionId` 时） \| 移除（危险）；
     - 根分组「全部」与自定义分组：查看详情、发消息（仅自定义分组）、添加成员、批量关闭空闲会话、批量恢复离线成员 \| 编辑分组、删除分组（仅自定义分组，危险）；
     - 人类成员「用户」：查看详情、筛选消息；
     - 归档只读频道下自动隐藏写操作，保留只读查看/筛选/复制；右键不触发左键筛选切换。
  5. **i18n 与单元测试**：补齐中英双语新文案，覆盖项目/频道/成员/分组右键菜单项生成、只读态、本机 vs 远端显隐、不切当前上下文及移动端零触发单测。
- **明确不纳入范围**：
  - 不改动移动端（`<= 720px`）`MobileRoomPicker` 与抽屉点击交互；
  - 不改动只读工作区文件台（留待 Flow 1.4）与消息时间线（留待 Flow 2.1）。

## Acceptance criteria / 验收标准

- **A01（动作一致与补齐）**：项目、频道、成员、分组的右键菜单与对应 `...` 菜单共享动作构建逻辑；项目菜单补齐外部 IDE 打开，频道树菜单补齐导出 Markdown 与本机目录/终端/外部 IDE 打开，Agent 成员补齐复制会话 ID。
- **A02（不误切上下文）**：右键非当前项目、非当前频道或非当前选中成员/分组时，主工作区保持原选中态不变，仅高亮目标项并对该目标执行动作。
- **A03（本机与只读守卫）**：切换至远程主机、普通 PC Web 浏览器或缺失路径时自动隐藏本机资源管理器/终端/外部 IDE 项；归档频道与繁忙状态严格遵守既有禁用/隐藏规则。
- **A04（移动端零回归与门禁全绿）**：`<= 720px` / 触屏不劫持长按；`web` `typecheck`、`lint`、`format`、`test` 全绿，独立成提交。

## Workload and decomposition / 工作量与拆分

- 单一计划，聚焦 `RoomSwitcher`、`RoomOverviewItem`、`ChannelBar`、`MemberPanel` 及其在 `RoomPage` 中的频道事件接线，与 Flow 1.4（`domains/workspace/*`）核心文件基本隔离，完成后可独立验收提交。

## Questions and decisions / 未决问题与决定

- **D01（侧栏频道同步补齐工作区打开入口）**：右键与侧栏 `...` 均提供打开资源管理器/终端/外部 IDE 与导出 Markdown，减少 Worktree 频道操作跳转层级。

## Risks and review / 风险与审查记录

- **风险**：`RoomOverviewDialog` 内打开右键菜单时须确保右键菜单 `z-index` 高于 `AppDialog`（`z-index: 50`）且不触发弹窗外点关闭逻辑（与既有 `more-menu-governance` 的 Portal 层级约束一致）。
- **授权来源**：频道 `0SQ61NJM406A0` `seq:2`–`seq:3` 用户采纳并授权分阶段独立实施。
