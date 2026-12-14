# Intent / 意图：member-bound-channels

最后修改时间: 2026-12-14 17:50:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- Conflua 中同一个底层 Agent 会话（`session_id`）可以在同工作目录的多个活跃频道中重复绑定。
- 目前右侧「成员详情」面板仅展示成员基础信息与运行时会话信息，缺少该成员（会话）当前已绑定的频道列表，用户在查看或管理跨频道共享成员时无法直观判断该成员还加入了哪些频道，也不能直接跳转。
- 本次目标是在聊天室右侧成员详情面板新增独立的第三区块展示成员绑定的活跃频道列表，同时扩展元数据响应格式并补齐跨频道绑定变更事件，做到**零额外请求、无前端 hack、沿用既有显示风格与交互规范**。

## Scope / 范围

- **包含**：
  - 后端：扩展 `SessionChannel`（补齐 `isDefault`、`workspaceKind`），在 `RoomMetadata.sessions` 返回项（`RoomSession`）随元数据下发 `joinedChannels`；复用到 `MemberSessionService.candidates`；在 `save_room_state` 中补齐跨频道会话绑定变更事件广播。
  - 前端：在 `MessageDetails.vue` 成员详情中新增独立第三区块「已加入频道」，展示该会话绑定的活跃频道列表（图标、名称、当前频道标识、点击其他频道切换、归档只读态空状态处理）；顺带在 `MemberExistingSessionTab.vue` 复用默认频道国际化显示。
  - 测试：补齐后端元数据/事件单测与前端成员绑定频道解析及组件单测。
- **不包含**：
  - 不在左侧成员树 Tooltip（`MemberTreeTooltip.vue`）中追加频道列表。
  - 不改变现有频道绑定准入规则（同工作目录、同频道唯一会话）及归档/删除保护逻辑。
  - 不新增独立 HTTP 端点或额外轮询请求。

## Acceptance criteria / 验收标准

- A01：`GET .../channel/{channelId}`（房间快照）、`GET .../metadata` 与成员写操作返回的 `metadata.sessions` 每项包含 `joinedChannels`（仅统计同房间活跃非归档频道，含 `id`、`name`、`isDefault`、`workspaceKind`，按默认频道优先 → 创建时间 → ID 排序），打开或切换成员详情不额外发请求。
- A02：同房间另一频道新增/绑定/解绑/删除/迁移共享同一 `session_id` 的成员时，当前频道会收到 `session` 事件并随现有事件流自动刷新元数据，右侧成员详情中的频道列表同步更新。
- A03：右侧成员详情在选中已绑定会话的智能体成员时，在运行时会话信息下方以独立第三区块「已加入频道」展示绑定频道列表，沿用 `.message-detail-section` 分隔与字号体系；当前频道标示「当前」，其他频道以 `.detail-action-link` 样式展示且点击可切换至对应频道。
- A04：人类成员与未绑定会话的智能体成员不展示该区块；在归档频道只读态查看成员时，仅展示仍处于活跃状态的绑定频道，若无则展示空态提示。
- A05：默认频道按当前语言本地化展示（`默认频道` / `General`），超长频道名单行省略并支持悬浮查看完整名称，且沿用左侧频道栏排序优先。

## Workload and decomposition / 工作量与拆分

- 涉及后端 DTO/持久化聚合/事件广播与前端成员详情展示，改动边界清晰、总文件数少、共享同一 DTO 契约，适合单一计划连续实施并在频道任务 T1 统一追踪，无需拆分多子任务。

## Questions and decisions / 未决问题与决定

- **展示位置**：用户于频道 `0SHAYW21M005G` 消息 `#5` 明确选择「独立第三区块」，并授权按 SpecFlow 记录任务后直接实施。
- **归档频道处理**：归档频道已脱离活跃绑定集合，列表仅展示活跃频道；归档只读视角下若无活跃绑定则展示空态文案。

## Risks and review / 风险与审查记录

- **兼容性风险**：`SessionChannel` 新增 `is_default`（默认 `False`）与 `workspace_kind`（默认 `"existing"`），前端 `Session.joinedChannels` 设为可选字段，向后兼容旧缓存或旧服务端响应。
- **事件风暴风险**：`save_room_state` 仅在本次保存确实改变了活跃成员与会话绑定集合时，才向同房间其他绑定了该会话的活跃频道发 `session` 事件；单频道成员不会产生任何额外事件。
- **用户授权来源**：频道 `0SHAYW21M005G` 消息 `#3`（需求与约束）、`#4`（设计方案）、`#5`（确认独立第三区块并授权记录任务后实施）。
