# Intent / 意图：connection-resilience-and-alerts

最后修改时间: 2026-12-17 15:54:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景与痛点**：
  - Conflua 多智能体并行协作耗时较长，用户经常切往 IDE/其他浏览器标签页等待回复，或者在局域网/公网 GATE 远程连接时遇到主机休眠、弱网抖动。
  - 当前 `web/src/services/roomEvents.ts` 已具备 WebSocket 连接状态（`SyncState = "connecting" | "connected" | "reconnecting"`），但 `useRoomEventStream.ts` 传入 `status = undefined`，主工作区缺少克制的断链/重连状态条；远程 Web/PWA 断网时也没有清晰离线横幅与恢复补拉反馈。
  - `document.title` 固定为 `Conflua`，多标签页切换难以区分当前项目，且 Agent 回复到达或 `@用户` 时缺少失焦提醒（浏览器/桌面 `Notification`、可选轻提示音与标签页未读标）。
- **目标**：
  - 打通「实时连接状态反馈 + 浏览器离线态反馈 + 动态页面标题 + 失焦到达提醒（通知/轻提示音）」统一事件链路，并沉淀干净的提醒/未读信号接口供后续 PC 桌面托盘未读指示（SpecFlow #3）与 Android 原生通知（SpecFlow #5）直接复用。

## Scope / 范围

- **本轮交付范围（纯前端 `web/` + 帮助文档 `help/`）**：
  1. **连接断开 / 重连状态条**：接入 `subscribeRoomEvents` 的 `status` 回调与防抖阈值（短暂瞬断不闪烁），在主工作区顶部展示克制的「连接已断开，正在重连…」状态条及「立即重连」按钮；重连成功后自动收起。
  2. **Web / PWA 离线态与恢复补拉反馈**：监听 `window.offline` / `window.online`，断网时展示轻量化离线横幅并禁用误导性静默等待；恢复联网后自动触发当前频道与导航活动补拉并给出简洁状态恢复反馈。
  3. **动态页面标题 `document.title`**：实时同步当前项目名称与未读态（如 `(•) 项目名 · Conflua` / `项目名 · Conflua`），切离工作台（如设置页）展示清晰标题。
  4. **Agent 回复到达提醒（失焦通知 + 可选轻提示音）**：
     - 在设置页通用分组与 PC 客户端设置页新增「消息提醒」偏好设置（客户端本地存储：浏览器/桌面通知开关 + 权限申请引导、可选 Web Audio 轻提示音开关、仅提醒 `@用户` 或全部新回复策略）；
     - 窗口失焦或页签隐藏时，依据新消息事件触发失焦系统通知（点击聚焦窗口并跳转至对应频道）与轻提示音，同时暴露标准化提醒事件/未读聚合钩子供桌面壳托盘与 Android 桥接订阅。
- **不在本轮范围**：
  - PC 桌面壳系统托盘图标/红点渲染（归入 SpecFlow #3）；
  - Android 原生 `NotificationManager` / 前台保活服务（归入 SpecFlow #5）。

## Acceptance criteria / 验收标准

- A01：WebSocket 连接进入 `reconnecting` 超过防抖阈值后主工作区展示克制重连状态条并支持手动立即重连，恢复 `connected` 自动隐藏。
- A02：浏览器/WebView 离线时展示离线状态条，恢复 `online` 自动补拉消息与频道状态并收起横幅。
- A03：`document.title` 随当前项目与全局未读状态实时更新，页面恢复活跃且已读后清除未读标。
- A04：失焦状态下收到符合策略的 Agent 新消息时按用户设置触发系统通知与/或轻提示音；聚焦当前已读频道时不重复打扰；设置项持久化于当前客户端本地。
- A05：中英文 i18n、全量前端门禁与生产构建及帮助文档同步通过。

## Workload and decomposition / 工作量与拆分

- 预计在 SpecFlow #1 验收完成后细化 `Plan` 并拆分为 3–4 个并行前端子任务（连接与离线状态层、动态标题与提醒引擎、设置卡片与状态条 UI、集成验收）。

## Questions and decisions / 未决问题与决定

- **D01**：提醒偏好强绑定当前终端（办公室电脑静音、家用电脑开声音），持久化于客户端本地 `clientCacheKey("alerts-preferences")`。

## Risks and review / 风险与审查记录

- **风险**：PyWebView / 部分移动浏览器可能不支持 `Notification` API 或禁止未交互前播放音频；需严格能力探测、静默降级并在用户开启开关时于点击手势内请求权限/解锁 `AudioContext`。
- **用户授权与来源**：频道 `0SJ7226KM03SQ` 消息 `#23` → `#25` → `#26` 已接受拆分，排在第一波次第二顺位推进。
