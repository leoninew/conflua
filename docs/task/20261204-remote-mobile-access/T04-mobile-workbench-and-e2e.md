# Task / 子任务 T04：mobile-workbench-and-e2e

最后修改时间: 2026-12-04 23:59:30

## Review status / 审查状态

Draft

## Parent and scope / 父任务与范围

- **总意图与权威总计划**：[意图](../../intent/20261204-remote-mobile-access.md)、[总计划 R1](../../plan/20261204-remote-mobile-access.md) `T04`。
- **交付与验收**：在 `T02` 与 `T03` 之上完成移动工作台能力裁剪（含只读 Tasks/DAG 与已归档频道只读查看）、规范图片路径与相册选图、撤销瞬时停流、弱网恢复、多实例 Store 重置以及双 PC + 真机端到端验收；覆盖 **A03–A08**。
- **工作范围与直接依赖**：
  - 直接前置任务：`T02`（PC 端远程接入与桌面集成）与 `T03`（移动外壳、双构建与 `runtimeContext.ts`）已验收交付。
  - 可写范围：`web/src/services/{api,appInfoApi,channelApi,roomApi,roomEvents,taskApi}.ts`、`web/src/domains/{channel,room}/`、`web/src/components/AppMenu.vue`、`web/src/stores/`、`web/src/i18n/`（含 `T02`/`T03` 公共文案注册收口）及对应 `web/tests/`。
- **技术方案与检查**：
  1. **服务层实例路由与错误契约接入**：
     - 将 `appInfoApi.ts`、`channelApi.ts`、`roomApi.ts`、`taskApi.ts`、`roomEvents.ts` 的实际请求地址统一接入 `runtimeContext.resolveApiUrl` / `resolveWsUrl`；保持 `messageEditorCodec.ts` 与 `messageImageUploads.ts` 对规范路径 `/api/channel/{id}/image/{imgId}` 的校验不变，同时在 `messageMarkdown.ts` 与图片预览处按当前实例地址解析图片 `src`（发送/引用/编辑仍保留原规范 Markdown）。
     - 在 `api.ts`、`roomEvents.ts` 与 `navigationActivity.ts` 接入 Gate 错误码：`grant_revoked` / `grant_missing` 立即中止事件流、停止消息头轮询并触发回退配对页；`instance_offline` 与网络中断进入可重试断线态；切回前台先查 `/access` 再补拉游标并重连 WS。
  2. **多实例 Store 生命周期重置**：
     - 消除 `stores/navigationActivity.ts` 闭包中固化的 `initializedKey` / `initialized` 静态绑定；为 `rooms`、`channels`、`navigationActivity`、`messageDrafts`、`panelPreferences`、`tasks`、`sessionModels` 提供切换实例时的清理与重载机制，取消旧实例在途请求并丢弃迟到回调；移动模式下 `memberDisplayName.ts` 消费 `/access` 提供的只读 `userDisplayName`。
  3. **统一能力表驱动工作台裁剪**：
     - 驱动 `RoomPage.vue`、`MobileRoomPicker.vue`、`RoomSwitcher.vue`、`ChannelBar.vue`、`MemberPanel.vue`、`MessageDetails.vue`、`MessageQueue.vue`、`TaskPanel.vue`、`TaskDetails.vue`、`AppMenu.vue` 及快捷键/事件处理器。
     - 隐藏并禁止触发：房间与频道增删改/归档/取消归档/清空、群组增删改、成员配置与恢复、删除/清空排队消息、任务增删改/清空、会话终端、桌面全局设置、技能/MCP 目录预载与刷新。
     - 保留并验证：活跃与已归档频道浏览、消息与投递状态查看、相册选图上传（`<input type="file" accept="image/png,image/jpeg,image/webp">` 兼容提示）与 `publicationId` 幂等重试、成员中断、只读队列、只读任务列表与只读 DAG 视图、已有消息能力标签展示。
  4. **全链路联调与真机验收**：
     - 在同一真实 Gate 上接入两台本地 PC（构造相同的 `roomId`、`channelId`、`imageId`），使用双浏览器及真机（iOS Safari、Android Chrome）逐项验证 A01–A08：扫码配对、外部 App 深链接、并发审批、图文派发、相册传图、中文输入法、Wi-Fi/蜂窝切换恢复、在线撤销活动页停流、离线撤销重连失效、A/B 实例切换零串扰、禁用项零业务请求、桌面端零回归。
  - **检查入口**：`make check`、`make test`、`cd web && pnpm build && pnpm build:mobile`、`cd gate && go test -race ./...`，并记录真机与双 PC 联调证据，交付后创建 `docs/verification/20261204-remote-mobile-access.md`。

## Handoff and reception / 交接与接收

- 分配与授权：执行登记见[总计划](../../plan/20261204-remote-mobile-access.md)；待 `T02` 与 `T03` 验收交付后派发。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`，待登记所用 `T02` 与 `T03` 交付版本。
- 回报位置与渠道：回报写入本文件「进展与交付」并在频道 `0SDZVDPWM030V` 定向回报主责 `架构（0SDZVJ3KM00S2）`。
- 接收记录：待派发。

## Progress and submission / 进展与交付

- 进展与阻塞：待实施。
- 交付：待实施。
- 版本和证据：待记录双 PC + 真机（iOS Safari / Android Chrome）验收证据、请求白名单审计记录与桌面回归结果。
- 检查和验收：待记录全量后端、前端双构建与 Gate 测试输出。
- 风险与未完成项：待核对。
