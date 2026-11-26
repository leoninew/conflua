# 计划：成员与 Codex 会话操作粒度和组合

最后修改时间: 2026-11-26 10:46:48

## 审查状态

Accepted。用户已要求不再派发助手，由主责直接推进剩余工作。

## 意图依据

关联 `docs/intent/20261125-member-session-operations.md`。本计划进入 Implementation。上一阶段清理已纳入 `6b96615`；当前工作区另有清理阶段文档变更，本轮不改动这些文件。

## 技术设计与决策

- 以现有 `SessionDriver` 和共享 daemon `CodexDriver` 为会话生命周期边界。CLI 与 MCP 的业务创建均经此边界向共享 daemon 发出 `thread/start`，传入指定 `cwd` 和 `model`；不启动独立 daemon，不用 `codex exec` 或 TUI 任务创建代替业务入口。共享 daemon 不可用或结果未知时返回对应错误，不降级、不盲目重试。新增 close/archive-equivalent 操作前先确认 daemon RPC，不通过 TUI 进程扫描实现关闭。
- 将成员绑定操作集中在 `MemberService` 和频道作用域 HTTP 路由。`member create` 创建未绑定 agent；`PATCH member` 继续只接受 `name`，拒绝 `sessionId`。绑定和解绑各有独立端点。
- `bind` 在事务外核验会话身份、频道目录与可用性，在短写事务内复核成员尚未绑定、目标未被本频道其他成员占用。已绑定 A 时拒绝直接 `bind B`，不改 A。`unbind` 成功后若 `bind B` 失败，保留该成员及未绑定状态；不重写历史投递目标。
- 关闭会话单独调用 driver。会话仍有活动绑定时返回包含绑定列表的冲突，不提供强制关闭参数，也不删除其他成员历史。
- CLI 命令按一个动作一个入口设计。Web、MCP、skill 的添加成员统一使用 `POST .../member/add`：`session.kind = new` 只接收模型，`existing` 只接收会话 ID。组合服务复用会话创建和成员保存/绑定规则，先完成 daemon RPC，再在短 ORM 事务内保存成员、绑定和事件；Web 不再负责会话创建的分支请求。
- 移除成员统一使用 `POST .../member/{member_id}/remove`，请求为 `closeSession`（默认 true）和可选 `expectedSessionId`（只作绑定前置校验）。先复用 ORM 删除并提交，再复用 `close_session` 检查所有频道绑定并关闭；不跨 RPC 持有写事务。成功返回已删除成员及 metadata，`sessionClose` 为 null（保留会话或未绑定）或 closed 回执。关闭失败使用 HTTP 409/503 与既有错误包络，`outcome: partial`，`member` 含已删除成员及 metadata，`sessionClose.status` 为 rejected/unknown；Python client 和 Web 保留这些字段。不回滚成员、不自动重试，MCP 继续返回 isError，Web 同步已完成的成员删除。
- 结果使用已有 `{requestId, data/error}` 契约，新增错误码至少区分 `session_close_rejected`、`session_close_unknown`、`session_bound_elsewhere`、`member_session_conflict` 和 `member_session_unavailable`。

## 建议的操作面

以下是计划中的命令和工具形态，最终参数以 T01/T02 的契约为准：

```text
conflua codex session create --cwd PATH -m MODEL
conflua codex session close SESSION_ID
conflua --channel-id CHANNEL member create ROOM --name NAME
conflua --channel-id CHANNEL member update ROOM MEMBER_ID --name NAME
conflua --channel-id CHANNEL member bind ROOM MEMBER_ID --session-id SESSION_ID
conflua --channel-id CHANNEL member unbind ROOM MEMBER_ID
conflua --channel-id CHANNEL member delete ROOM MEMBER_ID
```

MCP 除上述原子工具外，提供组合工具 `member_add(room_id, channel_id, name, session)` 和 `member_remove(room_id, channel_id, member_id, close_session=True, expected_session_id=None)`。新会话和已有会话共用添加入口，关闭或保留会话共用移除入口。`session_models()` 与 CLI `codex session models` 提供新建时的模型目录。成员操作显式指定 room/channel，不从调用者身份猜目标；不引入直接替换接口。

## 实现步骤

1. T01 冻结 daemon close、成员资料更新、绑定/解绑、删除和跨频道影响的后端契约。
2. T02 按 T01 契约改造共享 client 和 CLI，清理或明确旧高层 `member create` 语义。
3. T03 按相同 client/HTTP 契约暴露 MCP 原子工具并更新 skill 组合流程。
4. T04 在 Web 成员创建、编辑和删除流程中接入默认组合，补充已有会话和保留会话分支。
5. T05 审查跨层 diff，核对错误/未知结果和操作粒度，完成受控集成验收。

## 需修改文件与范围

- T01：`src/conflua/application/members/sessions.py`、`src/conflua/infrastructure/codex/driver.py`、成员 DTO/服务、HTTP routes、repositories；复用现有可空列和唯一索引。
- T02：`src/conflua/interfaces/client.py`、`src/conflua/interfaces/cmds/codex.py`、`src/conflua/interfaces/cmds/member.py`、CLI 帮助文案。
- T03：`src/conflua/interfaces/mcp.py`、`plugins/conflua/skills/conflua/SKILL.md` 和工具目录说明。
- T04：`web/src/domains/room/RoomSetupDialog.vue`、`MemberEditDialog.vue`、`RoomDeleteDialog.vue`、`RoomPage.vue`、`web/src/services/roomApi.ts`、相关 store 和 i18n。
- T05：不预先指定实现文件；只审查实际 diff、文档和验证记录，必要时提出返工，不跨边界重写任务实现。

## 子任务与协调

### 协调信息

- 方案修订：3。2026-11-26 按用户要求补齐统一移除成员组合契约；CLI 原子能力保持不变。
- 权威协调根：`D:/SourceCodes/mywork/conflua`。
- 仲裁会话：当前负责 Conflua room/channel 的主责会话（`0SAZC617G03KV`）。
- 阶段授权：T01 沿用先前协作授权；之后用户要求主责自行实施剩余节点，不再派发助手。范围覆盖实施与静态检查，不授权提交、推送或操作用户已有会话。

### 任务定义表

| ID | 任务文档 | 直接前置任务与要求 | 预期交付与验收 | 意图验收归属 |
| --- | --- | --- | --- | --- |
| T01 | [会话与成员原子服务](../task/20261125-member-session-operations/T01-server-primitives.md) | 无；先确认 close RPC 和现有 `session_id`/唯一索引约束。 | 后端原子服务、HTTP 契约、禁止覆盖已有绑定及关闭影响。 | A01-A04 |
| T02 | [CLI 最小操作面](../task/20261125-member-session-operations/T02-cli-primitives.md) | T01 accepted；使用冻结的 HTTP/client 字段和错误码。 | session/member 最小 CLI 命令、参数、文本/JSON 和兼容决策。 | A05 |
| T03 | [MCP 与 skill 组合](../task/20261125-member-session-operations/T03-mcp-skill-composition.md) | T02 的共享 client 签名、错误和 CLI 示例已接受、版本可用。 | MCP 原子工具、显式作用域、skill 默认组合与恢复文档。 | A06、A08 |
| T04 | [Web 默认组合](../task/20261125-member-session-operations/T04-web-composition.md) | T01 accepted；复用服务端绑定/关闭契约。 | 创建/编辑/删除默认组合、保留会话选择和跨频道影响提示。 | A07 |
| T05 | [集成与整体验收](../task/20261125-member-session-operations/T05-integration-review.md) | T03、T04 交付均已接受并可访问，所用 T01/T02 版本仍有效。 | 对照七个动作和各端组合核查实际 diff、局部成功及失败恢复。 | A09、总体验收对照 |

### 执行登记表

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线 / 交付位置 | 仲裁结论 / 当前阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 主责 | `T01-20261126-main-04` | 主工作目录未提交差异；T01 移除修正记录 | 已复审先提交 ORM 删除再 close 的顺序和 partial 回执；Cygwin make check、OpenAPI 通过 |
| T02 | accepted | 主责 | `T02-20261125-main-01` | 当前共享工作区差异；T02 task 交付记录 | CLI 保持原子写操作，补充模型只读目录；帮助、Mypy、Ruff 通过 |
| T03 | accepted | 主责 | `T03-20261126-main-03` | 当前共享工作区差异；T03 移除修正记录 | member_remove schema、作用域、注解、默认值及 Skill 组合一致；Mypy/Ruff 通过 |
| T04 | accepted | 主责 | `T04-20261126-main-03` | 当前共享工作区差异；T04 移除修正记录 | Web 移除仅一个请求；partial 同步已删除成员；类型/lint/格式通过 |
| T05 | accepted | 主责 | `T05-20261126-main-03` | 当前共享工作区差异；验证文档 | 修订 3 静态复审通过；运行态、开发库及现用会话未操作 |

### DAG 与并行安排

两条路径：`T01 → T02 → T03 → T05` 和 `T01 → T04 → T05`。Python client 由 T02 修改，Web 独立消费 HTTP 契约。T05 由主责完成静态集成审查，不执行真实资源写入。

### 分配历史

2026-11-26 10:46:48：主责已核对 T01/T03/T04/T05 移除修正的实际差异及交付记录，接受本轮静态交付。Cygwin `make check`、OpenAPI/MCP schema、CLI help 及 diff 空白检查通过；真实 daemon、数据库和浏览器验收仍未运行。

2026-11-26 10:12:05：用户要求移除成员采用与添加相同的组合分层并继续推进。主责接收修订 3 的 T01/T03/T04/T05，基线为修订 2 交付及当前主工作目录差异，有效编号见执行登记表；T02 原子 CLI 保持既有交付。按当前授权自行串行实施并做静态检查，不派发助手，不新增或运行单元/集成测试。

2026-11-26：用户要求整体审视并统一添加成员接口。主责自行承接修订 2 的 T01/T03/T04/T05 修正，使用当前主工作目录和既有未提交差异，不再外派。旧编号作为历史交付保留；静态结果记入各 task 与验证记录。

2026-11-25 15:14:02：用户授权创建助手并协同实施。T01 分配给成员会话后端助手（`0SB69MNJ00083`），分配编号 `T01-20261125-0SB69MNJ-01`，模型 `group/ds`，代码基线 `6b96615`，共享工作区。
2026-11-25 15:29:18：原助手未写入接收记录，Conflua 投递连续 pending，备注为 Codex 服务暂时不可用；直接读取 session 返回 `thread not loaded`，模型查询返回 503。未清除队列或删除成员。主责以新编号 `T01-20261125-main-02` 接手 T01，沿用同一用户授权和代码基线；T02-T05 仍未分配。

2026-11-25 15:38:45：依据 `0SB6E8PAR036H`，主责停止实施 `T01-20261125-main-02`，保留未完成草案供新执行者核对。T01 重新分配给 `0SB6EENNM00SX`，编号 `T01-20261125-0SB6EENNM-01`。允许助手修改 T01 服务端范围并在 T01 文档登记执行事实，总计划仍由主责维护。此前两个分配编号不再有效。

2026-11-25 15:42:08：`T01-20261125-0SB6EENNM-01` 的交接 `0SB6FMBZW02FP` 未接收，查询和启动尝试均无法访问原会话（`thread not loaded`），无开工记录；旧分配失效，保留历史。按用户指示重建共享 daemon 助手，确认 cwd、`group/ds` 模型和 daemon `idle` 后将其加入频道。当前有效编号 `T01-20261125-0SB6G5R7M-01`，授权和写入范围不变。后续助手同样先启动并核对共享 daemon 状态，再加入频道和派发。

2026-11-25 15:59:40：依据 `0SB6KGWZW03BT`，原助手 `0SB6G5R7M02HE` 的 `T01-20261125-0SB6G5R7M-01` 停止实施。已核对 T01 停止记录、原会话空闲状态及工作区产品差异：原助手未写产品代码，无待合并交付。由助手2 `0SB6KEBRM02Q0` 接替，有效分配编号为 `T01-20261125-0SB6KEBRM-01`，沿用修订 1 和 `6b96615` 基线，允许实施 T01 并在 T01 文档记录接收、进展及交付。先前分配和协议探测记录留作历史。

## 验证计划

本轮用户明确取消助手派发，授权主责在当前工作区顺序实施剩余节点并执行静态检查。无需创建或加入辅助会话。T02、T03、T04 和 T05 均由主责直接完成。

- T01：审查 DTO、事务、driver 回执和错误分支。已有 A 时 `bind B` 应拒绝；解绑成功但 B 不可用时应仍未绑定。
- T02/T03：对照 Click `--help`、MCP schema 和 skill 示例逐项检查参数；更新仅接受名称，只有 bind 接受目标会话。分别追踪 CLI、MCP 的创建调用，确认指定 cwd/model 传至共享 daemon，且没有独立实例降级；仅拿到 `sessionId` 不代表会话已经可投递。核对 Python Mypy、Ruff 及格式。
- T04：使用 Web typecheck、lint、format，核对创建、解绑后再绑定、删除保留/关闭、跨频道提示和部分成功显示。
- T05：对照意图逐项审查及记录证据；真实会话演练只在后续获得目标与授权时进行。按用户要求不新增或运行单元、集成测试，不动现用会话或数据库。

## 风险、阻塞项与假设

- 关闭经 `thread/archive`，成功必须同时确认原 ID 已归档且未加载。实际运行和并发路径未在本轮重测。
- 关闭跨频道会话的影响需要在服务端一次性核对，避免 Web/CLI/MCP 各自实现不一致的确认逻辑。
- 旧 `member create --model` 和 `member add` 已清除；既有脚本必须显式迁移到 session create → member create → bind，不做隐式兼容组合。
- 外部 daemon 操作和本地 SQLite 写入不具备跨系统事务；partial/unknown 结果必须携带可恢复 ID。

## 回滚与恢复

- 实现阶段保留清理基线和不相关的工作区变更；按 task 回滚新增入口和 DTO，不删除既有消息或会话历史。
- 成员绑定失败保留已知 session ID；会话关闭未知时只查询原 session，不重复 close。
- 旧命令兼容处理若无法保持语义，应保留明确迁移提示，不静默把高层组合改成破坏性操作。

## 用户审查记录

- 2026-11-26：用户重申 CLI 最小粒度、Web/skill/MCP 组合，要求新会话和已有会话添加成员共用接口并整体审视。主责沿用自行推进授权，顺序修正 T01/T03/T04/T05；不分派、不新增或运行单元/集成测试、不操作开发库及现用会话。

- 2026-11-25：用户要求记录并拆分任务；`member update` 保留，但不支持直接替换会话。计划和 task 待审查。
- 2026-11-25：用户在 `0SB6GTY0402FE`（seq 703）确认，CLI 和 MCP 的业务会话创建同样只走共享 daemon；这是对现有设计边界的确认，不改变任务依赖或有效分配。
