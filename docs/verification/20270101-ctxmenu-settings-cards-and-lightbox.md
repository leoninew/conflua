# Verification / 验证：ctxmenu-settings-cards-and-lightbox

最后修改时间: 2027-01-01 23:36:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **依据文档**：`docs/intent/20270101-ctxmenu-settings-cards-and-lightbox.md`、`docs/plan/20270101-ctxmenu-settings-cards-and-lightbox.md`
- **对应频道任务**：`T11`（实现：`实现-2`，独立审查：`验收`，统筹收口：`统筹`）
- **实际改动文件（共 18 个源码/测试文件 + 计划/验证/蓝图文档）**：
  - 新增：`web/src/domains/settings/settingsCardContextMenu.ts`、`web/src/domains/workspace/monacoContextActions.ts`、`web/tests/domains/settings/settingsCardContextMenu.test.ts`、`web/tests/domains/workspace/monacoContextActions.test.ts`
  - 修改：`web/src/domains/settings/SettingsDeviceGroupCard.vue`、`web/src/domains/settings/RemoteGatewaysCard.vue`、`web/src/domains/settings/RemoteAuthGrantCard.vue`、`web/src/components/imageLightboxState.ts`、`web/src/components/ImageLightbox.vue`、`web/src/domains/workspace/WorkspaceMonacoEditor.vue`、`web/src/domains/workspace/WorkspaceDiffView.vue`、`web/src/domains/workspace/WorkspaceEditorStage.vue`、`web/src/domains/workspace/workspaceI18n.ts`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`、`web/tests/components/ImageLightbox.test.ts`、`web/tests/domains/workspace/workspaceContextMenu.test.ts`、`web/tests/domains/workspace/t04Integration.test.ts`
- **审查与返工闭环**：首轮审查（`seq:63`）检出 1 项阻断缺陷（图片灯箱打开右键菜单后点击暗色背景 `.image-lightbox-stage` 触发 `@click.self="close"` 穿透误关灯箱）与 1 项安全建议（`isSafeLightboxExternalUrl` 拦截 `/\` 伪协议相对路径）；已通过 `handleStageClick` + `suppressStageCloseClick`（消费外点关闭标记且防缩放态误拖拽）及 `/\` 拦截修复并补齐回归单测，复验通过（`seq:67`）。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01（设置页卡片右键一致） | 通过 | `settingsCardContextMenu.ts` 为已连接设备（本机/远端）、公网网关、已授权设备提供统一纯函数构造器，与既有 `...` 下拉 100% 一致；启用中网关及忙碌态严格禁用删除并加回调二次守卫；已撤销授权卡片返回空项不弹窗也不拦截默认右键；3 类卡片均订阅 `onContextMenuOpen` 关闭自有下拉并防跨卡竞争。 |
| A02（图片灯箱右键与模态协同） | 通过 | `ImageLightbox.vue` 预览图接入右键（下载 / 1:1 实际尺寸与适应窗口切换 / 安全外链打开原图，拦截 `//`、`/\\`、`javascript:`、`data:`），显式 `targetEl: null` 无蓝框且移动端零介入；`<DialogContent>` 对称接入 `@escape-key-down` / `@interact-outside` 守卫，`handleKeydown` 在菜单打开态直接返回，`.image-lightbox-stage` 通过 `handleStageClick` + `suppressStageCloseClick` 彻底杜绝点击暗色背景误关灯箱。 |
| A03（Monaco 协作快捷动作） | 通过 | `monacoContextActions.ts` 通过 `editor.addAction` 在 `9_conflua` 组注册最多 3 个只读协作动作（复制路径与行号、引用位置到聊天框、外部 IDE 打开当前行），完整保留 Monaco 内置右键且零写操作；`formatMonacoLocationReference` 兼容单行、多行、`endColumn === 1` 归并、反向选区与无行号回退，且与 `RoomPage.handleQuoteWorkspacePath` 配合不产生双重反引号；`WorkspaceMonacoEditor.vue` 与 `WorkspaceDiffView.vue`（含 `modifiedExists === false` 守卫与 Original 侧只读动作）在 props/i18n 变化及 `onBeforeUnmount` 均 100% `dispose()`，`mobile` 态跳过注册；`WorkspaceEditorStage.vue` 准确透传并转发精确 `line`/`column`。 |
| A04（门禁全绿与独立可提交） | 通过 | `workspaceI18n.ts`、`zh-CN.ts`、`en.ts` 与 `t04Integration.test.ts` 对称同步 3 个 `workspace.monaco.*` 键（零重复 fallback 表、零 intlify 告警）；前端全量 `typecheck`、`lint`、`format`、`test`（226 文件 / 1504 用例）、`build` 与 `git diff --check` 全部独立复验通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `cd web && corepack.cmd pnpm run typecheck` | 通过（`vue-tsc --build`，exit 0，独立复验） |
| `cd web && corepack.cmd pnpm run lint` | 通过（`eslint .`，exit 0，独立复验） |
| `cd web && corepack.cmd pnpm run format` | 通过（`prettier --check .`，exit 0，独立复验） |
| `cd web && corepack.cmd pnpm run test` | 通过（226/226 文件、1504/1504 用例全绿，零告警，独立复验） |
| `cd web && corepack.cmd pnpm run build` | 通过（`vite build --mode release`，4633 modules，`built in 42.68s`，exit 0，独立复验） |
| `git diff --check` | 通过（exit 0，独立复验） |

## Risks and conclusion / 风险与结论

- **未执行项说明**：本轮验证覆盖全部前端单测、组件集成测试、类型检查、Lint、格式化与 Release 构建；真实桌面 WebView2 / WKWebView 下 Monaco 右键菜单渲染与外部 IDE 按行号跳转将在终局报告中标注为真机手工复核项。
- **独立审查结论**：`验收` 成员基于真实 diff 与全量门禁复验给出 **PASS**（`seq:67`），满足 `A01`–`A04` 全部验收标准，允许独立本地提交并关单 `T11`。
