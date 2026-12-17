# Intent / 意图：pc-keyboard-shortcuts

最后修改时间: 2026-12-17 15:06:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景与痛点**：
  - Conflua PC 端（PyWebView 桌面客户端与 PC 浏览器共用同一套 Vue 前端）高频用于多项目、多工作树频道、多台 PC 设备间的并行 AI Agent 协作。
  - 当前全应用仅有一个散落在 `RoomSwitcher.vue` 中的全局快捷键（`Ctrl/Cmd + K`），缺少统一快捷键管理、自定义与作用域隔离；高频操作（切换设备、同仓库跨设备穿梭、聚焦消息输入框、消息搜索、频道切换、聊天/任务视图切换、左右侧栏折叠、打开设置等）几乎全部依赖鼠标点击。
  - 在可发现性方面，PC 顶栏目前没有打开 `RoomOverviewDialog`（切换项目弹窗）的显性点击入口，`RoomOverviewDialog` 也尚未补齐 `↑ / ↓` 列表选择闭环；同时界面视觉强调干净克制，不宜在工作台堆满常驻 `<kbd>` 键帽。
  - 不同用户在 Windows/macOS、不同浏览器与个人工具链下存在键位习惯或系统冲突差异，因此还需要在设置中提供**修改、重置、取消（禁用）**快捷键的管理能力。
- **目标**：
  - 建立统一的 PC 端键盘快捷键注册、客户端本地自定义存储、匹配与调度机制（兼容 Windows/Linux `Ctrl` 与 macOS `Cmd`，正确规避浏览器/WebView 保留键与中文输入法 IME 冲突，严格处理模态弹窗与 `KeepAlive` 失活边界）。
  - 完整覆盖核心高频操作：**项目切换**、**全局设备切换**、**同仓库跨设备穿梭**、**聚焦消息输入框**、**聊天搜索**、**频道切换**、**聊天/任务视图切换**、**左右侧栏折叠**、**打开/返回设置**与**快捷键速查弹窗**，并保证切换器呼出后支持完整的 `↑ / ↓` + `Enter` + `Esc` 键盘选行闭环。
  - **克制体现切换与快捷键能力**：主工作台不铺满常驻键帽；仅给目前完全隐藏的「项目切换总览」补一个极轻的顶栏图标入口，其余切换能力保持现有克制外观，通过 **Hover Tooltip 轻提示 + 菜单右侧弱化灰字 + 统一快捷键速查弹窗** 实现渐进式可发现。
  - **在设置中支持快捷键管理**：允许用户在设置页查看全量 PC 快捷键，并按项**录制修改**（含冲突检测与替换）、**取消/禁用**、**单项重置**及**恢复全部默认**，且所有 Tooltip、菜单与速查弹窗实时同步生效。

## Scope / 范围

- **本轮交付范围（纯前端 `web/` + 帮助文档 `help/` + SpecFlow 文档 `docs/`）**：
  1. **统一 PC 快捷键核心引擎、客户端持久化存储与基础 UI 组件**：
     - 平台检测、键位格式化（Windows `Ctrl`/`Alt`/`Shift` vs macOS `⌘`/`⌥`/`⇧`）、基于物理 `event.code` 的匹配与 IME/重复按键/移动端/模态弹窗/失活态/录制态守卫；
     - 客户端本地持久化存储（`clientCacheKey("keyboard-shortcuts")`）仅保存用户覆盖项（自定义组合键或 `null` 取消禁用），零后端 Schema 迁移，支持响应式修改、取消、单项重置、全部重置与冲突校验；
     - `AppTooltip.vue` 扩展可选 `shortcut` 轻量键帽提示（悬停才出现，对应快捷键被取消时自动隐藏）；
     - 新增 `ShortcutsHelpDialog.vue` 极简速查弹窗（实时反映自定义/已取消状态，底部附直达设置管理入口），并在 `App.vue` + `AppMenu.vue` 接入应用级快捷键（`Ctrl/Cmd + ,` 打开/返回设置、`Ctrl/Cmd + /` 开关速查弹窗）及菜单入口。
  2. **三类切换能力的快捷键、键盘选行闭环与克制入口**：
     - **项目切换（默认 `Ctrl/Cmd + K`）**：迁移至统一引擎；顶栏项目标签右侧 `+` 旁补一个轻量化「切换项目」图标按钮（Hover Tooltip 附当前生效快捷键）；`RoomOverviewDialog` 补齐 `↑ / ↓` 移动高亮 + `Enter` 确认选择；
     - **全局设备切换（默认 `Ctrl/Cmd + J`）**：就地呼出左下角 `DesktopPeerSwitcher` 下拉菜单（左栏折叠时从 rail 就地展开），**打开即高亮当前/首项并支持 `↑ / ↓` 循环选行 + `Enter` 切换 + `Esc` 关闭还原焦点**；按钮外观保持克制，原生 `title` 与 `aria-keyshortcuts` 附带当前生效键位；
     - **同仓库跨设备穿梭（推荐默认 `Ctrl/Cmd + Shift + K`，待最终确认）**：仅当当前项目拥有 ≥2 台设备（`shuttle.visible` 为真）时，就地呼出中栏顶部 `ProjectDeviceShuttle` 下拉菜单，**同样支持打开即高亮、`↑ / ↓` 循环选行 + `Enter` 切换 + `Esc` 关闭还原焦点**；按钮外观保持克制，原生 `title` 与 `aria-keyshortcuts` 附带当前生效键位。
  3. **工作台高频操作快捷键**：
     - **聚焦消息输入框（默认 `Ctrl/Cmd + I`）**：自动聚焦编辑器；若处于「任务」标签页则自动切回「聊天」页并聚焦（归档只读频道忽略）；
     - **搜索聊天消息（默认 `Ctrl/Cmd + F`）**：聊天页展开并聚焦搜索框（若已在「任务」页则自动切回「聊天」页展开搜索；重复触发聚焦并全选文字）；搜索激活后支持 `Enter` / `Shift + Enter` 步进匹配结果与 `Esc` 退出；
     - **频道切换（默认 `Ctrl/Cmd + [` / `Ctrl/Cmd + ]`）**：在当前项目活跃频道列表中循环切换上一/下一频道（不与频道树焦点下 `Alt + ↑ / ↓` 排序键冲突）；
     - **主视图切换（默认 `Alt + 1` / `Alt + 2`）**：切换「聊天」与「任务」主标签（避开浏览器 `Ctrl/Cmd + 1/2` 切标签页冲突）；
     - **左右侧栏折叠/展开（默认 `Ctrl/Cmd + B` / `Ctrl/Cmd + \`）**：宽屏同步折叠/展开并持久化 `panelPreferences`，中屏（721–1024px）右侧键同步开关详情抽屉；侧栏折叠/展开按钮 Tooltip 轻量附带当前生效快捷键。
  4. **设置页快捷键管理（修改、重置、取消）**：
     - 在 `SettingsPage.vue` 通用分组（`#settings-shortcuts`）及 PC 远程连接 `ClientSettingsPage.vue` 中挂载 `ShortcutsSettingsCard.vue`（仅 PC 视口显示，移动端隐藏）；
     - 支持按项点击进入按键录制态修改（录制时暂停全局快捷键分发；`Esc` 退出录制；要求含主修饰键并拒绝不可拦截的浏览器核心保留键；内部键位冲突时明确提示并支持一键替换原占用项）、一键取消/禁用（设为未设置，快捷键不再响应且 UI 提示同步隐藏）、单项重置与「恢复全部默认」。
  5. **中英文 i18n、Vitest 单元测试与帮助文档同步**：
     - 补齐 `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts` 全量文案；
     - 覆盖引擎匹配、持久化与校验、模态/IME/录制态/移动端拦截、各切换器 `↑ / ↓` 选行、工作台快捷键与设置页改键/取消/重置单测；
     - 在 `help/content/` 中英文指南中简明同步 PC 端快捷键列表与自定义说明。
- **明确不在本轮范围**：
  - 不新增 PyWebView 原生菜单栏或系统级全局热键（保持桌面客户端与 PC 浏览器一致的 Web 前端快捷键实现）；
  - 不将快捷键配置同步至后端数据库（快捷键强绑定本地操作设备的 OS 与键盘布局，保持客户端本地存储）；
  - 不做移动端（`≤720px` / Android 壳）快捷键适配；
  - 暂不纳入第二批中低频操作快捷键（成员终端抽屉、详情↔队列切换、新建频道/任务、快捷切换主题等）。

## Acceptance criteria / 验收标准

- A01：PC 端（`>720px` 且非 Android 壳）具备统一的快捷键注册、持久化覆盖与分发中心，自动适配 Windows/Linux（`Ctrl`/`Alt`/`Shift`）与 macOS（`⌘`/`⌥`/`⇧`），使用物理 `event.code` 匹配规避中文输入法标点差异，在 IME 组合输入（`isComposing` / `keyCode === 229`）、`repeat` 按住连发、按键录制态、移动端视口与 `KeepAlive` 失活页面下均不会误触发；任意模态弹窗打开时屏蔽底层工作台快捷键，仅允许对应自开关快捷键关闭自身。
- A02：**项目切换**支持默认 `Ctrl/Cmd + K`（及用户自定义键）开关 `RoomOverviewDialog`，且 PC 顶栏项目标签右侧 `+` 旁提供轻量化「切换项目」图标按钮（无重边框，Hover Tooltip 附当前快捷键）；弹窗内支持搜索过滤后用 `↑ / ↓` 移动高亮项并按 `Enter` 直接切换（保留 `Alt + ↑ / ↓` 排序与 `Esc` 关闭还原焦点）。
- A03：**全局设备切换**（默认 `Ctrl/Cmd + J`）可就地开关左下角 `DesktopPeerSwitcher` 下拉菜单（左栏折叠态从图标 rail 弹出），**打开后自动高亮当前/首项并支持 `↑ / ↓` 循环选行、`Enter` 切换、`Esc` 关闭并还原焦点**；**同仓库跨设备穿梭**（默认 `Ctrl/Cmd + Shift + K`）在当前项目跨 ≥2 台设备时就地开关中栏顶部 `ProjectDeviceShuttle` 下拉菜单并支持同样完整的 `↑ / ↓` 选行闭环（单设备项目静默忽略）；两个切换按钮外观保持克制且绝不以 `AppTooltip` 包裹 `DropdownMenuTrigger`（避免 Reka UI `PopperRoot` 遮蔽），通过原生 `title` 与 `aria-keyshortcuts` 实时附带当前生效键位。
- A04：**聚焦消息输入框**（默认 `Ctrl/Cmd + I`）在聊天页直接聚焦消息编辑器，在「任务」页自动切回「聊天」页并聚焦编辑器（归档只读频道无动作）；**搜索消息**（默认 `Ctrl/Cmd + F`）展开并聚焦搜索框（若已在「任务」页则切回「聊天」页展开；已展开时聚焦并全选关键词），搜索激活且输入未改动时 `Enter` / `Shift + Enter` 步进下一条/上一条结果，`Esc` 退出。
- A05：**频道切换**（默认 `Ctrl/Cmd + [` / `]`）可在当前项目活跃频道间循环切换且不干扰频道树 `Alt + ↑ / ↓` 排序；**聊天/任务切换**（默认 `Alt + 1` / `Alt + 2`）切换主标签；**左右侧栏折叠/展开**（默认 `Ctrl/Cmd + B` / `Ctrl/Cmd + \`）同步控制左右面板（中屏同步开关详情抽屉）并持久化至 `panelPreferences`；**设置**（默认 `Ctrl/Cmd + ,`）可在工作台打开设置页并在设置页原路返回工作台。
- A06：界面可发现性保持克制——主工作台无常驻堆叠 `<kbd>` 键帽；非下拉图标按钮仅在 `AppTooltip` 悬停时展示轻量化键帽（若用户取消了该快捷键则自动不显示键帽）；`AppMenu` 下拉菜单右侧弱化展示快捷键并新增「快捷键」菜单项（配合 `Ctrl/Cmd + /`）打开 `ShortcutsHelpDialog` 速查弹窗（实时反映自定义与未设置状态，并提供前往设置管理链接）。
- A07：**设置页快捷键管理**：`SettingsPage.vue` 通用分组（`#settings-shortcuts`）与 PC `ClientSettingsPage.vue` 提供「快捷键」管理卡片，允许用户按项**录制修改**（录制期间屏蔽全局快捷键、校验必须含主修饰键并拦截浏览器核心保留键、检测内部键位冲突并支持确认替换）、**取消/禁用**（清空后不再触发且所有 UI 提示同步移除）、**单项重置**及**恢复全部默认**，改动持久化于客户端本地 `localStorage` 且刷新后保持生效。
- A08：中英文 i18n 文案完整，前端全量门禁（`pnpm --dir web typecheck`、`pnpm --dir web lint`、`pnpm --dir web format`、`pnpm --dir web test`、`pnpm --dir web build`）与 `git diff --check` 全部通过，且中英文帮助文档同步更新。

## Workload and decomposition / 工作量与拆分

- 本次变更集中在 `web/`（前端）与 `help/`（帮助文档），按「**基础设施先冻结 → 切换器域 / 工作台域 / 设置管理域三线并行 → 集成验收与文档收口**」拆分为 5 个任务，确保并行任务零共享文件写入冲突：
  - `T01`（基础设施、存储与应用级入口）：统一快捷键引擎与客户端持久化覆盖存储 `keyboardShortcuts.ts` + `cacheKeys.ts`、`AppTooltip` / `AppIcon` / `ShortcutsHelpDialog`、`App.vue` + `AppMenu.vue` 应用级快捷键与全量中英文 i18n 冻结、基础单测；
  - `T02`（切换类快捷键、`↑ / ↓` 选行闭环与克制入口，依赖 `T01`）：`RoomSwitcher` + `RoomOverviewDialog` 键盘闭环与顶栏轻入口、`DesktopPeerSwitcher` 与 `ProjectDeviceShuttle` 受控快捷键呼出、`↑ / ↓` 循环选行与焦点恢复、单测；
  - `T03`（工作台操作快捷键，依赖 `T01`，与 `T02`/`T04` 零重叠）：`RoomComposer` + `useComposerFocus`、`RoomConversationHeader` + `useRoomSearch`、`RoomWorkbench`、`RoomPage` 频道/视图/搜索/聚焦/侧栏快捷键与单测；
  - `T04`（设置页快捷键管理 UI，依赖 `T01`，与 `T02`/`T03` 零重叠）：`ShortcutsSettingsCard.vue`、`settingsNavigation.ts`、`SettingsPage.vue`、`ClientSettingsPage.vue` 录制修改、冲突处理、取消/重置与单测；
  - `T05`（集成审查、全量验收与文档，依赖 `T02`、`T03`、`T04`）：跨任务真 Diff 审查与交互联调、全量前端门禁复验、中英文用户帮助文档同步及 SpecFlow 验证报告留痕。

## Questions and decisions / 未决问题与决定

- **D01（核心范围与首版补充项，已确认）**：用户于频道 `0SJ7226KM03SQ` 消息 `#3`、`#5`、`#7` 确认覆盖 11 组（13 个动作 ID）PC 快捷键及三层界面克制呈现方案，并于消息 `#7` 追加「设置里添加快捷键管理（修改、重置、取消）」与「全局设备切换呼出后支持 `↑ / ↓` 选行」。
- **D02（两处避坑调整与设备/穿梭默认键位，已确认）**：
  - 用户于消息 `#8` 明确「2 处顺手避坑调整要纳入考虑」，并于消息 `#10` 明确「接受分析结果，拉起 agy+hydrogen 成员完成任务，本会话负责统筹协作验收」。
  - 最终锁定默认键位：`Ctrl/Cmd + K`（切换项目）、`Ctrl/Cmd + J`（全局切换设备）、`Ctrl/Cmd + Shift + K`（同仓库跨设备穿梭，规避 Windows/Linux `Ctrl+Shift+J` 与 macOS `Cmd+Option+J` DevTools 冲突）、`Ctrl/Cmd + \`（右侧栏折叠，规避 Windows 微软拼音 `Ctrl+.`）；同时支持用户在设置页自由修改、取消、重置。
- **D03（自定义快捷键存储边界，默认建议客户端本地）**：快捷键与操作电脑的 OS / 键盘强绑定，计划使用 `clientCacheKey("keyboard-shortcuts")` 持久化于浏览器/WebView 本地 `localStorage`（与 `auto-read-aloud` 一致，不写入远端数据库）。

## Risks and review / 风险与审查记录

- **风险 1（中文输入法标点、macOS `Option` 字符与浏览器/DevTools 冲突）**：
  - **缓解**：引擎以物理键位 `event.code` 为主匹配键，拦截 `isComposing`/`keyCode === 229`/`repeat`；默认键位避开微软拼音 `Ctrl + .`、Edge `Ctrl + Shift + S` 及 Windows/macOS 浏览器 DevTools 键 `Ctrl + Shift + J` / `Cmd + Option + J`；录制器校验并拦截不可靠的核心保留键。
- **风险 2（Reka UI `DropdownMenuTrigger` 与 `AppTooltip` 嵌套冲突，以及受控展开后的键盘焦点问题）**：
  - **缓解**：禁止以 `AppTooltip` 包裹 `DesktopPeerSwitcher` 与 `ProjectDeviceShuttle` 的 `DropdownMenuTrigger`；两处 `DropdownMenuContent` 显式开启 `loop`，并在快捷键打开时于 `@open-auto-focus` 聚焦高亮当前/首项、关闭时还原呼出前焦点。
- **风险 3（设置页录制快捷键时误触全局快捷键或造成内部键位冲突）**：
  - **缓解**：引擎暴露录制状态锁 `setShortcutRecording(active)`，进入录制态立即暂停全局快捷键触发；录制完成前进行内部冲突检测并提供「替换原占用项 / 取消」明确选择，严禁静默双绑定。
- **风险 4（设置页 `/preferences` 卸载 `AppMenu` 与 `<KeepAlive>` 失活工作台误触）**：
  - **缓解**：应用级快捷键（`Ctrl/Cmd + ,`、`Ctrl/Cmd + /`）与 `ShortcutsHelpDialog` 挂载在 `App.vue` 顶层；工作台级快捷键绑定 `RoomPage` `active.value` 守卫。
- **用户授权与来源**：频道 `0SJ7226KM03SQ` 消息 `#1` → `#3` → `#5`（SpecFlow 记录与拆分）→ `#7`（提出设备菜单 `↑ / ↓` 选行、询问 `Ctrl+J`/`Ctrl+Shift+J`、新增设置页快捷键管理：修改/重置/取消）→ `#8`（确认 2 处避坑调整纳入考虑）→ `#10`（明确「接受分析结果，拉起 agy+hydrogen 成员完成任务，本会话负责统筹协作验收」）。意图与总计划 `rev2` 均已获接受并标记 `Accepted`，正式进入实施阶段。
