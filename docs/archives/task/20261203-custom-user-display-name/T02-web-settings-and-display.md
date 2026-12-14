# Task / 子任务 T02：web-settings-and-display

最后修改时间: 2026-12-03 16:42:00

## Review status / 审查状态

Accepted（总计划授权覆盖本任务）

## Parent and scope / 父任务与范围

- 总意图与权威总计划：[意图](../../intent/20261203-custom-user-display-name.md)、[总计划](../../plan/20261203-custom-user-display-name.md)（T02，频道任务 `T3` / `0SDRYBYYW01DG`）。
- 交付与验收：交付 Web「设置」页用户显示名称配置与房间 UI 全量展示替换，对应意图 A03、A04、A05。
- 工作范围与直接依赖：
  - 可写文件：`web/src/services/preferencesApi.ts`、`web/src/stores/preferences.ts`、`web/src/domains/settings/`、`web/src/domains/room/memberDisplayName.ts`、`web/src/domains/room/MemberIdentity.vue`、`web/src/domains/room/MemberPanel.vue`、`web/src/domains/room/MemberRecipientButton.vue`、`web/src/domains/room/MessageTimeline.vue`、`web/src/domains/room/RoomComposer.vue`、`web/src/domains/room/MessageDetails.vue`、`web/src/domains/room/TaskPanel.vue`、`web/src/domains/room/TaskDetails.vue`、`web/src/domains/room/TaskEditDialog.vue`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts` 及 `web/tests/` 对应单测。
  - 禁止修改：`src/`、`tests/`、`migrations/`、消息正文渲染逻辑与 `@` 接收人路由逻辑。
  - 直接依赖：T01（依赖 `/api/preferences` 的 `userName` 字段、清空及长度/字符校验规则）。
- 技术方案与检查：
  1. `preferencesApi.ts` 与 `stores/preferences.ts` 接入 `userName`，实现 `saveUserName(name: string)`（strip 后提交，支持 `""` 清空恢复默认，包含网络/超时后的回查确认）。
  2. 在 `SettingsPage.vue` 增加用户显示名称设置卡片，使用 `AppInput`、清空与保存按钮，并提供字段错误与保存反馈。原始输入先检查 C0 控制字符，再去除首尾空白并按 Unicode 码点校验 80 的上限。原生 `maxlength` 按 UTF-16 代码单元计数，会提前截断含部分 emoji 的合法名称。
  3. 统一房间 UI 的人类成员名称。配置非空时使用 `preferences.userName`，为空时回退 `t("member.you")`。消息详情经 `MemberRecipientButton.vue` 及 `MemberIdentity.vue` 统一可见名称与无障碍标签。任务列表、详情与指派选择器也复用同一规则。
  4. 补充中英文文案，新增或更新名称校验、`preferences` store 和 `memberDisplayName` 回归。通过项目锁定的 pnpm 运行 Web 类型检查、lint、格式检查、Vitest 和生产构建。

## Handoff and reception / 交接与接收

- 分配与授权：`前端开发`（`0SDHV10JC01Y7`）于频道消息 `seq:126` 接到派发，依据用户授权 `seq:124`。
- 工作区与基线：`D:/SourceCodes/mywork/conflua`，`develop@5c6280c`。后端于 `seq:129` 确认冻结契约，连接验收依赖频道 `T2`。
- 回报位置与渠道：在本文件登记交付，引用 `seq:126` 向主责架构回报。
- 接收记录：已核对基线、工作范围与接口，频道 `T3` 进入实施。

## Progress and submission / 进展与交付

- Web 实现已交付，等待架构验收。设置页支持编辑、保存和清空，PATCH 超时或网络错误后回查保存结果。成员、消息、回复和任务展示即时采用配置名称，发送与指派继续使用原成员 ID，正文原样展示。
- 派发基线为 `develop@5c6280c`。最终 Web 门禁运行于 `develop@5a6bb30` 加 T01/T02 共享工作区变更。T02 交付保持未提交。
- 按 `seq:141` 重跑 Web 全量门禁。`typecheck`、`lint`、`format`、`test`、`build` 全部通过。Vitest 为 57 个测试文件、429 项通过。本轮门禁期间前端测试无需修改。
- Edge 使用生产构建连接真实 FastAPI 应用、临时 SQLite 和开发模式偏好文件。通过消息夹具验证控制字符及长度校验、实际 PATCH 保存与清空、请求值去除首尾空白、成员和作者名称、正文与回复、任务详情及指派选择器、英文默认名回退与指派 ID。联调使用模拟的 Agent 模型列表，未运行 Agent 投递。
- Vite 构建仍提示主 JS chunk 超过 500 kB，退出码为 0。
