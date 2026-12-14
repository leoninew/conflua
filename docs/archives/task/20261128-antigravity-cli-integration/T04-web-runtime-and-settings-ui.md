# 子任务 T04：Web UI（添加成员先选运行时 + 设置页双 Agent 配置 + 文案泛化）
最后修改时间: 2026-11-28 14:15:00

## 审查状态

Accepted（随总计划修订 2 一并接受；待 T01、T03 完成及后续授权后派发）。

## 父任务与权威记录

- 总意图：[docs/intent/20261128-antigravity-cli-integration.md](../../intent/20261128-antigravity-cli-integration.md)。
- 权威总计划：`D:/SourceCodes/mywork/conflua` 下 [docs/plan/20261128-antigravity-cli-integration.md](../../plan/20261128-antigravity-cli-integration.md)；任务 ID：`T04`；方案修订：`2`。

## 目标与验收

- 改造 Web 添加成员弹窗实现“先选 `Codex` 或 `Antigravity`，再按所选运行时加载对应模型列表和已有会话列表”；以数据驱动方式在设置页新增双 Agent 路径与权限配置卡片；泛化聊天室中不必要的纯 Codex 限定文案，其余日常协作界面与交互完全保持一致。
- 验收归属：`A02`（前端部分）、`A07`（Web 部分）。
- 完成条件：添加成员切换运行时自动取消旧请求并重新加载模型/已有会话；设置页读写结构化 `preferences.agents` 校验完整；前端 typecheck / lint / format / unit tests 全通过。

## 范围与文件

- 修改范围：
  - API 与 Store：`web/src/services/preferencesApi.ts`、`web/src/stores/preferences.ts`、`web/src/services/roomApi.ts`
  - 设置页：`web/src/domains/settings/SettingsPage.vue`、新建 `web/src/domains/settings/AgentSettingsCard.vue`
  - 添加成员与详情：`web/src/domains/room/RoomSetupDialog.vue`、`web/src/domains/room/RoomPage.vue`、`web/src/domains/room/MessageDetails.vue`、`web/src/domains/room/SessionLookup.vue`
  - 国际化：`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
  - 前端单元测试
- 非目标：不在消息流、模型选择器或队列面板中向用户暴露 `turn/steer` 或 ACP steering 等底层投递实现差异；不改动后端代码。

## 输入

- 依赖 T01 accepted（结构化 `GET/PATCH /api/preferences` 的 `agents.codex` / `agents.antigravity` 契约）和 T03 accepted（`runtime` 查询参数与请求字段契约）。

## 局部技术设计

1. **统一类型与请求抽象（`roomApi.ts` / `preferencesApi.ts`）**：
   - 导出 `AgentRuntime = "codex" | "antigravity"`；
   - `fetchSessionModels(signal, runtime)` 与 `fetchSessions(roomId, channelId, runtime)` 统一携带 `params: { runtime }`，零分支重复；
   - `Preferences` 与 `PreferencesUpdate` 对齐结构化 `agents: { codex: { path, permission }, antigravity: { path, permission } }`。
2. **添加成员弹窗（`RoomSetupDialog.vue`）**：
   - 在 `mode === "member"` 中先呈现运行时单选（`Codex` / `Antigravity`），再呈现“新建会话 / 已有会话” Tabs；
   - 切换运行时统一触发 `onRuntimeChange`：中止前序 `AbortController` 请求、清空 `model` / `sessionId` 及关联校验错误、按新运行时重新请求模型与已有会话（若处于新会话已建待重试的恢复态则锁定切换）；
   - 提交 `addMember` 时在 `session` 中携带 `runtime`。
3. **数据驱动双 Agent 设置卡片（`AgentSettingsCard.vue`）**：
   - 复用既有 `SettingsCard` / `AppInput` / `AppSelect` / `AppButton` 组件，通过运行时配置描述符渲染 Codex 与 Antigravity 两个区块（路径输入框、权限下拉选择、受限档位非交互边界提示与生效说明）；
   - 表单提交走统一本地字段校验与防重入，保存结果通过 `useToastsStore` 反馈。
4. **文案泛化**：
   - 泛化 `MessageDetails.vue`、`SessionLookup.vue`、`zh-CN.ts`、`en.ts` 中面向全体成员的硬编码“Codex”文案，仅在 Codex 专属错误码保留对应说明；
   - `Delivery.submissionMethod` 扩展支持 `"prompt"`，投递阶段展示保持统一，不向用户暴露底层方式差异。

## 实施安排

1. 扩展 `preferencesApi.ts`、`stores/preferences.ts` 与 `roomApi.ts`。
2. 实现 `AgentSettingsCard.vue` 并集成至 `SettingsPage.vue`。
3. 改造 `RoomSetupDialog.vue` 与 `RoomPage.vue` 支持先选运行时再按需加载模型与已有会话。
4. 泛化 `MessageDetails.vue`、`SessionLookup.vue` 与 i18n 文案。
5. 补齐前端单测（API 参数编码、store 更新、弹窗运行时切换与校验逻辑）。

## 检查与风险

- 检查命令：`cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`。
- 风险：快速切换运行时触发的并发请求竞态，通过 `AbortController` 与当前选中 `runtime` 比对丢弃过期响应。

## 交接依据

未分配（待总计划修订 2 接受及 T01、T03 accepted 后填写）。

## 接收与进展

- 接收：未分配。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |

## 交付与审查

- 交付：无。
- 实际变更与范围偏差：无。
- 验收：无。
- 版本：无。
- 检查与修复：无。
- 未完成项与风险：无。
