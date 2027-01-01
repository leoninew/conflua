# Verification / 验证：direct-chat-workspace-ui

最后修改时间: 2027-01-02 02:24:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **审查基线与对象**：`develop @ bde0a92f`，对照 [意图文档](../intent/20270102-direct-chat-workspace-ui.md)（`A01`–`A07`、`D01`–`D03`）与 [总计划](../plan/20270102-direct-chat-workspace-ui.md)（Rev 1）对 `T01`–`T03` 全部 28 个修改文件与 13 个新增文件（`web/src/domains/direct/**` 4 份、`directChatApi.ts`、`directChat.ts` 及 7 份 Vitest 单测）完成两轮独立 diff 审查与 Web/全仓质量门禁实测。
- **首轮打回与复验闭环**：
  1. **首轮发现并打回的 5 项实质缺陷**：
     - **#1（A04 WS+SSE 双流与 `delta` 守卫）**：`DirectChatStage` 挂载在 `RoomPage` 时既收 WS 又开独立 SSE 且重复 `loadState`，而 `directChat.ts` `direct_stream_delta` 缺少单调长度保护（双流乱序会导致正文回退闪烁），`useRoomEventStream.ts` 传入 `start()` 捕获的静态 `current.messages`。
     - **#2（A02/A04/A05 核心回归）**：直聊分支直接替换 `MessageTimeline` / `RoomComposer` 导致 `timeline.value` / `composer.value` 恒空，造成未读红点永不清零（`activity.presented`）、搜索跳转/高亮与历史翻页失效、Markdown 代码复制/图片灯箱/文件链接缺失、归档横幅（含恢复入口）丢失、文件树引用路径与快捷键无响应，且 `MessageRow.vue` 的 `directMode` 未接入。
     - **#3（A03 `/skill` 懒加载）**：`DirectChatStage` 未监听 `ComposerAutocompletePopup` 的 `ensureCapabilities` / `refreshCapabilities`，输入 `/` 始终无技能。
     - **#4（A03/A04/A06 错误反馈与状态一致性）**：发送/切模型/中断静默吞错、切模型失败未回滚 `selection`、未传 `publicationId`、跨 runtime 切换且 `state.model == null` 时错配旧模型 ID。
     - **#5（A03/A06 样式与复用契约）**：复用了仅定义在 `RoomComposer.vue` `<style scoped>` 的 `.composer-actions`/`.composer-upload-button`/`.composer-voice-button`/`.capability-input`，且 `DirectChatStage` 未自包含引入共享样式，影响工具栏排版、移动端 `44px` 触控热区及意图 4 跨路由复用。
  2. **定向修复复验（5 项全部闭环）**：
     - **修复 #1**：[web/src/stores/directChat.ts](../../web/src/stores/directChat.ts) 对 `direct_stream_delta` 增加同 `turnId` 累积正文单调长度守卫（拒绝更短旧帧）及 delta-only 去重键（完结/清空/重置时清理）；[DirectChatStage.vue](../../web/src/domains/direct/DirectChatStage.vue) 支持 `externalStream`（`RoomPage.vue` 传 `external-stream` 复用 WS 通道、独立抽屉默认自订阅 SSE）；[useRoomEventStream.ts](../../web/src/domains/room/useRoomEventStream.ts) 实时读取 `roomsStore.snapshots[scope]?.messages`。
     - **修复 #2**：[MessageTimeline.vue](../../web/src/domains/room/MessageTimeline.vue) 透传 `directMode` 至 `MessageRow`（并入 `v-memo`）及 `#empty` / `#after-messages` 插槽；[DirectChatStage.vue](../../web/src/domains/direct/DirectChatStage.vue) 复用 `MessageTimeline` 并在 `#after-messages` 挂载 `DirectStreamingRow`，完整暴露 `TimelineHandle` 与 `ComposerFocusInstance`；[RoomPage.vue](../../web/src/domains/room/RoomPage.vue) 通过 `activeTimeline` / `activeComposer` 接线 `search` / `dataSync` / `interactions`（恢复 `activity.presented` 未读清零、搜索跳转高亮、翻页、Markdown 交互、文件引用与快捷键），并将归档横幅移出 `v-else` 覆盖直聊归档频道。
     - **修复 #3**：[DirectChatStage.vue](../../web/src/domains/direct/DirectChatStage.vue) 绑定 `@ensure-capabilities` / `@refresh-capabilities`，宿主托管时透传至 `RoomPage`（按当前直聊所选 `runtime` 过滤），独立复用时按 `(roomId, channelId, [selection.runtime])` 调用 `fetchRoomSkills` 懒加载并在切换 `runtime` 后自动刷新。
     - **修复 #4**：[DirectChatStage.vue](../../web/src/domains/direct/DirectChatStage.vue) 全链路通过 `describeApiError` + `toasts.error` 呈现失败反馈；`handleSelectionChange` 借 `lastCommittedSelection` 在 `PATCH` 失败时精确回滚；`draftPublicationId` 同一失败草稿重试复用、编辑或成功后轮换；`syncSelectionFromState` 跨 runtime 且 `state.model == null` 清空旧模型；`RoomPage.vue` 同步合入 `handleDirectMessageSent` / `handleDirectSelectionChanged` 返回消息。
     - **修复 #5**：[room-composer.css](../../web/src/domains/room/room-composer.css) 上提 `.composer-actions` / `.composer-upload-button` / `.composer-voice-button` / `.capability-input` 并从 `RoomComposer.vue` 移除重复 scoped 规则；`DirectChatStage.vue` 显式引入 `room-composer.css` 与 `room-conversation.css` 实现跨路由自包含；[DirectModelPicker.vue](../../web/src/domains/direct/DirectModelPicker.vue) 声明 `.direct-model-popover` 显式字号及高权重移动端 `min-height: 44px` 规则。
- **各子任务集成与范围边界核对**：
  - **T01**（[T01 任务文档](../task/20270102-direct-chat-workspace-ui/T01-direct-chat-api-store-and-landing.md)）：`directChatApi.ts` 白名单序列化（绝不传 `images`）与 Gate/Peer 远端 SSE 代理头、`directChat.ts` 流式去重与 `resetInstanceStores` 清理、`roomSelection.ts` + `useRoomDataSync.ts` 冷启动直达内置直聊项目默认频道均核验通过。
  - **T02**（[T02 任务文档](../task/20270102-direct-chat-workspace-ui/T02-reusable-direct-chat-stage-and-picker.md)）：`DirectChatStage.vue`、`DirectModelPicker.vue`、`DirectStreamingRow.vue`、`directModelSelection.ts` 零 `RoomPage` 局部状态耦合，支持 `compact`、`contextRef`、`#header-extra` / `#before-composer` 与独立消息/SSE/技能自管理，已可直接被意图 4 `GlobalAssistantDrawer` 复用。
  - **T03**（[T03 任务文档](../task/20270102-direct-chat-workspace-ui/T03-direct-room-ui-trim-i18n-and-tests.md)）：`RoomPage.vue`、`RoomConversationHeader.vue`、`MessageDetails.vue`、`MessageRow.vue`、`ChannelBar.vue`、`useRoomWorkbenchShortcuts.ts` 三端按 `roomKind === "direct"` 精准裁剪，`zh-CN.ts` / `en.ts` 双语键对齐。
  - **隔离红线**：已核实 `git status --porcelain -- crates/ src/ web/pnpm-lock.yaml` 为空（零 Rust / Python `src/` / 锁文件改动）；未提前混入意图 4 顶栏管家图标或抽屉；本验证阶段未执行 `git commit` 或 `git push`。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | [roomSelection.ts](../../web/src/domains/room/roomSelection.ts) 与 [useRoomDataSync.ts](../../web/src/domains/room/useRoomDataSync.ts) 在无普通项目或无有效 `preferredRoomId` 时自动落入内置 `roomKind === "direct"` 默认频道（仅加载异常保留重试态）；[DirectChatStage.vue](../../web/src/domains/direct/DirectChatStage.vue) 与 [DirectModelPicker.vue](../../web/src/domains/direct/DirectModelPicker.vue) 默认预选首个可用运行时默认模型，全机无可用 CLI 时展示清晰「前往设置 → Agents」引导并跳转 `{ name: "preferences", hash: "#settings-agents" }`；`roomSelection.test.ts` 与 `DirectModelPicker.test.ts` 全绿。 |
| A02 | 通过 | [RoomPage.vue](../../web/src/domains/room/RoomPage.vue)、[RoomConversationHeader.vue](../../web/src/domains/room/RoomConversationHeader.vue)、[MessageDetails.vue](../../web/src/domains/room/MessageDetails.vue)、[useRoomWorkbenchShortcuts.ts](../../web/src/domains/room/useRoomWorkbenchShortcuts.ts) 与 [ChannelBar.vue](../../web/src/domains/channel/ChannelBar.vue) 在 `isDirectCurrentRoom` 下于桌面/紧凑/移动三端完整隐藏 `MemberPanel`、移动端成员 Tab、任务 Tab 与切任务快捷键、右侧投递队列 Tab 及 `@成员` 勾选区；保留对话列表（含当前 Agent 图标与新建对话）、文件树（`~/.conflua/chats/` 及路径引用）、搜索高亮跳转、历史翻页、导出、归档横幅与详情；`directRoomUiTrim.test.ts` 全绿。 |
| A03 | 通过 | [DirectModelPicker.vue](../../web/src/domains/direct/DirectModelPicker.vue) 与 [directModelSelection.ts](../../web/src/domains/direct/directModelSelection.ts) 沿用 `RoomModelPicker` 触发与 Reka UI 小圆角 Popover 规范，提供 Agent → 模型 → 推理强度三级联动、不可用告警与无障碍切 Agent、生成期禁用防误切、显式 Popover 字号与移动端 `>= 44px` 触控热区；保留图片上传、语音输入与 `/skill` 懒加载补全；`DirectModelPicker.test.ts`、`directModelSelection.test.ts` 与 `DirectChatStage.test.ts` 全绿。 |
| A04 | 通过 | [directChatApi.ts](../../web/src/services/directChatApi.ts) 白名单序列化（不传 `images`）并兼容 Gate/Peer SSE；[directChat.ts](../../web/src/stores/directChat.ts) 实现流式增量单调长度守卫、delta-only 去重、`direct_stream_finished` 与持久化消息任意顺序原子去重及 `resetInstanceStores` 清理；[DirectStreamingRow.vue](../../web/src/domains/direct/DirectStreamingRow.vue) 渲染左对齐流式 Markdown 卡片、折叠步骤（复用 `confluaSummary`）、一键停止与失败/中断横幅；[RoomPage.vue](../../web/src/domains/room/RoomPage.vue) 接线 `activeTimeline` 保障未读清零与贴底滚动；`directChatApi.test.ts`、`directChat.test.ts`、`DirectStreamingRow.test.ts` 与 `roomEvents.test.ts` 全绿。 |
| A05 | 通过 | [MessageRow.vue](../../web/src/domains/room/MessageRow.vue) 与 [MessageTimeline.vue](../../web/src/domains/room/MessageTimeline.vue) 在 `directMode` 下隐藏多人 `→` 路由箭头并展示模型标记；`system_notice` 严格通过 `formatDirectSwitchNotice(message.directMeta, message.content, t)` 渲染且完全不依赖 `senderName`；历史消息完整复用 `MessageTimeline` 的阅读、搜索高亮、翻页、代码复制、灯箱预览、回复引用与操作菜单。 |
| A06 | 通过 | [DirectChatStage.vue](../../web/src/domains/direct/DirectChatStage.vue) 零耦合 `RoomPage` 局部状态，自包含引入 `room-composer.css` / `room-conversation.css`，支持 `compact`、`externalStream`、`contextRef`、`#header-extra` / `#before-composer` 及独立消息/SSE/技能自加载，满足意图 4 直接复用契约；普通项目路径零改动回归测试全绿。 |
| A07 | 通过（待提交） | 复验阶段 Web `typecheck`、`lint`、`format`、`test`（零告警）、`build` 与全仓 `make check`、`make test-python`、`git diff --check` 全绿；按分工本次不自行提交，交由主责复核后按 `/commit` 规范执行意图 3 独立提交。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `cd web && corepack pnpm run typecheck` | **通过**（exit 0）：`vue-tsc --build` 0 errors。 |
| `cd web && corepack pnpm run lint` | **通过**（exit 0）：`eslint .` 0 errors / 0 warnings。 |
| `cd web && corepack pnpm run format` | **通过**（exit 0）：`prettier --check .` `All matched files use Prettier code style!`。 |
| `cd web && corepack pnpm run test` | **通过**（exit 0）：Vitest `Test Files 241 passed (241)`、`Tests 1588 passed (1588)`（较意图 2 基线净增 32 项，含首轮打回后新增的 5 项回归测试，零 Vue/stderr 告警）。 |
| `cd web && corepack pnpm run build` | **通过**（exit 0）：`vue-tsc --build && vite build --mode release` — `✓ built in 33.41s`。 |
| `make check` | **通过**（exit 0）：`mypy` 14 source files 0 issues、`ruff check .` 全过、`ruff format --check .` 1045 files、`web` check 全过、`cargo fmt --all --check` & `cargo clippy --workspace --all-targets -- -D warnings` 0 warnings。 |
| `make test-python` | **通过**（exit 0）：`pytest tests/unit/packaging scripts/test_agent.py` — `219 passed in 5.49s`。 |
| `git diff --check` | **通过**（exit 0）：全仓 0 空白/冲突标记告警。 |
| Rust 工作区测试（`cargo test`） | **未重复全量实跑（零 Rust 变更）**：已核实 `git status --porcelain -- crates/` 为空，且 `make check` 已完成 `cargo fmt --all --check` 与 `cargo clippy --workspace --all-targets -- -D warnings` 全量校验（基线 `bde0a92f` 意图 2 验收时 12 个工作区 crate 共 565 passed；未改动的 `conflua-workspace` macOS 软链基线单测口径不变）。 |
| 真实浏览器/移动端视觉点检 | **未在本轮纯命令行单测环境运行**：所有组件结构、状态机、无障碍属性、样式类与响应式规则均已通过代码审查与 Vitest/SSR 单测核验；真实桌面/移动端视口视觉与滚动手势交互留待联调或实机点检确认。 |

## Risks and conclusion / 风险与结论

- **验收结论**：**`Accepted`**。意图 3（`20270102-direct-chat-workspace-ui`）的 `A01`–`A07`（除提交收口外）全部满足，首轮审查打回的 5 项实质缺陷均已定向修复并经回归单测与全仓门禁复验通过；可交由主责统筹统一复核后按 `/commit` 规范执行意图 3 独立提交，解锁意图 4（全局「管家/助手」抽屉）。
- **剩余风险与后续关注项（非阻塞）**：
  1. **真实浏览器联调点检**：本轮验证基于静态检查、Vitest（含 SSR 渲染与组件行为测试）及生产构建，建议在本地实跑前后端联调时顺带核验移动端 `<= 720px` 窄屏下 `DirectModelPicker` Popover 碰撞定位、流式输出贴底滚动与图片灯箱体验。
  2. **意图 4 复用接入提示**：`DirectChatStage.vue` 在非 `RoomPage` 路由独立挂载时已默认 `externalStream = false` 并自包含引入 `room-composer.css` / `room-conversation.css` 及 `/skill` 懒加载；意图 4 的 `GlobalAssistantDrawer` 直接传入 `roomId`、`channelId`、`compact`、`contextRef` 与 `#before-composer` 上下文胶囊即可无缝复用。
