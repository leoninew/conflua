# Intent / 意图：unified-inline-activity-and-direct-chat

最后修改时间: 2027-01-02 21:58:00

## Review status / 审查状态

Accepted

## Background and motivation / 背景与动机

在 Conflua 协作工作台中（来源频道 `0SQDGGP10048Q` `seq: 91, 92, 95` 及拆出频道 `0SQG0QYHR05AB` `seq: 12, 14, 17, 21, 30, 32, 33`）：

1. **统一聊天气泡的“思考过程”交互入口（用户 `#30` / `#32` 终态定案）**：
   - 在任意带执行步骤/思考记录的大模型消息气泡中，统一在**气泡左上角、大模型名称（及直聊模型名）的右侧**放置紧凑的 **「思考步数耗时信息」** 芯片（例如 `已执行 3 个步骤 · 12.4s` / 流式态 `正在思考…` 或 `已执行 N 个步骤 · Xs`），让两类项目共享完全一致的阅读结构与交互心智。
2. **按系统项目 vs 非系统项目区分点击后的活动展示位置**：
   - **非系统项目（常规多成员项目频道，`!directMode`）**：
     - 气泡内**不展开**大段步骤详情（避免数十步工具细节刷屏淹没多成员协作流），也不在右下角重复放步骤/查看活动按钮；
     - 点击左上角「思考步数耗时」入口后，与成员右键「查看活动」交互及 UI **完全一致**，直接打开右侧 **`MemberActivityDrawer`** 展示该成员的大模型活动；
     - 气泡右下角 `.message-footer` 仅保留非浮动（正常文档流）的「展开/收起消息（`Show more` / `Show less`）」按钮。
   - **系统项目（`direct` 1v1 直聊 / 全局管家抽屉，`directMode`）**：
     - 彻底移除右侧活动抽屉与右侧详情分栏，保持纯净单栏对话；
     - 点击左上角「思考步数耗时」入口后，**直接将原右侧抽屉的大模型活动 UI 组件（`ActivityReasoningRow` / `ActivityStepRow` / `ActivityPlanCard`）内联展示在气泡里**（位于气泡头部与正文之间，形成清晰的 `LLM + 步数耗时 → 活动面板（可展开）→ 正文输出` 三段结构）；流式生成期间在思考/调工具阶段自动展开实时展示，正式正文开始输出后自动收起（始终尊重用户手动展开/折叠）。

## Goals and scope / 目标与范围

- **G01（后端步骤持久化与全局唯一直聊 `turnId` / `publicationId`，已完成于 `4674b7a6` & `ef7cbdd9`）**：
  - `DirectMessageMeta` 扩展有界 `steps`（40 步 / 2048 UTF-8 字节）与 `durationMs`，直聊落库与常规频道 Agent `message_publish` 均自动保存步骤快照；
  - `DirectStreamCoordinator::start_turn` 为每轮签发全局唯一 TSID 作为 `direct_turn_id` 与 `publication_id`（`direct-turn-{tsid}`），根治服务重启后 `acp-turn-1` / `claude-turn-1` 撞车丢流与吞回复。
- **G02（r3 终态：气泡左上角「思考步数耗时」入口统一）**：
  - 在 `MessageRow.vue` 与 `DirectStreamingRow.vue` 的气泡左上角 `.message-heading-main` 大模型名称右侧统一渲染「思考步数耗时信息」芯片（流式态支持首字前「正在思考…」及运行中实时步数与实时经过秒数 `Xs`）；
  - 移除旧手写 `MessageStepsPill.vue` 及其在消息底部的挂载，`.message-footer` 仅在长消息需要折叠/展开时渲染非浮动 `.message-collapse-toggle`。
- **G03（r3 终态：点击后双场景分流 — 非系统项目开右抽屉 / 系统项目气泡内复用原活动抽屉组件）**：
  - **非系统项目（`!directMode`）**：点击左上角芯片直接触发 `openActivity` 打开右侧 `MemberActivityDrawer`（同步将 `.message-activity-chip` 加入 `MemberActivityDrawer.vue` 的 `OUTSIDE_DISMISS_IGNORE_SELECTOR`，确保抽屉已开时点另一气泡芯片直接切换而不闪关）；外部非托管成员不可打开抽屉时退化为静态只读徽章。
  - **系统项目（`directMode`，含落库 `MessageRow` 与流式 `DirectStreamingRow`）**：新增 `InlineActivityPanel.vue` + `directStepsToActivityItems.ts`，直接将 `DirectStepSummary[]` 映射为 `ActivityItem[]` 并复用原右侧抽屉的 `ActivityReasoningRow`、`ActivityStepRow`、`ActivityPlanCard` 与 `member-activity.css` 样式内联展示在气泡内；零右侧双抽屉。

### 非目标与红线（Out of Scope & Red Lines）

- **严禁停止或覆盖当前宿主运行中的 `D:\SourceCodes\mywork\conflua\dist\conflua\*` 进程**（切勿执行 `make desktop-build restart=1` / `make install`）。
- **并发工作区零重叠红线**：当前工作区存在其他频道未提交的 `RoomPage.vue`、`zh-CN.ts`、`en.ts`、`AppMenu.vue`、`overlays.css`、`ChannelBar.vue` 等 19 个文件——**本轮 r3 复用已有双语键，严禁触碰、格式化或暂存上述任何非本任务文件**。
- 不改动 `crates/**` 后端代码与数据库 Schema。

## Acceptance criteria / 验收标准

- **A01（Rust 后端步骤快照与全局唯一直聊 `turnId`/`publicationId`）**：已由 `4674b7a6` 与 `ef7cbdd9` 验收落地，保持零改动零回归。
- **A02（气泡左上角大模型名称右侧展示「思考步数耗时信息」）**：落库 `MessageRow` 与流式 `DirectStreamingRow` 均在 `.message-heading-main` 大模型名称右侧展示紧凑的「思考步数耗时」芯片（无顶部全宽横幅，也不在 `.message-footer` 底部重复放步骤/查看活动按钮）；流式态首字前展示「正在思考…」，有步骤时展示实时步数与耗时。
- **A03（非系统项目点击打开右侧 `MemberActivityDrawer`）**：`!directMode` 下点击左上角芯片直接触发 `openActivity` 打开右侧活动抽屉（与成员右键「查看活动」一致），气泡内绝不渲染内联活动面板；`MemberActivityDrawer` 外部点击豁免 `.message-activity-chip`；长消息 `.message-footer` 仅保留非浮动 `.message-collapse-toggle`。
- **A04（系统项目点击在气泡内直接复用原右侧抽屉大模型活动 UI）**：`directMode` 下零右侧双抽屉；点击左上角芯片后在气泡头部与正文之间直接展开 `InlineActivityPanel`，内部真实复用原右侧抽屉的 `ActivityReasoningRow`（Markdown 思考）、`ActivityStepRow`（命令/MCP 徽章/耗时/输出复制）与 `ActivityPlanCard`（计划进度）；流式态有步骤无正文时默认自动展开、正文开始后自动收起并尊重手动切换；原手写 `MessageStepsPill.vue` 已彻底删除。
- **A05（代码规范、边界隔离与前端全量门禁）**：遵循 `CONTRIBUTING.md`（Vue SFC 顺序 `<template>` → `<script setup>` → `<style>`、单行控制流必带 `{}`、正向业务单测）；`web/` 下 `typecheck`、`lint`、`format`、`test`、`build` 及本任务文件 `git diff --check` 全绿；同仓其他频道的 19 个未提交文件零改动。
