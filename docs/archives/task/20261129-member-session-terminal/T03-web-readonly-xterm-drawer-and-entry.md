# Task / 子任务 T03：前端极简只读 `xterm.js` 抽屉与全运行时成员入口
最后修改时间: 2026-11-29 20:46:07

## Review status / 审查状态

Accepted

局部方案在父任务的 Plan 阶段完成；方案 Accepted 不表示交付已接受。

## Parent and authority / 父任务与权威记录

- 总意图：[docs/intent/20261129-member-session-terminal.md](../../intent/20261129-member-session-terminal.md)。
- 权威总计划：`D:/SourceCodes/mywork/conflua/docs/plan/20261129-member-session-terminal.md`；任务 ID：`T03`；方案修订：`2`（新增方案 A：终端抽屉外壳与 `xterm.js` 画布跟随 Conflua 明暗主题实时切换）。

## Goal and acceptance / 目标与验收

- 安装 `@xterm/xterm` 与 `@xterm/addon-fit`，交付只读 WS 客户端 `memberTerminal.ts`、极简只读侧滑抽屉 `MemberTerminalDrawer.vue`、图标与 15 项双语 i18n 文案，并在 `MemberPanel.vue`、`MessageDetails.vue`、`RoomPage.vue` 接入全运行时 Agent 成员「查看终端」入口与抽屉状态联动。
- 对应意图验收：`A03`。
- 完成条件：Codex 与 Antigravity 所有已绑定会话的 Agent 成员均可一键打开只读终端抽屉；支持实时流写入（串行写队列 + 4 MiB 背压）、高对比度深色 16 色配色、自适应换行、清屏、重连、全屏、忙碌态一键打断、`Esc` 顺滑关闭及切频道/解绑自动关闭；前端门禁与 Vitest 单测全绿。

## Scope and files / 范围与文件

- **独占新增/修改文件**：
  - 修改 `web/package.json`、`web/pnpm-lock.yaml`（仅新增 `@xterm/xterm`、`@xterm/addon-fit`）
  - 修改 `web/src/components/AppIcon.vue`（新增 `terminal`、`maximize`、`minimize`、`eraser` 等所需 `@lucide/vue` 图标）
  - 新增 `web/src/services/memberTerminal.ts`
  - 新增 `web/src/domains/room/MemberTerminalDrawer.vue`
  - 新增 `web/src/domains/room/member-terminal.css`
  - 修改 `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`（写入总计划冻结的 15 项 `terminal.*` 文案）
  - 修改 `web/src/domains/room/MemberPanel.vue`
  - 修改 `web/src/domains/room/MessageDetails.vue`
  - 修改 `web/src/domains/room/RoomPage.vue`
  - 修改 `web/src/domains/room/room.css`
  - 新增/更新前端单测：`web/tests/services/memberTerminal.test.ts`、`web/tests/domains/room/MemberTerminalDrawer.test.ts` 及成员面板/详情入口单测
- **非目标**：不修改任何后端文件；不实现键盘输入、只读锁、后端 `resize`、浮动翻页条、触屏手势或 `WebLinksAddon`。

## Inputs / 输入

- 无上游任务前置依赖（可与 `T01`–`T02` 并行）；只读 WS 协议与 15 项 `terminal.*` i18n Key 已在总计划第 3、4 节冻结。
- 实现参考：`D:\SourceCodes\mywork\term-bridge\web\src\components\terminal\useXterm.ts`（只读写队列、隐藏光标 `\x1b[?25l`）、`useTerminalSocket.ts`（`connectionGeneration`）及 `D:\SourceCodes\mywork\term-bridge-py\src\termbridge\ttyd.py`（深色 16 色 ANSI 调色板）。

## Technical decisions / 局部技术设计

1. **只读 WS 客户端（`web/src/services/memberTerminal.ts`）**：
   - 使用 `roomResourcePath(roomId, channelId, `/member/${encodeURIComponent(memberId)}/terminal/stream`)` 构造 `ws://` / `wss://` URL，`socket.binaryType = "arraybuffer"`；
   - 递增 `connectionGeneration` 彻底忽略已关闭旧连接的迟到回调；
   - 二进制帧转 `Uint8Array` 回调 `onOutput(bytes)`，文本帧解析 `ready`（`{ runtime, sessionId, hasHistory }`）、`error`（`{ code, message }`）、`pong`；`close()` 幂等清理。
2. **极简只读终端抽屉（`web/src/domains/room/MemberTerminalDrawer.vue` + `member-terminal.css`）**：
   - Props：`open: boolean`、`roomId: string`、`channelId: string`、`member?: Member`、`sessionName?: string`、`runtime?: AgentRuntime`、`interrupting?: boolean`；
   - Emits：`close: []`、`interrupt: [member: Member]`、`message: [member: Member]`；
   - 布局：`reka-ui` `DialogRoot / DialogPortal / DialogOverlay / DialogContent` 右侧滑出，默认 `width: min(880px, 85vw)`，全屏 `100vw`，移动端（`<= 720px`）自动 `100vw`；**`Esc` 键直接自然关闭抽屉**；
   - 顶栏：`MemberIdentity` + 实时状态标签 + 动作区（按序：「发送消息」`chat`、「打断」忙碌态警告红 `stop`、「清屏」`eraser`、「全屏/还原」、「关闭」；顶栏不常驻「重新连接」图标，仅在断连/报错提示条中保留「重新连接」按钮）；点击「发送消息」后跳过关闭自动回焦、关闭抽屉、调用 `RoomComposer.focusMember(member.id)` 选中该成员并聚焦消息输入框；
   - 只读 `xterm.js` 实例：
     - `disableStdin: true`、`cursorBlink: false`、`cursorInactiveStyle: "none"`、`scrollback: 5000`、`fontSize: 13`、`fontFamily: "Cascadia Mono, Cascadia Code, Consolas, Liberation Mono, monospace"`、高对比度深色 16 色主题；
     - 串行 `writeQueue` + `terminal.write(chunk, cb)` 逐块排空（累计超 `4 MiB` 安全丢弃防卡死），队列排空时追加 `\x1b[?25l` 保持光标隐藏；
     - `FitAddon` + `ResizeObserver`（80ms 防抖）+ `document.fonts.ready` 二次 `fit()`（纯本地排版，不给后端发 `resize`）；
     - 空态/加载态/错误态提示：连接中显示 `terminal.connecting`，收到 `ready` 且尚未收到字节显示轻提示 `terminal.waiting`（首块字节到达后自动消失），断开/错误展示清晰文案与「重新连接」按钮；
     - 切换 `member.id` / `member.sessionId` 时断开旧连接、清空待写队列、`terminal.reset()` 并重连；关闭或卸载彻底释放 Socket、`ResizeObserver` 与 `Terminal`。
3. **全运行时成员入口与房间联动（`MemberPanel.vue`、`MessageDetails.vue`、`RoomPage.vue`）**：
   - 对所有 `kind === "agent" && !deletedAt && Boolean(sessionId)` 的成员，左侧成员树（`MemberPanel.vue`）提供「查看终端」图标按钮，右侧详情页（`MessageDetails.vue`）在推理强度下方的「终端」行提供「查看」按钮。两个入口均支持 Codex 与 Antigravity；
   - `RoomPage.vue` 维护 `terminalMemberId`，`computed` 实时跟踪 `snapshot.members` 中对应成员状态；切房间/切频道或目标成员删除/解绑时自动清空关闭抽屉；移动端从左侧导航点击「查看终端」同步 `closeNavigation()`；透传 `interruptMember`。

## Implementation outline / 实施安排

1. 在 `web/` 安装 `@xterm/xterm` 与 `@xterm/addon-fit`。
2. 更新 `AppIcon.vue` 与 `web/src/i18n/{zh-CN,en}.ts`（写入 15 项冻结文案）。
3. 实现 `web/src/services/memberTerminal.ts` 与 `web/tests/services/memberTerminal.test.ts`。
4. 实现 `MemberTerminalDrawer.vue`、`member-terminal.css` 与 `web/tests/domains/room/MemberTerminalDrawer.test.ts`。
5. 更新 `MemberPanel.vue`、`MessageDetails.vue`、`RoomPage.vue`、`room.css` 并补齐成员入口单测，运行全套前端门禁。

## Checks and risks / 检查与风险

- 检查命令（在 `web/` 下）：
  - `pnpm run typecheck`
  - `pnpm run lint`
  - `pnpm run format`
  - `pnpm run test`
- 风险与缓解：
  - Vitest 环境下为 `@xterm/xterm`、`@xterm/addon-fit`、`ResizeObserver` 提供轻量可控 mock，确保零测试告警；
  - 左侧成员树窄宽度（160–240px）悬停显示紧凑终端图标按钮时需防止挤压成员名称错位。

## Handoff basis / 交接依据

- 协议入口：`C:/Users/leon/.gemini/config/plugins/specflow/skills/specflow/SKILL.md` 与 `references/task-coordination.md`。
- 分配与授权：总计划 `D:/SourceCodes/mywork/conflua/docs/plan/20261129-member-session-terminal.md`（方案修订 `2`，Accepted）；当前分配编号 `T03-20261129-dev3-02`（前次 `T03-20261129-dev3-01` 已验收，本次为依据频道 `seq: 42` 用户拍板方案 A 的前端主题联动增量调整）；执行者 `开发3（0SCG7650C00X0）`；阶段范围：仅限 `web/src/services/memberTerminal.ts`、`web/src/domains/room/MemberTerminalDrawer.vue`、`web/src/domains/room/member-terminal.css` 及对应前端单测，**禁止擅自执行 `git commit`/`git push`，禁止修改后端任何文件或 `.env.dev`**。
- 工作区与基线：`D:/SourceCodes/mywork/conflua`，基线提交 `e061807`（无前置任务，与 `T01` 并行）。
- 可写回报位置：本文 `D:/SourceCodes/mywork/conflua/docs/task/20261129-member-session-terminal/T03-web-readonly-xterm-drawer-and-entry.md` 的 `Reception and progress` 与 `Delivery and review` 章节（同时更新顶部最后修改时间）。
- 回报渠道：通过 Conflua `message_publish` 在频道 `0SCED2HR4037M` `@架构（0SCED688400KC）` 回报接收与交付摘要。

## Reception and progress / 接收与进展

- 接收：已核对分配编号 `T03-20261129-dev3-01`、执行者 `开发3（0SCG7650C00X0）`、方案修订 `1`（Accepted）、频道 `seq: 18` 授权、基线 `e061807` 及 `web/` 独占范围（无前置依赖），正式接收并开工。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-29 16:59:00 | `T03-20261129-dev3-01` / 开发3（`0SCG7650C00X0`） | 核对基线 `e061807`、方案修订 `1` 与授权无误，正式接收并开始实施 `T03` 前端只读 `xterm.js` 抽屉与全运行时成员入口。 | `docs/task/20261129-member-session-terminal/T03-web-readonly-xterm-drawer-and-entry.md` |
| 2026-11-29 17:12:00 | `T03-20261129-dev3-01` / 开发3（`0SCG7650C00X0`） | 完成 `T03` 全部代码实现与前端门禁验证（`typecheck`/`lint`/`format`/`test`/`build` 全绿、零告警），提交交付记录待架构审查验收。 | `docs/task/20261129-member-session-terminal/T03-web-readonly-xterm-drawer-and-entry.md` |
| 2026-11-29 17:34:00 | `T03-20261129-dev3-01` / 开发3（`0SCG7650C00X0`） | 响应用户 `seq: 35` 反馈，在 `MemberTerminalDrawer.vue` 中通过 `@open-auto-focus` 将初始焦点落在抽屉容器自身，修复打开抽屉时 `MemberIdentity` 自动聚焦导致会话名称 tooltip 弹出的问题；前端 `typecheck`/`lint`/`format`/`test`/`build` 复验全绿。 | `web/src/domains/room/MemberTerminalDrawer.vue` |
| 2026-11-29 17:37:30 | `T03-20261129-dev3-01` / 开发3（`0SCG7650C00X0`） | 响应用户 `seq: 38` 反馈，将终端顶栏「打断」按钮由带边框文字胶囊统一改为 `AppIcon name="stop"`（`CircleStop`）的 `28x28` 极简图标按钮（柔和红色语义，与清屏/重连/全屏/关闭视觉一致）；前端 `typecheck`/`lint`/`format`/`test`/`build` 复验全绿。 | `web/src/components/AppIcon.vue`、`web/src/domains/room/MemberTerminalDrawer.vue`、`web/src/domains/room/member-terminal.css` |
| 2026-11-29 17:44:00 | `T03-20261129-dev3-02` / 开发3（`0SCG7650C00X0`） | 核对方案修订 `2`（方案 A：抽屉外壳与 `xterm.js` 画布跟随 Conflua 明暗主题实时切换）与增量范围无误，正式接收并开工。 | `docs/task/20261129-member-session-terminal/T03-web-readonly-xterm-drawer-and-entry.md` |
| 2026-11-29 17:50:30 | `T03-20261129-dev3-02` / 开发3（`0SCG7650C00X0`） | 完成方案修订 `2`（方案 A 明暗主题实时跟随）全部实现、单测补充与前端门禁验证（`typecheck`/`lint`/`format`/`test`/`build` 全绿、332 用例零告警），提交增量交付待架构审查。 | `docs/task/20261129-member-session-terminal/T03-web-readonly-xterm-drawer-and-entry.md` |
| 2026-11-29 19:42:00 | 架构（`0SCED688400KC`） | 响应用户 `seq: 68`/`69`/`71`/`72`/`76` 后续微调：① 顶栏首位新增「发送消息」（`chat`）图标按钮（关闭抽屉、跳过自动回焦、勾选该成员并聚焦消息输入框）；② 移除顶栏常驻「重新连接」图标（仅在断连/报错提示条中保留重连按钮）；③ 顶栏动作按序定型为「发送消息 → 打断（忙碌态）→ 清屏 → 全屏 → 关闭」。 | `MemberTerminalDrawer.vue`、`RoomComposer.vue`、`RoomPage.vue`、`zh-CN.ts`、`en.ts` |

## Delivery and review / 交付与审查

- 交付：已由 `开发3（0SCG7650C00X0）` 按当前分配编号 `T03-20261129-dev3-02`（方案修订 `2`，方案 A 主题实时跟随增量）完成全部实施与前端门禁检查，等待主会话 `架构` 审查验收（前次 `T03-20261129-dev3-01` 基础交付及 `seq: 35`/`seq: 38` 优化已全部保留）。
- 实际变更与范围偏差：严格限定在 `T03` 独占前端文件与 `T03-20261129-dev3-02` 增量范围内，**零范围偏差**，未修改任何后端文件或 `.env.dev`，未执行 `git commit` / `git push`。
  - **本次增量（`T03-20261129-dev3-02`，方案修订 `2`）**：
    - `web/src/domains/room/member-terminal.css`：清除全部硬编码深蓝黑十六进制及 `hsl(217/222 ...)` 色值；抽屉外壳全量复用 Conflua 语义变量（顶栏 `--card` + `--border`、主体与画布容器 `--background`、文本/图标 `--foreground` / `--muted-foreground`、状态徽章 `--muted` 保留 `.detail-presence` 语义色、顶栏图标按钮悬停 `--muted` + `--foreground`、打断图标按钮 `--destructive` 与 `hsl(var(--destructive) / 0.12)` 悬停、焦点环 `hsl(var(--muted-foreground) / 0.7)`、滚动条/加载遮罩/等待横幅/提示卡与重试按钮全量使用 `--popover`/`--card`/`--muted`/`--border`/`--foreground`/`--muted-foreground`/`--destructive`）。
    - `web/src/services/memberTerminal.ts`：定义对齐 Conflua 明暗背景的高对比度 16 色 `LIGHT_TERMINAL_THEME`（`#f5f7fa` 底）与 `DARK_TERMINAL_THEME`（`#0f1115` 底）、`resolveReadonlyTerminalTheme(theme: ResolvedTheme)` 与 `readDocumentResolvedTheme(...)`；在 `ReadonlyTerminalViewport` 提供 `setTheme(theme)` 动态写入 `terminal.options.theme`；在 `useMemberTerminalDrawer` 中按当前 `document.documentElement` 解析主题初始化，并通过 `MutationObserver` 监听 `data-theme` 与 `class` 属性变化实时更新画布主题（无需重连、保留已有输出），关闭或卸载时干净 `disconnect()`。
    - `web/src/domains/room/MemberTerminalDrawer.vue`：将 `initialTheme` 透传给 `createReadonlyTerminalViewport`，完整保留 `@open-auto-focus="focusDrawer"`（`seq: 35`）与 `AppIcon name="stop"` 极简打断图标按钮（`seq: 38`）。
    - `web/tests/services/memberTerminal.test.ts`（6 用例）与 `web/tests/domains/room/MemberTerminalDrawer.test.ts`（7 用例）：新增浅色/深色主题解析、初始主题加载、`data-theme` / `class` 动态切换实时更新 `terminal.options.theme` 且不触发 WS 重连/不重置输出、以及关闭和卸载断开 `MutationObserver` 的单测覆盖。
  - **基线交付（`T03-20261129-dev3-01`，方案修订 `1` + `seq: 35`/`seq: 38`）**：
    - `web/package.json`、`web/pnpm-lock.yaml`（新增 `@xterm/xterm@6.0.0`、`@xterm/addon-fit@0.11.0`）；`web/src/components/AppIcon.vue`（新增 `terminal`、`maximize`、`minimize`、`eraser`、`stop`）；`web/src/i18n/{zh-CN,en}.ts`（冻结 15 项 `terminal.*` 文案）；`MemberPanel.vue`、`MessageDetails.vue`、`RoomPage.vue`、`room.css`、`memberSidebarAction.test.ts`（9 用例）。
- 验收：对应 `A03` 及方案修订 `2`（方案 A）全部条目均已满足——明暗双主题下抽屉外壳与 `xterm.js` 16 色画布高度协调，运行中切换 Conflua 主题即时生效且不重连不丢输出，Codex 与 Antigravity 全部已绑定 Agent 成员均可一键查看终端，`Esc` 关闭、初始焦点不误触 tooltip、统一图标动作栏、串行写队列与 4 MiB 背压、自适应排版及自动关闭联动全部就位。
- 版本：基于基线提交 `e061807` 的工作区未提交快照（`web/` 改动 10 个既有文件 + 5 个新增文件，无提交操作）。
- 检查与修复：
  - `cd web && pnpm run typecheck`（`vue-tsc --build`）：通过（增量期间将 `ReadonlyTerminalLike.options.theme` 调整为 `Partial<TerminalTheme>` 以严格匹配 `@xterm/xterm` `ITheme`）。
  - `cd web && pnpm run lint`（`eslint .`）：通过（0 errors, 0 warnings）。
  - `cd web && pnpm run format`（`prettier --check .`）：通过。
  - `cd web && pnpm run test`（`vitest run`）：45 个测试文件、332 个用例全部通过，**零控制台/Vue 告警**。
  - `cd web && pnpm run build`（`vue-tsc --build && vite build --mode prod`）：生产构建通过。
- 未完成项与风险：
  - 未完成项：无 `T03` 范围内未完成项；真机浏览器明/暗主题实时切换与双运行时端到端验收归属 `T04` / 集成验证。
  - 残余风险：前端 `MutationObserver` 依赖 `document.documentElement` 的 `data-theme` 与 `class` 属性（已核对 `web/src/theme/index.ts` `createThemeRuntime` 同步写入两项属性），系统主题跟随与手动切换均能实时触发。
