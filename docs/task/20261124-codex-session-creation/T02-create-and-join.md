# Task / 子任务 T02：服务端创建 Codex 会话并加入频道

最后修改时间: 2026-11-25 00:41:29

## 审查状态

Accepted

## 父任务与权威记录

- 总意图：[20261124-codex-session-creation](../../intent/20261124-codex-session-creation.md)。
- 权威总计划：[20261124-codex-session-creation](../../plan/20261124-codex-session-creation.md)；任务 ID：T02。
- 方案修订：1。

## 交接依据

- 分配编号：`T02-20261125-main-01`。
- 执行者：主责会话（`0SAZC617G03KV`）。
- 接收时间：2026-11-25 00:22:14；方案修订：1。
- 前置版本：`T01-20261124-main-01` accepted；用户授权来源为消息 `0SAZJ4VH000PZ`（seq 673）。

## 目标与验收

- 增加频道作用域的创建并入会 HTTP 用例，成功返回新 session/member 身份；覆盖 A03、A06。
- 在写入成员前校验 room/channel、目录、模型请求和 topic 订阅；已有 `member add` 不受影响。
- 创建成功但本地成员写入失败时，返回可恢复的 session ID 和稳定错误，不删除或重新创建 Codex thread。

## 输入与可开始条件

- 依赖 T01 的 `SessionDriver.start` 或等价中立接口及其响应/异常契约。
- 需读取现有频道工作目录解析、`MemberService.add`、`CreateMember/CreatedMember`、事务边界和 HTTP 错误处理。

## 范围与文件

- 允许修改 `src/conflua/application/dto/members.py`、`src/conflua/application/members/service.py`、`src/conflua/interfaces/http/rooms/routes.py`、相关依赖和应用/HTTP 测试。
- 如需共享 DTO，保持字段使用当前 snake_case/Pydantic alias 规则；不修改 migration、前端和 CLI 实现。

## 局部技术设计

- 新请求至少包含 `model`、可选 `cwd`、成员 `name` 和 `topic_ids`；未传 `cwd` 时取目标频道工作目录，传入时必须规范化后精确匹配。
- 外部 `thread/start` 不在 SQLite 事务内执行；成功后短事务复核会话唯一性、频道资源和成员规则，再保存 Session/Member。
- 设计可机器判断的 partial/unknown 错误载荷，至少保留 `sessionId`（如已知）、room/channel 和恢复动作；不要把 thread 创建成功冒充成员加入成功。
- 成功响应复用现有 `CreatedMember` 结构或其兼容扩展，让下游获得 `sessionId`、`memberId`、provider、model、cwd 和频道信息。

## 实施安排

1. 增加创建请求和结果/错误 DTO。
2. 在成员应用服务中实现创建后复核和加入事务。
3. 增加 `POST /room/{room_id}/channel/{channel_id}/session` 路由及错误映射。
4. 补充应用/HTTP 契约测试，记录创建成功、模型/目录拒绝、成员冲突、写入失败和未知结果。

## 检查与交付

- 运行相关应用、HTTP 和错误契约测试，并执行定向格式/type/lint 检查。
- 交付记录必须说明 T01 版本、实际接口 JSON、部分成功/未知结果如何恢复，以及 T03/T04 可依赖的稳定字段。

## 风险

- 外部 thread 与本地 SQLite 无法组成同一事务；DB 写失败会留下未绑定 thread，这是有意保留的恢复事实。
- 目标频道使用独立 worktree 时，错误 cwd 可能导致模型在错误目录创建，必须在外部调用前拒绝。

## 接收与进展

尚无接收记录。

## 交付与审查

2026-11-25 00:22:14：当前分配 `T02-20261125-main-01` 提交并接受。

- 实际变更：新增 `CreateSessionMember`/`CreatedSessionMember` DTO，`MemberService.create` 创建后复用成员加入事务，新增 `POST /room/{room_id}/channel/{channel_id}/session`；显式 cwd 与频道目录按规范化身份校验。
- 结果契约：成功返回 `sessionId`、`memberId`、`channelId`、`requestedModel`、`provider`、`model`、`cwd`；创建成功但成员写入失败返回 `session_created_not_joined`、`outcome=partial`、`sessionId` 和 `recovery=member_add`；未知创建返回 `session_create_unknown`，不自动重试。
- 检查：`pytest tests/unit/application/test_member_binding.py`、`pytest tests/integration/test_session_creation.py` 通过；全量单测 515 passed、集成测试 26 passed；mypy/Ruff/格式/空白检查通过。
- 未完成与风险：外部 Codex thread 与 SQLite 仍非原子事务；受控 E2E 已确认真实创建并入会路径，真实创建的 session/member 按约定保留。无范围偏差。
