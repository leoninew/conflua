# Task / 子任务 T04：Web 默认组合

最后修改时间: 2026-11-26 10:46:48

## 审查状态

Accepted

## 统一添加成员修正

2026-11-26：Web 的新建成员表单仍区分新会话和已有会话的选择，但两者都提交一次 `POST .../member/add`；前端不再先调用 `POST /session`，也不再调用按 session ID 拼接的临时成员路由。新建会话只提交模型，服务端按频道目录创建并绑定；已有会话只提交 ID。

`T04-20261126-main-02` 静态交付由主责复审接受：收到 `member_add_failed` 的已创建会话 ID 后仍保留原表单，重试通过同一入口按已有会话提交；不显示查询会话的停滞流程。现有 Tabs、列表、模型按需加载及缓存不变。编辑只改名称并展示绑定，不展示解绑/替换。Web typecheck、lint、format 通过；浏览器和真实会话未演练。

## 统一移除成员修正

2026-11-26：主责接收并交付 `T04-20261126-main-03`，修订 3，沿用当前主目录及 T01 组合契约。Web 移除改为一次 `POST .../member/{id}/remove`，发送 `closeSession` 和确认时看到的 `expectedSessionId`。成功按 close 回执显示结果；partial 时用错误中的 `member.metadata` 同步列表，保留现有会话查询入口并阻止重复移除。默认关闭、保留选择和跨频道绑定预览不变；删除 Web 不再使用的原子 delete/close 包装函数。

Cygwin `make check` 的 Web typecheck、lint、format 通过；未运行浏览器、单元/集成测试或真实 daemon。无范围偏差，交付为当前主工作区差异。

## 父任务与权威记录

- 总意图：[20261125-member-session-operations](../../intent/20261125-member-session-operations.md)。
- 权威总计划：[20261125-member-session-operations](../../plan/20261125-member-session-operations.md)；任务 ID：T04。
- 方案修订：3。

## 交接依据

- 本次执行与授权来源：总计划 T04 行，用户要求主责自行推进，不再派发。
- 前置版本：T01 accepted 的服务端成员/会话契约和错误影响数据。
- 代码工作区与基线：`D:/SourceCodes/mywork/conflua`。
- 回报方式：默认在执行会话输出可复制摘要，由主会话审查。

## 目标与验收

- Web 新建成员默认创建并绑定新 Codex 会话，也能选择已有会话或暂不绑定，覆盖 A07。
- Web 编辑成员只修改名称，不提供直接换绑；换会话通过解绑、绑定两个明确动作完成，失败时展示成员当前未绑定或仍绑定旧会话的实际状态。
- Web 删除成员默认关闭其会话，但提供保留会话/仅删除成员的明确选择；跨频道绑定时显示影响并要求确认或阻止。

## 输入与可开始条件

- 依赖 T01 accepted 的 HTTP 请求/响应和 close 影响契约；需核对当前 `RoomSetupDialog`、`MemberEditDialog`、`RoomDeleteDialog` 和 `RoomPage` 的组合路径。
- 方案接受、分配登记和前置版本可访问后开始。

## 范围与文件

- 修改范围为 `web/src/domains/room/RoomSetupDialog.vue`、`MemberEditDialog.vue`、`RoomDeleteDialog.vue`、`RoomPage.vue`、`web/src/services/roomApi.ts`、相关 store 和 i18n。
- 不在 Web 复制会话唯一性、关闭影响或未知结果判断；不修改后端/CLI/MCP。

## 局部技术设计

- 成员编辑 payload 继续只发送名称。换绑交互必须调用 unbind 和 bind 两个服务端动作，不把两步包装成一次原子更新。
- 新建成员流程将“创建会话、创建成员、绑定成员”作为可恢复步骤；任一步 unknown 都展示可查询 ID，不重复创建。
- 删除流程将成员删除和 session close 分成两个请求，默认组合执行；成员删除成功而 close unknown 时明确保留 session ID 和恢复入口。
- 关闭前从服务端返回的跨频道绑定列表渲染影响，不从当前频道 snapshot 猜测。

## 实施安排

1. 扩展 Web API client 类型和成员表单状态。
2. 接入新建成员默认组合、已有 session 选择和解绑后绑定。
3. 接入删除成员的 close/keep 选择、影响提示和 partial/unknown 状态。
4. 运行 Web typecheck、lint 和 format，核对表单操作与发送的请求。

## 检查与交付

- 记录新建、已有会话、未绑定成员、解绑后绑定失败、删除关闭/保留、跨频道影响和结果未知的实际处理。
- 交付记录提供实际请求顺序、失败恢复行为、未覆盖的浏览器端到端项及 T05 集成注意事项。

## 风险

- 两步或三步组合无法与外部 daemon/SQLite 构成跨系统事务；UI 必须保留可恢复 ID。
- “删除成员”与“关闭会话”若使用一个确认按钮但失败路径不透明，会误导用户以为两个动作都完成。

## 接收与进展

2026-11-25 20:51:02：主责接手 `T04-20261125-main-01`，方案修订 1，基线 `6b96615` 及已接受的 T01 工作区差异。授权为当前用户“自行推进，不用分派”。

## 交付与审查

2026-11-25 21:39:57：`T04-20261125-main-01` 交付待审查并由主责接受。

- 实际变更：Web 新建成员支持新建共享 daemon 会话、绑定已有会话或暂不绑定；新建路径按 session create → member create → bind 执行，已知成员/会话 ID 在部分成功时保留。
- 编辑成员只更新名称；未绑定成员可显式 bind，已绑定成员只可显式 unbind，未提供直接替换动作。无会话成员不会出现在消息收件人选择中。
- 删除成员默认勾选关闭 Codex 会话；删除和 close 为两个请求，关闭前展示服务端跨频道绑定，close rejected/unknown 会保留会话 ID 和查询入口。用户取消关闭时只删除成员。
- 检查：Web `typecheck`、`lint`、`format` 均通过；回执类型校验和 API 路由已核对。
- 未运行：浏览器交互、单元/集成测试、真实 daemon 和开发库操作。
