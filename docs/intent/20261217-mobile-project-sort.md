# Intent / 意图：mobile-project-sort

最后修改时间: 2026-12-17 08:38:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景与问题**：移动端（视口宽度 `<= 720px`，涵盖 H5 / PWA 与 Android WebView）的「切换项目」底部抽屉（`web/src/domains/room/MobileRoomPicker.vue`）目前仅提供搜索过滤，项目列表被动沿用默认顺序（服务端创建顺序或桌面端自定义 `rooms-order`），缺少便捷的排序方式。项目数量较多时，用户在手机上需要频繁滚动查找目标项目或有未读消息的项目。
- **目标**：为移动端「切换项目」底部抽屉新增轻量、便捷的项目排序功能，支持按默认顺序、名称正序（A → Z）、名称倒序（Z → A）排列，并支持可叠加的「未读优先」开关；排序偏好按当前设备/实例本地持久化，仅影响移动端切换抽屉展示顺序，不破坏原有自定义项目顺序。
- **约束**：
  - 纯前端实现，不改动后端接口与数据库；
  - 不添加「最近使用」排序（用户明确排除）；
  - 遵循 Conflua 移动端视觉与交互规范（`6px` 小圆角、`>= 44px` 触控高度、接入 `useBackHandler` 系统返回栈、无障碍状态播报）。

## Scope / 范围

- **包含**：
  - 新增移动端项目排序纯函数、偏好校验与持久化 composable（`web/src/domains/room/mobileProjectSort.ts`），复用 `appCacheKey("mobile-projects-sort")` 实现按设备/实例隔离的本地持久化与自动清理；
  - `web/src/components/AppIcon.vue` 补充排序图标（`arrow-up-down`、`arrow-down-a-z`、`arrow-up-z-a`）；
  - `web/src/domains/room/MobileRoomPicker.vue` 在搜索框同行右侧增加紧凑排序触发按钮与轻量下拉菜单（单选：默认顺序 / 名称正序 A → Z / 名称倒序 Z → A；分隔线 + 勾选开关：未读优先），项目数 `<= 1` 时自动隐藏排序入口；接入 `useBackHandler` 返回键拦截与单次 `role="status"` 无障碍排序结果播报；
  - `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts` 补齐中英文排序文案；
  - 补齐排序逻辑、偏好持久化与缓存隔离单元测试（`web/tests/domains/room/mobileProjectSort.test.ts` 与 `web/tests/services/cacheStorage.test.ts`）。
- **不包含**：
  - 不添加「最近使用」排序；
  - 不改动桌面端横向项目 Tab、`RoomOverviewDialog`（`Ctrl+K` 项目总览弹层）及 `rooms-order` 拖拽/键盘排序逻辑；
  - 不改动后端 `/api/room` 接口或 Android 原生壳代码。

## Acceptance criteria / 验收标准

- A01（排序维度与规则）：移动端「切换项目」抽屉支持「默认顺序」「名称正序（A → Z）」「名称倒序（Z → A）」三种单选排序，以及可独立叠加的「未读优先」开关；名称排序基于当前界面语言使用 `Intl.Collator`（含自然数字序与大小写不敏感，中文按拼音序），同名或相等项保持原相对顺序；开启「未读优先」时有未读活动提示（`hasActivity(room.id)`）的项目排在前面，组内沿用当前主排序；不修改传入 `rooms` 与 `rooms-order`。
- A02（移动端交互与边界）：排序按钮位于搜索框同行右侧，满足 `>= 44px` 触控高度与 `6px` 小圆角，清晰展示当前激活排序图标、短标签及未读优先状态；项目数 `<= 1` 时自动隐藏排序按钮；搜索过滤与排序同时生效；当前所在项目正常参与排序并保留选中高亮；Android / 返回键可优先关闭展开的排序菜单而不直接关闭抽屉。
- A03（本地持久化与隔离）：排序偏好通过 `appCacheKey("mobile-projects-sort")` 持久化到 `localStorage`，下次打开「切换项目」自动恢复；不同远端设备/实例间相互隔离，移除设备缓存时自动清理；遇到损坏或非法缓存值时安全回退为 `{ mode: "default", unreadFirst: false }`，且不覆盖桌面端 `rooms-order`。
- A04（无障碍与双语）：排序按钮的可访问名称包含可见短文案，菜单使用 Reka UI `DropdownMenuRadioGroup` 与 `DropdownMenuCheckboxItem` 暴露选中态，用户主动变更排序时通过单个视觉隐藏的 `role="status"` 区域播报结果；中英文（`zh-CN` / `en`）文案齐全。
- A05（质量门禁）：前端 `format`、`lint`、`typecheck`、`vitest` 与 `pnpm build` 全部通过，且无新增测试警告。

## Workload and decomposition / 工作量与拆分

- 本变更聚焦 `web/` 前端单一域（缓存键、排序模块、移动端组件、图标、双语文案与单测），改动小、无跨端或后端依赖，采用单一计划直接实施与验证，不拆分多子任务。

## Questions and decisions / 未决问题与决定

- D01（排序维度）：用户确认不添加「最近使用」，保留「默认顺序」「名称正序（A → Z）」「名称倒序（Z → A）」及可叠加的「未读优先」（频道 `0SJ5Z3TE00111` `seq: 2`、`seq: 3`）。
- D02（交互形态）：采用搜索框同行右侧紧凑排序按钮 + Reka UI 轻量下拉菜单（`RadioGroup` + `Separator` + `CheckboxItem`），不增加额外竖屏行高，单手即可一步切换与查看当前状态。
- D03（持久化与范围）：按设备/实例隔离持久化在 `appCacheKey("mobile-projects-sort")`，不写入或覆盖 `rooms-order`；范围限定移动端「切换项目」抽屉（`<= 720px`）。

## Risks and review / 风险与审查记录

- **风险**：
  - 窄屏（如 360px 宽）下搜索框与排序按钮并排时需保证输入框 `min-width: 0`、按钮 `flex: none` 且文案简短，避免搜索输入区域过窄或换行；
  - 抽屉内同时存在行级 `...` 菜单与工具栏排序菜单时，需互斥关闭并统一接入 `useBackHandler`，防止两个菜单叠层或返回键直接穿透关闭抽屉。
- **用户确认与授权来源**：
  - 频道 `0SJ5Z3TE00111` 消息 `seq: 1`（提出为移动端切换项目添加便捷排序功能，如字母正序倒序）；
  - 频道 `0SJ5Z3TE00111` 消息 `seq: 2`（提交现状核查与 4 项产品决策建议）；
  - 频道 `0SJ5Z3TE00111` 消息 `seq: 3`（确认方案、排除「最近使用」并授权整理文档后直接实现）。
