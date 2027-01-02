# Intent / 意图：unified-inline-activity-and-direct-chat

最后修改时间: 2027-01-02 21:22:00

## Review status / 审查状态

Accepted

## Background and motivation / 背景与动机

在 Conflua 当前实现中（来源频道 `0SQDGGP10048Q` `seq: 91, 92, 95` 及拆出频道 `0SQG0QYHR05AB` `seq: 12, 14, 17, 21`）：

1. **系统直聊频道（`roomKind: "direct"`，「对话 / Chats」及全局管家抽屉）存在三处体验割裂与一处致命缺陷**：
   - 生成中走底部 `DirectStreamingRow`（原带左侧 `2px` 主色竖线），一旦生成完成落库即被销毁替换为普通 `MessageRow`，既造成视觉跳变，也使思考与工具执行步骤瞬间消失；
   - 直聊本质是 1v1 单会话沉浸式对话，却同时暴露了「查看活动」右侧 `880px` `MemberActivityDrawer` 抽屉与顶栏右上角 `info`（`MessageDetails`）侧栏；
   - **r2 实机暴露缺陷**：① 服务重启后内存 `epoch` 归零且 ACP/Claude 的 `turn_counter` 重置为 `acp-turn-1` / `claude-turn-1`，导致前端 `hasPersistedTurnMatch` 误命中历史旧消息而静默丢弃整轮 `direct_stream_started`/`direct_stream_step`/`direct_stream_delta`，后端 `pub_id = "direct-turn-0-acp-turn-1"` 撞库吞掉落库回复；② 流式思考期间步骤默认折叠且首字前无「正在思考…」提示，界面呈空白卡片。
2. **常规多成员项目频道（`roomKind: "project"`）过程展示的克制与排版**：
   - Agent 通过 `message_publish` 投递结果后需要附带该轮执行步骤摘要，同时保留右侧 `MemberActivityDrawer` 供多成员并发盯盘与 Raw 日志深潜；
   - **r2 实机体验收敛（用户 `#14` / `#21` 拍板）**：
     - 取消原 r1 在时间线末尾挂载的 `ChannelBusyActivityBar`（`member.activity` 为静态中文提示、归属错乱且与成员侧状态重复，已由 `T6` 彻底移除）；
     - 落库消息卡片中**删除正文上方全宽的步骤横幅（原红框区域 `[icon] 最新工具标题`）**，将「步骤计数/耗时（可展开步骤列表）」与「查看活动」统一移至消息卡片**右下角**，与「展开/折叠消息（`Show more` / `Show less`）」共同组织在**非浮动（正常文档流）**的底部操作栏中，彻底消除 `position: absolute` 浮动遮挡。

## Goals and scope / 目标与范围

- **G01（统一过程步骤持久化与全局唯一直聊 Turn 标识，零 Schema 迁移）**：
  - 利用 `messages.meta_json`（`DirectMessageMeta`）无损扩展 `durationMs` 与有界 `steps` 摘要数组（单消息最多 40 步、单步 `detail` 最多 2048 UTF-8 字节），直聊落库与常规频道 Agent `message_publish` 均自动保存步骤快照；
  - **r2 新增**：为每轮直聊分配跨进程重启全局唯一的 TSID `direct_turn_id`（与内部运行时匹配 `bound_turn_id` 解耦），贯通 `POST /direct/message` `activeTurn.turnId`、全部 `direct_stream_*` 事件、落库 `directMeta.turnId` 与 `publication_id`，彻底消灭服务重启后 `acp-turn-1` / `claude-turn-1` 撞车丢流与吞回复 Bug。
- **G02（系统直聊频道活动与对话彻底合一，零右侧抽屉 + 实时思考可见）**：
  - 消除 `DirectStreamingRow` 左侧异形蓝竖线，彻底移除直聊下「查看活动」按钮、成员菜单/右键菜单「活动」入口、顶栏右上角 `info` 详情侧栏开关与右侧 `RoomWorkbench` 详情面板，切入直聊自动关闭 `MemberActivityDrawer`；
  - **r2 新增**：系统直聊生成中（`DirectStreamingRow`）在首字/首步到达前展示温和「正在思考…」状态，收到思考或工具步骤且正式正文尚未开始输出时默认自动展开实时思考/步骤预览区，待正文开始输出后自动收起为单行步骤条（始终尊重用户手动展开/折叠操作）。
- **G03（落库消息卡片右下角非浮动底部栏重构，常规频道清爽克制）**：
  - 移除 `ChannelBusyActivityBar`（`T6` 已完成）；
  - **r2 新增**：落库 `MessageRow` 删除正文上方全宽步骤横幅与红框内最新工具名；在 `.message-content-shell` 下方新增正常文档流的 `.message-footer`，统一将「`N 个步骤 · Xs` 展开触发器」、常规频道托管 Agent 专属的「查看活动」按钮与「展开/折叠消息（移除 `position: absolute` 浮动定位）」合理排布于右下角；点击步骤触发器后在底部栏正下方正常文档流展开步骤详情列表。

### 非目标与红线（Out of Scope & Red Lines）

- **严禁停止或覆盖当前宿主运行中的 `D:\SourceCodes\mywork\conflua\dist\conflua\*` 进程（`conflua.exe` 与 `conflua-cli.exe`）**，不得在开发验收过程中执行 `make desktop-build restart=1` 或 `make install`。
- **并发工作区隔离**：不得触碰或格式化同仓其他频道未提交的 `web/src/components/AppMenu.vue` 与 `web/src/styles/overlays.css`。
- 不新增 SQL 表或列，不破坏历史无 `steps` 消息的读取与展示。

## Acceptance criteria / 验收标准

- **A01（Rust 后端步骤摘要持久化与快照）**：`DirectMessageMeta` 有界 `steps`（40 步 / 2048 字节）与 `durationMs` 落盘，常规频道 `message_publish` 自动快照前置步骤（剔除 `message_publish` 自身）。
- **A02（系统直聊单栏合一、零右抽屉与实时思考预览）**：`directMode` 零右侧双抽屉；`DirectStreamingRow` 首字前显示双语「正在思考…」，思考/工具阶段默认展开预览、正文开始输出自动收起且尊重手动切换。
- **A03（落库消息右下角非浮动底部栏与移除忙碌条）**：常规频道已零 `ChannelBusyActivityBar` 残留；落库 `MessageRow` 正文上方不再渲染步骤横幅及红框工具标题；步骤计数/耗时触发器、常规频道「查看活动」与非浮动（无 `position: absolute`）的「展开/折叠消息」按钮整齐组织在卡片右下角 `.message-footer-bar`，点击步骤触发器在底部栏下方正常文档流展开 `direct-steps-list`（`directMode` 仍绝不渲染 `message-steps-open-activity`）。
- **A04（双语、代码规范与全仓质量门禁）**：`zh-CN` / `en` 文案完备；遵循 `CONTRIBUTING.md`（Vue SFC 顺序 `<template>` → `<script setup>` → `<style>`，控制流必带 `{}`，正向单测）；Rust/Web 门禁与单测及 `git diff --check` 全绿且不误伤他频道未提交文件。
- **A05（直聊全局唯一 `turnId` / `publicationId` 抗重启防撞车）**：`DirectStreamCoordinator::start_turn` 为每轮分配唯一 TSID 作为对外 `turnId` 与 `publication_id`（`direct-turn-{tsid}`），同时保留内部 `bound_turn_id` 精确匹配运行时事件；模拟服务重启（两个独立 `DirectStreamCoordinator` 共享同一 `Storage`，运行时连续两次发出 `acp-turn-1`）时，两轮均正常推送完整 `direct_stream_*` 事件并分别落库为两条独立消息，互不碰撞、不丢步、不吞回复。
