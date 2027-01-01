# Verification / 验证：ctxmenu-chat-timeline-and-search

最后修改时间: 2027-01-01 23:03:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **依据文档**：`docs/intent/20270101-ctxmenu-chat-timeline-and-search.md`、`docs/plan/20270101-ctxmenu-chat-timeline-and-search.md`
- **对应频道任务**：`T8`（实现：`实现`，独立审查：`验收`，统筹收口：`统筹`）
- **实际改动文件（共 10 个源码/测试文件 + 计划/验证/蓝图文档）**：
  - 新增：`web/src/domains/room/messageContextMenu.ts`、`web/tests/domains/room/messageContextMenu.test.ts`、`web/tests/domains/room/RoomSearchPanel.test.ts`
  - 修改：`web/src/domains/room/MemberActionMenuButton.vue`、`web/src/domains/room/MessageTimeline.vue`、`web/src/domains/room/RoomSearchPanel.vue`、`web/src/domains/room/RoomPage.vue`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`、`web/tests/domains/room/MessageTimeline.test.ts`
- **性能红线核对**：`web/src/domains/room/MessageRow.vue` 零改动，`v-memo` 依赖数组保持原样，时间线仅在 `.message-timeline-content` 容器单层 `@contextmenu` 委托。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01（精准上下文分流） | 通过 | `resolveMessageContextHit` 按 7 层优先级（消息头成员 → 卡片内同步快照非空文本选区 → `.message-code-block` → `[data-workspace-file-path]` → 安全外链 `http:`/`https:`/`mailto:` → 非隐藏 `.message-image-frame img` → 消息常规区）精准分流，兼容 `#text`/`SVGElement` 归一化；本机桌面态文件链接经 `resolveWorkspaceFileLink` + `openExternalEditorTarget` 携带行列号直达外部 IDE。 |
| A02（长消息操作可达与状态守卫） | 通过 | 在消息任意垂直位置右键可直接触发引用、复制、朗读、详情、复制链接、导出、折叠与删除；乐观消息严格禁止写/删除/导出/成员写操作；归档只读态隐藏引用与删除；剪贴板与图片下载异常统一安全捕获并提示 toast。 |
| A03（性能与搜索结果闭环） | 通过 | `MessageRow.vue` 零改动、零逐行菜单实例挂载，`MessageTimeline.vue` 容器单层委托 O(1) 定位行；`RoomSearchPanel.vue` 结果行补齐右键菜单（定位上下文 / 复制内容 / 复制链接）并接入 `RoomPage.vue` `@copy-link` 且右键不误触左键点击。 |
| A04（门禁全绿与独立可提交） | 通过 | 中英新增 13 个 `timeline.*` 键对称一致；全量前端 `typecheck`、`lint`、`format`、`test`（221 文件 / 1484 用例）、`build` 与 `git diff --check` 全部独立复验通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `cd web && corepack.cmd pnpm run typecheck` | 通过（exit 0，独立复验） |
| `cd web && corepack.cmd pnpm run lint` | 通过（exit 0，独立复验） |
| `cd web && corepack.cmd pnpm run format` | 通过（exit 0，独立复验） |
| `cd web && corepack.cmd pnpm run test` | 通过（221 文件 / 1484 用例全过，含 `messageContextMenu.test.ts` 4、`MessageTimeline.test.ts` 14、`RoomSearchPanel.test.ts` 1、`MemberActionMenuButton.test.ts` 7、`i18n.test.ts` 4） |
| `cd web && corepack.cmd pnpm run build` | 通过（exit 0，独立复验） |
| `git diff --check -- <T8 10 个文件>` | 通过（exit 0） |
| 真实浏览器跨卡片拖选与 CORS 图片下载手工实测 | 留待 Flow 3.2 终局跨端回归补充；选区归属隔离、安全协议与异常回退均已由单测锁定。 |

## Risks and conclusion / 风险与结论

- **独立审查结论**：`验收` 成员基于真实 diff 与全量门禁复验给出 **PASS**，满足 `A01`–`A04` 全部标准，允许独立本地提交并关单 `T8`。
