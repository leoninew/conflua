# Intent / 意图：mobile-project-collapse

最后修改时间: 2026-12-29 12:18:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景与问题**：桌面端已通过提交 `39236740`（`feat(room): add desktop project tab collapsing`，依赖 `20261218-ui-order-persistence` 的服务端 `ui-order.json -> collapsedRooms`）支持项目折叠，但移动端「切换项目」底部抽屉（`web/src/domains/room/MobileRoomPicker.vue`）仍直接渲染全量 `rooms`，既没有默认隐藏已折叠项目，也无法在移动端折叠/取消折叠或按需查看已折叠项目。
- **历史文档定位**：已核查 `docs/intent`、`docs/plan`、`docs/task`、`docs/verification`、`docs/archives` 及提交 `39236740` 历史，桌面端项目折叠未单独建过 Flow 文档（仅记录在 `RELEASE.md`），因此新建本文档承接移动端项目折叠补齐，并与既有 `docs/intent/20261217-mobile-project-sort.md`、`docs/intent/20261218-ui-order-persistence.md` 保持一致。
- **目标**：让移动端与 PC 端共享同一份服务端 `collapsedRooms` 折叠状态，在移动端「切换项目」抽屉中默认仅展示未折叠项目，在每行 `...` 菜单中提供「折叠 / 取消折叠」，并在排序菜单中提供「显示折叠项目」选项与未读提示。
- **约束**：
  - 纯前端改动，不修改后端 API 或数据库结构；
  - 复用 `useUiOrderStore` 与 `roomTabCollapse.ts` 既有的折叠持久化与边界不变量（至少保留 1 个可见项目、进入已折叠项目自动取消折叠、按远端设备/实例隔离重置）；
  - 遵循 Conflua 移动端视觉、触控高度与无障碍规范（`>= 44px` 触控目标、Reka UI 语义角色、返回栈拦截、单一 `role="status"` 播报与中英文双语）。

## Scope / 范围

- **本轮纳入**：
  - `web/src/domains/room/roomTabCollapse.ts`：补充移动端可见项目与折叠 ID 归一化纯函数（默认隐藏折叠项、全折叠兜底保底 1 项、开启「显示折叠项目」或非空搜索时穿透展示全部项目）；
  - `web/src/domains/room/RoomSwitcher.vue`：向 `MobileRoomPicker` 透传 `effectiveCollapsedRoomIds`、`canCollapseTab` 及 `@select` / `@collapse` / `@uncollapse` 事件，统一选中已折叠项目自动取消折叠与折叠当前项目自动切至相邻可见项目；
  - `web/src/domains/room/MobileRoomPicker.vue`：
    - 默认仅展示未折叠项目；开启「显示折叠项目」或输入搜索关键词时穿透展示匹配到的已折叠项目，并以弱化名称 +「已折叠」角标区分；
    - 行内 `...` 菜单在「编辑」与「删除」之间新增「折叠」（仅剩最后 1 个可见项目时禁用），已折叠行同位置显示「取消折叠」；折叠/取消折叠均保持抽屉打开；
    - 排序菜单底部分隔线后新增「显示折叠项目」复选项（有折叠项时展示数量），不持久化到本地存储、每次打开抽屉默认关闭；当存在未读的已折叠项目且当前隐藏折叠项时，在排序触发按钮角标与「显示折叠项目」选项处展示未读红点提示；
    - 排序按钮展示条件基于全量项目（`rooms.length > 1 || collapsedCount > 0`），避免折叠到仅剩 1 个可见项目后无法打开菜单恢复；
  - `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts`：补齐「显示折叠项目」、计数、无障碍标签与状态播报中英文文案；
  - 单元测试：`web/tests/domains/room/roomTabCollapse.test.ts`、`web/tests/domains/room/MobileRoomPicker.test.ts`、`web/tests/domains/room/RoomOverviewDialog.test.ts`（覆盖 `RoomSwitcher` 移动端接线）。
- **明确不纳入**：
  - 不修改后端 `ui-order` 接口或存储格式；
  - 不改动 PC 端顶部项目 Tab、`RoomOverviewDialog` 交互及移动端排序持久化的本地存储结构（`mobile-projects-sort` 不写入 `showCollapsed`）；
  - 不改动 Android 原生壳或 `ProjectDeviceShuttle`。

## Acceptance criteria / 验收标准

- A01（默认过滤与共享状态）：移动端「切换项目」抽屉直接复用服务端 `uiOrderStore.collapsedRooms`；每次打开抽屉默认关闭「显示折叠项目」，仅展示未折叠项目（当前活跃项目可见，且全量项目非空时至少保留 1 个可见项目）；PC 与移动端对同一主机的折叠/取消折叠保持共享一致。
- A02（行内 `...` 折叠与取消折叠）：移动端项目行 `...` 菜单在「编辑」与「删除」之间展示「折叠」（未折叠项）或「取消折叠」（已折叠项）；当仅剩最后 1 个可见项目时「折叠」置灰禁用；折叠非当前项目直接隐藏/更新状态并保持抽屉打开；折叠当前活跃项目时自动切换至相邻可见项目且保持抽屉打开；点击选中已折叠项目时自动取消折叠并切换进入。
- A03（排序菜单开关与搜索穿透）：排序菜单在底部分隔线后新增「显示折叠项目」复选项（有折叠项目时展示数量，如 `显示折叠项目（2）`），勾选后列表展示全部项目并以弱化项目名 +「已折叠」角标标识折叠项；该开关不持久化、重新打开抽屉恢复关闭；未勾选时在搜索框输入关键词仍可搜到已折叠项目（带「已折叠」角标与「取消折叠」菜单）；项目总数 `> 1` 或存在折叠项目时排序入口保持可见。
- A04（未读提示、无障碍与双语）：顶部项目切换按钮红点与底部「全部标为已读」继续覆盖全部项目；当存在未读的已折叠项目且当前未开启「显示折叠项目」时，排序按钮右上角与「显示折叠项目」选项展示未读红点提示并在无障碍名称中说明；切换「显示折叠项目」时更新单次 `role="status"` 状态播报；中英文（`zh-CN` / `en`）文案齐全且 `i18n.test.ts` 通过。
- A05（质量门禁）：前端 `format`、`lint`、`typecheck`、`vitest`（零警告）、`build` 与 `git diff --check` 全部通过。

## Workload and decomposition / 工作量与拆分

- 本变更聚焦 `web/` 前端单一域（`roomTabCollapse`、`RoomSwitcher`、`MobileRoomPicker`、双语文案与单测），无后端/跨端协议变更，采用单一计划连续推进 Intent → Plan → Implementation → Verification，不拆分多子任务。

## Questions and decisions / 未决问题与决定

- D01（开关持久化）：「显示折叠项目」不持久化，每次打开「切换项目」抽屉默认关闭，保证默认只看未折叠项目（频道 `0SP30W6PC0BP8` `seq: 2`、`seq: 3`）。
- D02（搜索范围）：未开启「显示折叠项目」时，非空搜索穿透全部项目，命中的已折叠项目附带「已折叠」角标与「取消折叠」操作（`seq: 2`、`seq: 3`）。
- D03（折叠当前项目后的抽屉状态）：折叠当前活跃项目时由 `RoomSwitcher` 自动切到相邻可见项目，同时保持底部抽屉打开，与折叠非当前项目体验一致（`seq: 2`、`seq: 3`）。
- D04（折叠项目未读提示）：顶部切换按钮与「全部标为已读」保持覆盖全部项目；当有未读折叠项目被隐藏时，在排序按钮角标与「显示折叠项目」选项处展示未读红点提示（`seq: 2`、`seq: 3`）。

## Risks and review / 风险与审查记录

- **风险**：
  - 窄屏（如 360px 宽）下排序菜单中英文「Show collapsed projects (12)」较长，需适当放宽菜单 `max-width`（`min(280px, calc(100vw - 24px))`）并避免挤压勾选图标；
  - 折叠当前活跃项目时 `router.push` 存在异步路由切换窗口，需确保 `MobileRoomPicker` 直接消费 `RoomSwitcher` 的 `effectiveCollapsedRoomIds` 而不误将正在切离的 `collapsingRoomId` 闪回列表。
- **用户确认与授权来源**：
  - 频道 `0SP30W6PC0BP8` `seq: 1`（提出为移动端补齐与 PC 一致的项目折叠能力、行内 `...` 折叠项及排序菜单「显示折叠项目」选项）；
  - 频道 `0SP30W6PC0BP8` `seq: 2`（提交现状核查、方案设计与 4 项细节推荐）；
  - 频道 `0SP30W6PC0BP8` `seq: 3`（用户明确采纳全部推荐项，并授权在定位/新建文档后继续推进工作）。
