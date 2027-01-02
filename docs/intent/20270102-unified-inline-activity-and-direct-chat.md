# Intent / 意图：unified-inline-activity-and-direct-chat

最后修改时间: 2027-01-02 20:18:00

## Review status / 审查状态

Accepted

## Background and motivation / 背景与动机

在 Conflua 当前实现中（来源频道 `0SQDGGP10048Q` `seq: 91, 92, 95`）：

1. **系统直聊频道（`roomKind: "direct"`，「对话 / Chats」及全局管家抽屉）存在三处体验割裂**：
   - 生成中走底部 `DirectStreamingRow`（带左侧 `2px` 主色竖线与内联 `direct-steps-box`），一旦生成完成落库即被销毁替换为普通 `MessageRow`，既造成视觉跳变，也使刚才内联看到的思考与工具执行步骤瞬间消失；
   - 直聊本质是 1v1 单会话沉浸式对话，却同时暴露了「查看活动」右侧 `880px` `MemberActivityDrawer` 抽屉与顶栏右上角 `info`（`MessageDetails`）侧栏，视线左右横跳且信息重复。
2. **常规多成员项目频道（`roomKind: "project"`）若完全没有内联过程也会与直聊形成心智分裂**：
   - 多 Agent 并发工作时主时间线看不到当前谁在执行什么步骤，且 Agent 通过 `message_publish` 投递结果后，消息卡片本身不附带该轮执行步骤摘要，必须打开右侧抽屉才能回溯它改了哪些文件或跑了什么命令。

用户已在 `#95` 拍板采用 **方案 B（统一「内联执行过程胶囊」设计语言 + 按单会话/多成员分级信息密度）**，并在主责授权范围内一并完成系统频道右侧抽屉彻底收口与历史消息步骤持久化。

## Goals and scope / 目标与范围

- **G01（统一过程步骤持久化，零 Schema 迁移）**：利用 `messages.meta_json`（`DirectMessageMeta`）无损扩展 `durationMs` 与有界 `steps` 摘要数组：
  - 系统直聊每轮结束落库时，自动持久化该轮 `steps` 与 `durationMs`，刷新页面或重启后内联步骤胶囊依然可原地展开；
  - 常规项目频道中当 Agent 成员调用 `message_publish` 发消息且 `TerminalHub` 存在当前/最近轮次活动时，自动快照该轮有界步骤摘要（排除本次 `message_publish` 自身）随消息 `directMeta` 落盘。
- **G02（系统直聊频道活动与对话彻底合一，零右侧抽屉）**：
  - 消除 `DirectStreamingRow` 左侧异形蓝竖线，使流式态与落库 `MessageRow` 共用完全一致的消息卡片视觉；
  - 抽离通用内联过程胶囊组件 `MessageStepsPill.vue`，同时复用于流式生成态与落库历史消息态（跑完自动收起为单行摘要胶囊 `已执行 N 个步骤 · Xs`，点击原地展开思考/命令/文件变更/MCP/计划步骤详情）；
  - 系统直聊模式（`directMode` / `isDirectCurrentRoom`）彻底移除「查看活动」按钮、成员菜单/右键菜单中的「活动」入口，以及顶栏右上角 `info` 详情侧栏开关与右侧 `RoomWorkbench` 详情面板；切换到内置直聊项目时自动收起已打开的 `MemberActivityDrawer`。
- **G03（常规项目频道弥合分裂：同款内联胶囊 + 底部忙碌脉搏条 + 保留右抽屉深潜）**：
  - 常规频道中带有 `directMeta.steps` 的 Agent 消息同样渲染默认折叠的同款 `MessageStepsPill`（并在非直聊且会话可打开活动时提供轻量「查看完整活动」入口跳转 `MemberActivityDrawer`）；
  - 常规频道时间线底部（`#after-messages`）在存在 `presence === "busy"` 的 Agent 成员时，展示紧凑的实时忙碌活动脉搏条 `ChannelBusyActivityBar.vue`（点击忙碌成员可打开右侧 `MemberActivityDrawer` 深潜多轮或 Raw 原始日志）。

### 非目标与红线（Out of Scope & Red Lines）

- **严禁停止或覆盖当前宿主运行中的 `D:\SourceCodes\mywork\conflua\dist\conflua\*` 进程（`conflua.exe` 与 `conflua-cli.exe`）**，不得在开发验收过程中执行 `make desktop-build restart=1` 或 `make install`。
- 不新增 SQL 表或列（完全通过既有 `messages.meta_json` 向后兼容扩展），不破坏历史无 `steps` 消息的读取与展示。
- 常规项目频道保留完整的右侧 `MemberActivityDrawer`（含 `Activity / Raw` 视图）与 `TaskDetails / MessageDetails` 面板，不把未发 `message_publish` 的后台多并发轮次强塞进聊天历史列表。

## Acceptance criteria / 验收标准

- **A01（Rust 后端步骤摘要持久化与快照）**：`DirectMessageMeta` 向后兼容扩展有界 `steps`（单消息最多 40 步、单步 `detail` 最多 2048 UTF-8 字节）与 `durationMs`；直聊 `finalize_and_persist_turn` 落库消息包含完整 `steps` 与 `durationMs`；常规频道 Agent 调用 `message_publish` 时自动从 `TerminalHub` 提取当前/最近轮次步骤摘要（剔除 `message_publish` 自身步骤）写入 `directMeta`；`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked` 全绿。
- **A02（系统直聊沉浸式合一 UI 与零右抽屉）**：`DirectStreamingRow` 移除左侧 `2px` 竖线并与 `MessageRow` 视觉对齐；直聊流式态与落库消息均内联渲染可展开/折叠的 `MessageStepsPill`；`directMode` 下完全不渲染 `direct-open-activity`、成员菜单/右键菜单「活动」项、顶栏 `details-toggle`（`info`）按钮及右侧详情分栏，切入直聊项目自动关闭 `MemberActivityDrawer`。
- **A03（常规项目频道同款内联胶囊与忙碌脉搏条）**：常规频道中携带 `directMeta.steps` 的 Agent 消息默认渲染单行折叠的 `MessageStepsPill`（可原地展开步骤并支持按需跳转 `MemberActivityDrawer`）；常规频道存在 `busy` Agent 成员时在时间线底部展示 `ChannelBusyActivityBar`（显示成员名与实时活动摘要，点击打开对应成员 `MemberActivityDrawer`）；常规频道原有的成员管理、任务面板、右侧详情栏与活动抽屉零回归。
- **A04（双语、代码规范与全仓质量门禁）**：`zh-CN` / `en` 文案完备；遵循 `CONTRIBUTING.md`（Vue SFC 顺序 `<template>` → `<script setup>` → `<style>`，单行控制流必带 `{}`，新增测试覆盖正向业务场景）；`make check`、`make test`、`pnpm --dir web run build`、`git diff --check` 全部零错误零警告通过。
