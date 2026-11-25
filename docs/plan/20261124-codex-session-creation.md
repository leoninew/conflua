# 计划：创建指定模型的 Codex 共享会话并加入聊天室

最后修改时间: 2026-11-25 00:41:29

## 审查状态与依据

Accepted。依据已接受的[意图](../intent/20261124-codex-session-creation.md)与用户在 Conflua 消息 `0SAZJ4VH000PZ`（seq 673）中的实施授权，主责会话按 `T01 → T02 → T03 → T04` 执行。

## 技术设计与决策

- 在现有 `CodexDriver`/`ProxyRpc` 上增加共享 daemon 的 `thread/start` 适配。输入至少包括绝对 `cwd`、完整 `model`，输出必须由 daemon 回读确认 `thread.id`、`thread.cwd`、`thread.modelProvider`、`thread.model` 和可绑定状态。
- 高层 HTTP 入口使用目标频道作用域的 `POST /room/{room_id}/channel/{channel_id}/session`，先做频道工作目录和请求校验，再调用外部 Codex，最后在一个短 SQLite 事务内保存 Session/Member。现有 `POST /member` 继续只绑定已有会话。
- 高层 CLI 以 `member create` 表达“创建并加入”；`codex session create` 作为只创建/恢复用的低层入口。两者都返回机器可读的 session 身份；CLI 不自行解析 TUI 输出或扫描进程猜身份。
- MCP 暴露与 HTTP 相同的高层创建并入会工具，所有调用显式传 `room_id`、`channel_id`；必要的只创建工具复用同一个 driver，不把当前调用者的 thread ID 当成新会话 ID。
- skill 规定最短路径、频道工作目录默认值、结果未知时只查不重试、创建成功后绑定失败时使用返回 session ID 恢复。普通模型输出仍不自动发布到聊天室。
- 外部创建和本地成员写入不做虚假原子承诺。Codex RPC 超时/断开记为未知；如果已拿到 session ID，响应中保留该 ID，禁止自动删除或再次创建。

## 实施步骤

1. T01 固化 `thread/start` 参数映射、响应校验和异常分类，补齐 driver 协议测试。
2. T02 增加创建并入会的应用用例、请求/响应 DTO、频道 HTTP 路由和部分成功/未知结果错误契约。
3. T03 在共享 client 和 Click CLI 增加只创建及创建并入会命令，统一文本/JSON 输出和恢复提示。
4. T04 增加 MCP tool、工具说明和 `plugins/conflua/skills/conflua/SKILL.md` 的操作指引，补齐接口测试。
5. 主责会话按 T01→T02→T03→T04 审查实际差异，再进行一次受控端到端验证；不在各 task 中重复创建真实副手会话。

## 需修改文件与范围

- T01：`src/conflua/application/members/sessions.py`、`src/conflua/infrastructure/codex/driver.py`、相关 session DTO/driver 单测。
- T02：`src/conflua/application/dto/members.py`、`src/conflua/application/members/service.py`、`src/conflua/interfaces/http/rooms/routes.py`、依赖注入与 HTTP/应用测试。
- T03：`src/conflua/interfaces/client.py`、`src/conflua/interfaces/cmds/codex.py`、`src/conflua/interfaces/cmds/member.py`、CLI 测试及必要帮助文案。
- T04：`src/conflua/interfaces/mcp.py`、`plugins/conflua/skills/conflua/SKILL.md`、MCP/契约测试及必要文档。
- 不修改数据库 migration、消息投递状态机、已有会话的模型切换语义或用户现有成员数据。

## 子任务与协调

### 协调信息

- 方案修订：1。
- 权威协调根：`D:/SourceCodes/mywork/conflua`。
- 仲裁会话：当前负责 Conflua room/channel 的主责会话；本计划的任务状态由主责会话维护。
- 阶段授权：用户已授权 Implementation，范围为本计划和四个 task；允许通过 Conflua 按需协调副手。不得擅自创建真实外部 Codex 副手会话或修改运行中的外部会话，最终真实端到端验证另行受控执行。

### 任务定义表

| ID | 任务文档 | 直接前置任务与要求 | 预期交付与验收 | 意图验收归属 |
| --- | --- | --- | --- | --- |
| T01 | [共享 daemon 创建](../task/20261124-codex-session-creation/T01-shared-daemon-create.md) | 无；先冻结 thread/start 适配和 driver 结果模型。 | 可测试的共享 daemon session create 适配，完整身份/模型/目录确认和错误分类。 | A01、A02 |
| T02 | [服务端创建并入会](../task/20261124-codex-session-creation/T02-create-and-join.md) | T01 已接受，driver 能返回已确认 SessionInfo 或明确未知。 | 频道 HTTP 创建并入会用例、DTO、目录校验、部分成功恢复契约。 | A03、A06 |
| T03 | [CLI 创建流程](../task/20261124-codex-session-creation/T03-cli.md) | T02 HTTP 契约已接受；共享 client 方法命名冻结。 | `codex session create` 与 `member create` 的文本/JSON CLI 入口及测试。 | A04 |
| T04 | [MCP 与 skill](../task/20261124-codex-session-creation/T04-mcp-skill.md) | T02 已接受；T03 冻结共享 client 适配，避免接口重复实现。 | MCP 创建工具、显式频道参数、skill 最短流程和恢复规则。 | A05 |

### 执行登记表

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线 / 交付位置 | 仲裁结论 / 当前阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 主责会话（0SAZC617G03KV） | T01-20261124-main-01 | 当前工作区；交付记录见 T01 task | driver 契约、拒绝/未知分类及协议测试通过 |
| T02 | accepted | 主责会话（0SAZC617G03KV） | T02-20261125-main-01 | 当前工作区；交付记录见 T02 task | 依赖 T01 accepted；应用、HTTP、partial 恢复及集成测试通过 |
| T03 | accepted | 主责会话（0SAZC617G03KV） | T03-20261125-main-01 | 当前工作区；交付记录见 T03 task | 依赖 T02 accepted；CLI/client 文本、JSON 和频道参数测试通过 |
| T04 | accepted | 主责会话（0SAZC617G03KV） | T04-20261125-main-01 | 当前工作区；交付记录见 T04 task | 依赖 T02/T03 accepted；MCP tool catalog、skill 流程已同步 |

### DAG 与并行安排

执行顺序为 `T01 → T02 → T03 → T04`。T03 和 T04 均依赖同一 HTTP/client 命名，为避免共享 client 与 MCP 适配冲突先串行；所有 task 的集成和最终验收由主责会话负责。

### 分配历史

| 2026-11-24 23:34:54 | T01 | T01-20261124-main-01 | 主责会话（0SAZC617G03KV） | 接收并开始实施 | 用户消息 `0SAZJ4VH000PZ` 授权按依赖推进；暂不创建真实外部副手 |
| 2026-11-25 00:22:14 | T01 | T01-20261124-main-01 | 主责会话（0SAZC617G03KV） | submitted → accepted | `thread/start` driver、协议测试和 mypy/Ruff 通过，未知结果不重试 |
| 2026-11-25 00:22:14 | T02 | T02-20261125-main-01 | 主责会话（0SAZC617G03KV） | 接收、实施、submitted → accepted | 复用 T01 接口；HTTP 创建并入会、目录校验、partial/unknown 测试和集成测试通过 |
| 2026-11-25 00:22:14 | T03 | T03-20261125-main-01 | 主责会话（0SAZC617G03KV） | 接收、实施、submitted → accepted | 复用 T02 client 契约；CLI `codex session create`、`member create` 及 JSON/text 测试通过 |
| 2026-11-25 00:22:14 | T04 | T04-20261125-main-01 | 主责会话（0SAZC617G03KV） | 接收、实施、submitted → accepted | MCP `member_create`、工具说明、skill 恢复规则和全量静态检查通过 |

## 验证计划

- T01/T02 以 driver、应用、HTTP 契约和 mock RPC 测试为主，覆盖成功、模型拒绝、目录不符、加入冲突、RPC 断开及未知结果。
- T03/T04 运行相关 CLI/MCP 单测，检查显式 `channel_id`、JSON 字段、错误码和 skill 文案中的恢复路径。
- 最终由主责会话在用户明确指定的工作目录和聊天室执行一次端到端创建并入会；使用 `sub2api/gpt-6.1-terra` 保留 session/member ID、话题、探测消息和 `received` 状态证据，结果未知不重试。本轮受控集成已创建并保留真实 session/member，不自动清理。

## 风险、阻塞项与假设

- `thread/start` 在共享 daemon 中的加载和重启持久性需由 T01/T02 的受控测试确认；在此之前不宣称跨 daemon 重启保证。
- Codex 没有已确认的创建幂等键，RPC 响应未知时只能报告未知并指导查询，不能自动补偿创建。
- 频道工作目录可能是独立 worktree；显式 `cwd` 必须与目标频道规范目录一致，省略时由服务端使用频道目录。

## 回滚与恢复

- 代码回滚仅撤销 driver、HTTP、CLI、MCP 和 skill 的新增入口，无数据库 migration。
- 已经由 Codex 创建的 thread 不由回滚自动删除；按 session ID 查询、归档或绑定由用户明确决定。
- 创建后入会失败时保留 session ID，优先使用原 `member add` 恢复，不再次调用 create。

## 用户审查记录

- 2026-11-24：用户确认无需继续重复验证，要求直接拆分 CLI/MCP/skill 相关任务。
