# Intent / 意图：CLI/MCP 命令面自洽与完整性

最后修改时间: 2026-11-25 09:25:00

## Review status / 审查状态

Accepted

## Background / 背景

Conflua 已具备聊天室、频道、话题、成员、Codex 共享 daemon 会话、消息和投递的 HTTP 能力，也已实现按指定模型创建会话并加入频道。但 CLI、MCP 和 skill 只覆盖了其中一部分，导致同一工作流在不同入口不可发现、不可完成，或在后端返回错误后才暴露参数问题。

## Goals / 目标

- 让 CLI 和共享 client 覆盖本轮确定的 HTTP 资源生命周期、成员控制、角色、消息活动/更新/队列和必要媒体能力。
- 让 MCP 工具与 CLI/client 保持同一命名、作用域、错误和未知结果语义。
- 修正 room/channel 作用域命名误导，并在 publish 前校验至少一个 topic 或 mention。
- 让 skill 提供可执行的完整工作流和命令矩阵，明确历史投递、活动、队列和未知写入结果的区别。

## Non-goals / 非目标

- 本轮不实现 Codex attach/reconnect。
- 不改变 HTTP 后端业务契约、数据库结构或前端交互。
- 不自动重试未知写入结果，不清理既有真实创建的 session/member。

## User stories / scenarios / 用户故事 / 场景

- 用户可以使用 CLI 或 MCP 创建、查看、更新、归档/删除房间与频道，并激活话题。
- 用户可以发现和维护 member role，创建成员后中断成员、查询模型目录并切换后续模型。
- 用户可以读取 activity、批量消息更新、按 message 删除队列，发布前得到稳定的本地目标校验。
- 用户可以用同一套命令从 catalog/context 定位成员和消息，再完成 publish、delivery/queue 核对。
- 用户可以通过 CLI/MCP 上传图片并取得可发布的 URL/Markdown；读取图片遵循服务生成 URL。

## Acceptance criteria / 验收标准

- A01：共享 client 和 CLI 覆盖本轮纳入范围的 HTTP 路由，所有频道资源要求显式 `channel_id`。
- A02：MCP 注册与 client/CLI 能力一致；全局角色/模板工具不会错误要求频道上下文，频道资源不会隐式猜频道。
- A03：room/channel 命令名称和实际作用域一致；`message publish` 在没有 topic 和 mention 时不发 HTTP 请求并返回稳定错误。
- A04：member interrupt/model、member-role CRUD/activation、topic activation、room/channel update/delete/clear 可通过 CLI/MCP 完成。
- A05：activity、message updates、queue 按 message 删除、image upload/read 的入口和响应语义可发现且可测试。
- A06：skill 命令矩阵与完整工作流说明未知写入结果、publication_id、队列/历史投递区别，明确 attach/reconnect 不在本轮。
- A07：定向单元测试、mypy、Ruff、格式检查和现有测试通过；验证记录反映实际范围、风险和未完成项。

## Workload assessment / 工作量评估

这是跨 client、Click、MCP、skill 文档和测试的中等复杂度接口一致性变更。HTTP 路由已经存在，主要风险是路径/请求体/作用域和 MCP 动态签名不一致，以及 multipart 图片上传不同于 JSON 请求。共享 `ConfluaClient`、CLI 注册和 MCP 工具表存在写入耦合，采用主会话串行实施并拆成四个可独立审查的 task。

结论：建立 task。T01 先完成共享 client 与资源生命周期；T02 补成员控制和角色；T03 补消息投递与媒体；T04 最后统一 MCP、skill、测试和集成验收。

## Candidate tasks and dependencies / 候选子任务与依赖

- T01：资源生命周期与作用域命名。输入现有 HTTP room/channel/topic 路由；输出 client/CLI 的 room/channel/topic 管理和前置校验，验收 A01、A03、A04。
- T02：成员控制与角色。依赖 T01 的 client/作用域约定；输出 interrupt/model/role CRUD/activation，验收 A04。
- T03：消息操作与媒体。依赖 T01 的 client/频道路径；输出 activity、updates、queue delete、image upload/read，验收 A03、A05。
- T04：MCP、skill 和集成检查。依赖 T01-T03 的 client 方法和稳定错误；输出工具注册、文档矩阵、测试和验证记录，验收 A02、A06、A07。

## Open questions / 待定问题

暂无需要用户确认的未决事项。图片 CLI/MCP 采用本地路径上传并返回服务的 `UploadedImage` JSON；图片读取通过返回的 URL，不把二进制内容塞入 MCP JSON。

## Decisions / 决策

- 频道资源继续要求显式 `--channel-id`/`channel_id`，不从默认频道、消息或最近选择推断。
- `room get` 和 `room metadata` 保留兼容别名，但改为明确的 channel snapshot/metadata 命名入口，避免文案继续声称读取无频道的房间资源。
- MCP 全局资源采用明确白名单；角色和模板是服务级资源，不绑定频道。
- `message publish` 目标校验放在 client 层，保证 CLI、MCP 和未来调用者一致。

## Risks / assumptions / 风险 / 假设

- 不同 Codex daemon 版本仍可能使成员状态变为 unknown；本轮只保留可诊断提示，不实现 attach/reconnect。
- 图片上传需要 multipart 请求，与现有 JSON `request` 需要独立但复用同一错误模型的实现。
- 删除/清空是破坏性操作，CLI/MCP 只映射已有 HTTP 语义，不增加隐式确认或自动重试。

## User review notes / 用户审查记录

- 2026-11-25：用户消息 `0SB3Q0YH002H7`（seq 680）明确采纳整体评估，授权补齐 CLI/MCP、修复问题，并明确 Codex attach/reconnect 暂不处理。
