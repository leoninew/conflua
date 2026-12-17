# Intent / 意图：chat-reading-and-composer-polish

最后修改时间: 2026-12-17 15:52:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景与痛点**：
  - Conflua 聊天室是三端（PC 桌面壳、PC/移动 Web、Android 原生壳）共享的协作主界面，Agent 回复高频包含命令、代码片段、长日志和结构化方案，用户也需要频繁回溯历史消息、跨频道切换编辑并在弱网下重发消息。
  - 当前存在 8 项高频阅读与输入体验缺失：
    1. `MessageTimeline.vue` 缺少类似 `MemberTerminalDrawer` 的「回到底部 / 新消息提醒」悬浮钮，向上翻历史时回底不便、难以感知新消息到达；
    2. `messageMarkdown.ts` 仅输出裸 `<pre><code>`，无语言标识、无语法高亮、无代码块一键复制按钮，复制命令或代码需手动框选；
    3. 超长消息或构建日志直接整段撑满时间线，缺少局部折叠与一键展开；
    4. 路由支持 `/channel/:channelId` 但不支持 `?seq=N` 定位具体消息，且消息操作栏无法复制定位链接；
    5. 缺少将当前频道对话记录一键导出为结构化 Markdown 的能力；
    6. 输入框引用回复时按 `Esc` 不能取消引用（仅关闭自动补全）；
    7. `useRoomDraft` 虽已持久化草稿，但切走后在频道/项目列表上无轻量化草稿提示；
    8. `messagePublication.ts` 发送失败仅弹瞬时错误 Toast，缺少原地持久化错误提示与一键幂等重试。
- **目标**：
  - 在纯前端（`web/`）完成上述 8 项高感知阅读与输入打磨，一处改动同时惠及 PC 桌面端、Web 端与 Android 壳，不引入重型三方语法高亮依赖、不改后端 Schema、保持界面克制整洁。

## Scope / 范围

- **本轮交付范围（纯前端 `web/` + 帮助文档 `help/` + SpecFlow 文档 `docs/`）**：
  1. **Markdown 代码块增强（语言标签 + 零依赖语法高亮 + 一键复制）**：兼容既有搜索词 `<mark class="search-highlight">` 高亮、亮/暗主题配色、点击复制不误触消息选中。
  2. **超长消息 / 日志局部折叠与展开**：达到行数或字符阈值且非搜索高亮态时默认折起为可读预览高度（带柔和底部渐变），支持单条一键展开/收起。
  3. **主时间线「回到底部 / 新消息提醒」悬浮钮**：向上滚动离开底部或处于历史窗口（`hasNewer`）时浮现克制胶囊；有新消息到达时展示计数与指示点，点击回底（历史态加载最新页）并清零。
  4. **消息定位深链（`?seq=N`）与复制定位链接**：消息悬停操作栏新增「复制链接」按钮（保留 GATE `?device=` 参数）；打开携带 `?seq=N` 的频道路由时经 `aroundSeq` 定位、选中、居中滚动并瞬态高亮脉冲，同时剥离 URL 中一次性 `?seq=`；序号不存在时优雅回落并提示。
  5. **频道对话记录导出 Markdown**：在 `ChannelBar.vue` 频道 `...` 菜单（默认、自定义、归档频道）增加「导出 Markdown」，分页拉取频道消息（带安全上限提示）并格式化下载 UTF-8 `.md` 文件。
  6. **输入框引用回复按 `Esc` 取消**：未打开自动补全弹层且存在 `replyTo` 时，按 `Esc` 取消引用（补全打开时优先关补全）。
  7. **频道 / 项目列表「有未发草稿」轻标**：基于真实非空内容（`content.trim().length > 0 || Boolean(replyToMessageId)`，忽略发送后仅保留的收件人记忆）维护响应式草稿状态，在非当前频道与非当前项目上展示克制的铅笔轻标。
  8. **发送失败原地一键重试**：保留 `messagePublication.ts` 幂等 `publicationId`，在 `RoomComposer.vue` 展示紧凑内联失败提示条（「重试」与关闭按钮），编辑内容或切频道自动清除。
- **明确不在本轮范围**：
  - 连接断开/重连状态条、动态 `document.title` 与系统通知提醒（归入 SpecFlow #2 `20261217-connection-resilience-and-alerts`）；
  - PC 桌面壳窗口/托盘/缩放（SpecFlow #3）及 Android 原生壳扫码/通知/分享/下拉刷新/语音输入（SpecFlow #4–#6）；
  - 后端数据库 Schema 或 API 新增。

## Acceptance criteria / 验收标准

- A01：**代码块增强**：围栏代码块渲染语言标识、亮/暗主题多语言语法高亮与右上角一键复制按钮；复制输出纯代码文本（不含 HTML/`<mark>`）且不触发消息选中，展示短暂「已复制」状态反馈；搜索关键词高亮与语法高亮共存无 XSS 或标签破坏。
- A02：**超长消息折叠**：达到阈值（≥22 行或 ≥1600 字符）的消息在非搜索高亮态默认折叠并带柔和遮罩与「展开全部（共 N 行）」按钮，点击可原地展开/收起；处于搜索高亮或深链目标定位时不被折叠遮挡。
- A03：**时间线回到底部 / 新消息浮钮**：向上滚动超过阈值或 `hasNewer` 时出现悬浮胶囊，滚动到底自动消失；非底部收到新消息时显示未读计数/提示点，点击跳回最新底部（`hasNewer` 时触发 `latest`）并清零未读；切频道重置计数。
- A04：**消息定位深链与复制链接**：消息操作栏支持复制 `/channel/:channelId?seq=N`（GATE 模式保留 `?device=`）；访问带 `?seq=N` 链接经 `aroundSeq` 拉取并居中滚动、选中、瞬态高亮脉冲，同时剥离 URL 中一次性 `seq` 参数；目标消息不存在时回落最新页并弹提示。
- A05：**频道导出 Markdown**：默认/自定义/归档频道 `...` 菜单提供「导出 Markdown」，能分页拉取完整历史（含安全上限标注）、按时间正序格式化发送者/接收者/引用与正文并触发 `.md` 下载。
- A06：**输入框 `Esc` 取消引用与发送失败重试**：无补全弹层时按 `Esc` 取消 `replyTo`（有补全时先关补全）；发布失败时在输入框内展示紧凑错误横幅并支持一键幂等重试（复用 `publicationId`）或关闭，修改草稿/切频道自动清除。
- A07：**频道 / 项目未发草稿轻标**：仅在存在真实未发文本或未发引用时标记草稿（忽略仅保留收件人芯片的已发送频道），按设备缓存前缀隔离，在 `ChannelBar`、`RoomSwitcher` 与 `RoomOverviewItem` 非当前项克制展示。
- A08：**质量与文档**：中英文 i18n 文案完整，全量 `pnpm --dir web typecheck`、`lint`、`format`、`test`、`build` 与 `git diff --check` 全部通过，中英文帮助文档同步更新。

## Workload and decomposition / 工作量与拆分

- 按「基础纯逻辑与 i18n 冻结 → 三路零重叠并行 UI/编排实现 → 集成审查与文档收口」拆分为 `T01`–`T05`：
  - `T01`：核心工具层（`codeHighlight.ts`、`messageMarkdown.ts`、`messageCollapse.ts`、`messageDeepLink.ts`、`channelExport.ts`、`messageSendState.ts`、`stores/messageDrafts.ts`）与全量中英文 i18n 冻结 + 单测；
  - `T02`：主时间线阅读增强（`useTimelineStickyBottom.ts`、`MessageTimeline.vue`、`room-conversation.css`）+ 单测；
  - `T03`：输入与草稿体验（`RoomComposer.vue`、`room-composer.css`、`messagePublication.ts`、`ChannelBar.vue`、`RoomSwitcher.vue`、`RoomOverviewItem.vue`）+ 单测；
  - `T04`：深链路由、重试与导出编排（`useRoomDataSync.ts`、`useRoomInteractions.ts`、`RoomPage.vue`）+ 单测；
  - `T05`：主责真 Diff 集成审查、全量门禁与生产构建、中英文帮助文档同步及验证报告留痕。

## Questions and decisions / 未决问题与决定

- **D01（语法高亮方案）**：采用零依赖多语言词法高亮器 `codeHighlight.ts`，确保与既有搜索词 `<mark class="search-highlight">` 安全正交组合、零额外包体积膨胀。
- **D02（未发草稿判定口径）**：因 `useRoomDraft.finish()` 发送后会保留 `mentionedMemberIds`/`mentionedGroupIds`，草稿轻标严格按 `content.trim().length > 0 || Boolean(replyToMessageId)` 判定，杜绝假阳性。
- **D03（频道导出入口）**：挂载于 `ChannelBar.vue` 频道 `...` 菜单（覆盖默认、自定义及归档频道），与既有清空/归档/编辑菜单一致，不增加顶栏视觉噪音。

## Risks and review / 风险与审查记录

- **风险 1（代码块高亮与搜索 `<mark>` 嵌套冲突或 XSS）**：所有文本片段经 `highlightEscapedText(..., escapeHtml)` 严格转义后再包语义 `<span>`，绝不拼接未转义原文。
- **风险 2（`?seq=N` 深链反复触发或覆盖正常翻页）**：消费 `?seq=N` 后立刻以 `router.replace` 剥离查询参数，仅在路由显式携带新 `seq` 时触发定位。
- **风险 3（超大频道导出耗时或内存占用）**：`fetchAllChannelMessages` 设硬上限（50 页 / 5000 条）并在文档头部显式注明截断提示，同时支持导出进行中防重入。
- **用户授权与来源**：频道 `0SJ7226KM03SQ` 消息 `#12` → `#13` → `#23` → `#25` → `#26`（用户明确「接受拆分，提交当前变更，然后逐个任务推进」），意图获接受并进入实施。
