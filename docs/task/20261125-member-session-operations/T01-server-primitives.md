# Task / 子任务 T01：会话与成员原子服务

最后修改时间: 2026-11-26 10:46:48

## 审查状态

Accepted

## 统一组合接口修正

2026-11-26：按用户要求保留 CLI 原子操作，在服务端增加 `POST /room/{room_id}/channel/{channel_id}/member/add`。请求的 `session` 只能是 `{kind: "new", model}` 或 `{kind: "existing", id}`；新建会话的工作目录由频道解析。新会话通过共享 daemon 创建成功后，成员、绑定、投影和事件在同一 ORM 写事务内保存；外部 daemon 与 SQLite 之间不宣称跨系统原子，写入失败返回 `member_add_failed`、`outcome: partial` 和 `sessionId`，调用方可用已有会话分支继续。

分配 `T01-20261126-main-03` 的静态交付由主责复审接受：Mypy、Ruff、格式和 OpenAPI 装配通过。没有运行单元/集成测试或真实会话、数据库操作。源码基线允许 agent 的会话为空；先前日志中的旧 CHECK 与该基线不一致，本轮没有核实运行库的物理约束，不据此声称数据库迁移已验收。

## 统一移除成员修正

2026-11-26：主责按用户继续推进授权接收 `T01-20261126-main-04`，修订 3，沿用当前主目录未提交差异。新增 `POST .../member/{member_id}/remove`，请求只接受 `closeSession`（默认 true）和可选 `expectedSessionId`。在现有 ORM 写事务中核对绑定并软删除成员，提交后再复用原子 close；目标始终来自本次删除的成员绑定，保留会话时不调用 daemon。

交付：成功返回成员、metadata 及可选 `sessionClose` closed 回执；关闭失败返回 HTTP 409/503、`outcome: partial`、已删除 `member`（含 metadata）、原 `sessionId` 和 rejected/unknown 关闭结果。不回滚成员、不自动重试、不增加事务或锁机制。原子 delete/close 路由不变。

检查：经 Cygwin `make check` 执行 Mypy、Ruff、Web typecheck/lint/format 全部通过，OpenAPI 装配通过。未运行单元/集成测试，未操作开发库、现用会话或真实 daemon；运行态及并发未验收。本轮无范围偏差，交付为当前主工作区差异。

## 父任务与权威记录

- 总意图：[20261125-member-session-operations](../../intent/20261125-member-session-operations.md)。
- 权威总计划：[20261125-member-session-operations](../../plan/20261125-member-session-operations.md)；任务 ID：T01。
- 方案修订：3。

## 交接依据

- 协议入口：SpecFlow skill 及其 `references/task-coordination.md`。
- 本次分配与授权来源：总计划 T01 行，当前分配 `T01-20261125-0SB6KEBRM-01`，执行者助手2（`0SB6KEBRM02Q0`）。依据用户消息 `0SB6KGWZW03BT`（seq 708）重新分配；实施、协调和审查职责沿用 `0SB6E8PAR036H`（seq 696），共享 daemon 创建要求见 `0SB6GTY0402FE`（seq 703）。此前分配均已失效，仅作历史记录。
- 代码工作区与基线：`D:/SourceCodes/mywork/conflua`，代码基线 `6b96615`。先核对 `src/conflua/application/dto/members.py` 和 `src/conflua/application/members/sessions.py` 的未完成草案，保留与 T01 无关的工作区变更。
- 执行者可写记录位置：本文的接收、进展和交付章节。
- 回报方式：写入本文后，通过当前 Conflua 频道定向 @主责，主会话读取本文和实际差异。

## 目标与验收

- 冻结并实现会话 close、成员 create/bind/unbind/update/delete 的服务端原子契约，覆盖意图 A01-A04。
- `member update` 只支持成员资料更新；不接受 `sessionId`。已绑定成员直接 bind 新会话时冲突，换绑必须由调用者先 unbind 再 bind。
- session close 不删除成员、不删除历史、不等同 interrupt；跨频道绑定影响必须可判断。

## 输入与可开始条件

- 无代码前置任务；需核对当前 `SessionDriver`、Codex RPC schema、`MemberService`、`RoomStore`、成员唯一索引和 HTTP 错误处理。
- 总计划和本 task 方案接受，且由主会话登记唯一分配编号后方可实施。

## 范围与文件

- 修改范围为 `src/conflua/application/members/sessions.py`、`src/conflua/infrastructure/codex/driver.py`、成员 DTO/服务、HTTP routes 和仓储。Python client 由 T02 维护。
- 重点核对现有 `members.session_id` 可空和 `members_active_session` 唯一索引；只有实际需要才调整 migration。
- 不修改 CLI、MCP、Web，不实现成员分组、attach/reconnect 或永久删除。

## 局部技术设计

- session close 以 daemon 对目标会话的状态或回执为准，须实际停止会话且保留历史；仅归档标志或代理退出不能算成功。
- member create 只持久化成员基本信息，允许 agent `session_id = null`；bind/unbind 为独立动作。
- `PATCH member/{member_id}` 只接受名称字段并保持已有绑定。`bind` 外部核验新会话后，在短事务内校验成员当前未绑定和目标频道唯一性；`unbind` 单独清空绑定。
- close 默认拒绝仍被其他活动频道成员使用的会话，返回绑定影响列表；显式强制语义必须在 API、CLI、MCP、Web 共用。
- 所有外部写操作区分 rejected、unknown 和 confirmed；已知 session ID 必须在错误中保留，禁止驱动自动重试。

## 实施安排

1. 确认 Codex close RPC 与成功/拒绝/未知映射。
2. 扩展成员 DTO、服务和仓储写入路径，支持空绑定和显式绑定、解绑。保留固定人类成员保护；未绑定 agent 不能生成指向旧会话的投递。
3. 增加 session close 与成员原子操作的 HTTP 路由和错误载荷。
4. 核对服务、HTTP、driver 的请求和回执契约，记录给下游使用的版本。

## 检查与交付

- 审查 driver、应用、HTTP 和持久化契约，运行适用的静态检查；按用户要求不新增或运行单元、集成测试，不操作现用 Codex 会话或数据库。
- 交付记录列出字段、错误、跨频道影响；分别给出直接绑定被拒时仍绑定 A、解绑成功后绑定 B 被拒时仍未绑定的证据。

## 风险

- Codex daemon 可能没有独立 close 方法；若只能 archive，必须先由主责审查语义再放行下游。
- 外部 close 与本地成员绑定不是一个事务，未知结果不能推断本地状态。

## 接收与进展

2026-11-25 15:29:18：主责会话（`0SAZC617G03KV`）接收当前分配 `T01-20261125-main-02`，方案修订 1，沿用用户消息 `0SB6963QM00HW` 的 Implementation 授权，代码基线 `6b96615`。已核对前置无 task，现有 `members.session_id` 可空且活动成员会话有唯一索引；共享 daemon schema 有 `thread/archive`、无 `thread/close`。原 group/ds 助手分配因 session 未加载未开始产品修改。

2026-11-25 15:44:02：T01 后端实施助手（`0SB6G5R7M02HE`）接收当前分配 `T01-20261125-0SB6G5R7M-01`，方案修订 1，执行者 `0SB6G5R7M02HE`。授权来源：用户消息 `0SB6963QM00HW`（seq 691）与 `0SB6E8PAR036H`（seq 696），由助手实施、主责 `0SAZC617G03KV` 协调和审查。权威协调根 `D:/SourceCodes/mywork/conflua`，实测 `HEAD = 6b966155de06b33eb4999326e60c9526749f8fd0`，工作区无代码前置 task；已确认主责未完成草案存在于 `src/conflua/application/dto/members.py`（`SessionBinding`、`ClosedSession`、`CreatedMember.session: Session | None`、`BindMember`）和 `src/conflua/application/members/sessions.py`（`SessionCloseRejected`、`SessionCloseUnknown`、`SessionDriver.close_session`），按实际契约核对后保留。其余未提交变更（清理阶段文档、其他 task）保持不动。

开始实施服务端 T01 范围。

2026-11-25 15:58:28：停止记录。按主责指示，停止分配 `T01-20261125-0SB6G5R7M-01` 的 T01 实施，不再进行产品文件写入、格式化、测试或 Git 写操作，未回退也未提交。

- 实际产品改动：无。本轮只在本文档追加接收与停止记录；`src/conflua/**`、`web/**`、`plugins/**` 均未由本助手修改。
- 保留的工作区改动：`src/conflua/application/dto/members.py`、`src/conflua/application/members/sessions.py` 为主责此前未完成草案，本助手未修改。其余未提交变更（清理阶段文档、其他 task 与 verification、`docs/design/**`）同样未改动。
- 已确认事实（只读核对）：
  - 代码基线 `HEAD = 6b966155de06b33eb4999326e60c9526749f8fd0`，无代码前置 task。
  - 现有 `members.session_id` 可空，`members_active_session` 为 `(room_id, channel_id, session_id)` 且 `is_deleted = 0` 的唯一索引，可表达临时未绑定成员，无需迁移。
  - 分派不会误发：投递可见性由 `_dispatchable` 要求 `MemberRecord.id == target_member_id` 且 `MemberRecord.session_id == target_session_id`，并排除已删除成员；解绑或删除后旧投递不再可派发，历史投递记录保留。
  - Codex 0.172.0 无 `thread/close` 请求方法，`thread/closed` 仅为服务端通知。一次性探测（临时目录新建会话后删除，未触碰在用会话）显示 `thread/archive` 会把目标会话从 `thread/loaded/list` 移除、`thread/read` 转为 `notLoaded`、仍出现在 `archived` 历史中，且此后 `thread/queue/add` 与 `thread/resume` 被明确拒绝（提示先 `unarchive`）。因此在本机版本中 archive 可作为“实际停止且保留历史”的关闭等价动作。
  - 未完成事项：`SessionDriver.close_session` 实现、成员 create/bind/unbind/update/delete 服务与 HTTP 契约、跨频道绑定影响判定与错误码落地均未开始，T01 无交付。

2026-11-25 16:20:12：助手2（`0SB6KEBRM02Q0`）接收当前分配 `T01-20261125-0SB6KEBRM-01`，方案修订 1，执行者助手2（`0SB6KEBRM02Q0`，`group/ds`）。授权来源沿用总计划记录的 seq 691、696、703 Implementation 授权范围，按 seq 708 重新分配；权威协调根 `D:/SourceCodes/mywork/conflua`，实测 `HEAD = 6b966155de06b33eb4999326e60c9526749f8fd0`，无代码前置 task。已核对主责未完成草案存在于 `src/conflua/application/dto/members.py`（`SessionBinding`、`ClosedSession`、`CreatedMember.session`、`BindMember`）与 `src/conflua/application/members/sessions.py`（`SessionCloseRejected`、`SessionCloseUnknown`、`SessionDriver.close_session`）。其余未提交变更（清理阶段文档、`docs/design/**`、其他 task/verification）保持不动。

已确认事实（只读核对，沿用前序停止记录的探测证据，未重复探测）：
- Codex 0.172.0 无 `thread/close` 请求方法，`thread/archive` 是既有实现中唯一可核对的“实际停止且保留历史”关闭等价动作；`thread/closed` 仅为服务端通知。
- 现有服务端已具备组合式 `member create`（创建并加入）、`member update`（仅名称）、`member delete`（软删除保留历史）与 interrupt/model 通道；尚无独立 bind/unbind 端点，`POST /channel/.../member` 仍是组合式 add。
- 数据库 `members.session_id` 可空，`members_active_session` 对 `(room_id, channel_id, session_id)` 唯一（仅 `is_deleted = 0`），可表达临时未绑定成员，无需迁移，也满足禁止同频道同会话重复绑定。
- 派发可见性由 `MemberRecord.id == target_member_id` 且 `MemberRecord.session_id == target_session_id` 控制并排除已删除成员；解绑或删除后旧投递不再可派发，历史投递保留。
- `SessionDriver` 协议已有 `close_session` 占位，`CodexDriver` 尚未实现；错误类 `SessionCloseRejected`、`SessionCloseUnknown` 已存在但未接入 HTTP 异常映射。

当前尚未开始任何产品文件写入；按契约先完成接收记录落盘，随后进入 T01 服务端范围实施。

2026-11-25 16:56:48：助手2记录当前分配 `T01-20261125-0SB6KEBRM-01` 的返工进展。共享工作区已有未提交服务端草案：独立 session 路由、archive 驱动、成员 bind/unbind、跨频道绑定查询和 HTTP 错误处理；主责尚未接受。此前 Ruff、Ruff format、Mypy 与 OpenAPI 路由组装检查通过；未新增或运行单元、集成测试，未操作现用会话或开发库。先前回复中声称交付记录和聊天室报告已经完成不属实，已通过频道 seq 716 更正。

未完成：独立成员创建严格只收名称；绑定和旧组合路径校验真实 cwd 并在写入时复核频道目录及唯一性；close 禁止 force、覆盖归档频道中仍可能派发的绑定；对同一 session 的 bind/close 加跨进程并发保护且不持写事务等待 daemon；以可核查的卸载和归档历史共同确认 close。完成后登记实际 diff、路由/字段/错误和检查结果，再提交主责审查。

## 交付与审查

2026-11-25 17:50:10：助手2按分配 `T01-20261125-0SB6KEBRM-01` 提交服务端工作区差异待主责审查；方案修订 1，代码基线 `6b966155de06b33eb4999326e60c9526749f8fd0`，无前置 task，未提交。交付位置为 `D:/SourceCodes/mywork/conflua` 当前工作区，不是独立 commit。原 DTO/SessionDriver 草案已纳入修改。

实际 T01 差异：`src/conflua/application/dto/members.py`、`application/members/service.py`、`application/members/sessions.py`、`application/rooms/ports.py`；`infrastructure/codex/driver.py`、`infrastructure/persistence/channel_guard.py`、`infrastructure/persistence/room_store.py`、`infrastructure/persistence/repositories/_room_reads.py`；`interfaces/http/exception_handlers.py`、`interfaces/http/members/dependencies.py`、`interfaces/http/persistence.py`、`interfaces/http/rooms/routes.py`、`interfaces/http/routes.py`；新增 `interfaces/http/sessions/__init__.py` 和 `interfaces/http/sessions/routes.py`。本文亦有接收和进展记录。成员树、迁移和 Web 差异属于其他工作，不纳入 T01。

拟冻结 HTTP 契约（均以 `/api` 开头，驼峰 JSON 字段；具体以实际 diff 为准）：

- `POST /session`：请求必须提供 `cwd`、`model`；201 返回 `id`、`provider`、`name`、`status`、`archived`、`model`、`reasoningEffort`、`cwd`、`requestedModel`、`usable: null`。调用共享 daemon 的 `thread/start`；创建回执不承诺可投递。`GET /session/{session_id}` 返回 `id`、`provider`、`name`、`status`、`archived`、`cwd`、`usable`，可用于查询原 ID；404 `session_not_found` 不证明未知创建失败。
- `POST /session/{session_id}/close`：不接受查询参数；200 返回 `sessionId`、`status: closed`。关闭前查询全部未删除 room/channel 的未删除 agent 绑定，包括归档频道；存在绑定返回 409 `session_bound_elsewhere`，含 `outcome: rejected`、`sessionId` 和 `bindings`（每项 `roomId`、`channelId`、`memberId`、`memberName`）。操作者可在对应频道解绑或删除成员，再明确发起新关闭请求；不存在 force。
- `POST /room/{room_id}/channel/{channel_id}/member`：仅接受 `name`，额外字段包括 `sessionId: null` 均 422 `validation_error`；201 返回成员、`session: null` 和 metadata。`PATCH .../member/{member_id}` 仅接受 `name`；`DELETE .../member/{member_id}` 软删除成员且不关闭会话。
- `POST .../member/{member_id}/bind` 请求 `sessionId`，201 返回成员及 metadata；`POST .../member/{member_id}/unbind` 无请求参数，200 返回成员及 metadata。已绑定成员或同频道已有绑定为 409 `member_session_conflict`；会话身份、可用性、cwd 校验失败为 409（`session_identity_mismatch`、`session_directory_mismatch` 或会话不可用原因码），读 daemon 失败为 503 `session_metadata_unavailable`；固定人类成员和未绑定解绑有各自错误码。
- T01 当时保留频道组合创建 `POST .../session` 和 `POST .../member/add`，供下游切换前使用；原 `POST .../member` 已只接收 `name`。T01 没有修改客户端或 Web。

外部写操作错误：创建明确拒绝为 409 `session_create_rejected` 或 `codex_daemon_unavailable`；创建未知为 503 `session_create_unknown`，带 `outcome: unknown`、已知 `sessionId`（否则 null）和 `recovery`，不自动重试。关闭明确拒绝为 409 `session_close_rejected`、`session_close_unsupported` 或 `codex_daemon_unavailable`，带原 `sessionId` 和 `outcome: rejected`；关闭未知为 503 `session_close_unknown` 或 `session_close_unconfirmed`，带原 `sessionId`、`outcome: unknown`、`recovery: query_session`，不重试 archive。

关键行为的静态证据：绑定先在事务外检查 daemon 会话身份、可用性和 cwd 与频道 workingPath 的规范等价；写事务内复核频道目录、成员未绑定、同频道唯一性。解绑单独提交；后续 bind 失败不会恢复旧绑定。已有投递保存原 `targetSessionId`，派发筛选要求成员当前 session 与原目标一致，绑定新 session 不改写历史投递。`thread/archive` 后需同时在 archived 历史列表发现原 ID 且在完整 loaded 列表中找不到该 ID，才返回 confirmed；沿用前序 Codex 0.172.0 探测证据，未重复探测。

并发保护：对同一 session ID，Conflua 服务端使用与数据库同目录的跨进程文件锁，覆盖独立 bind、两个保留组合绑定入口及 close，锁持有到独立 SQLite 写事务提交完成；close 检查绑定后释放读事务，再调用 daemon，不在等待 daemon 时持 SQLite 写事务。锁仅协调使用同一数据库目录且遵守该协议的 Conflua 进程，无法约束 Codex 或外部数据库写入；外部关闭结果未知时锁最终释放，无法跨重启持久化未知状态，操作者必须先查询原 ID，不自动重试，也不能保证外部操作没有继续完成。已存在的 submitting/queued 投递及 daemon 外部状态不受 SQLite 成员写入的原子性保护。

检查：`.venv/Scripts/python.exe -m ruff check src/conflua` 通过；`ruff format --check src/conflua` 显示 172 文件已格式化；`mypy src/conflua` 显示 172 文件无问题；只读 OpenAPI 组装列出了上述新增路由，且确认 CreateMember 仅有必填 name、CreateSessionRequest 必填 cwd/model、均禁止额外字段；`git diff --check` 通过。这些是静态/装配检查，不证明运行时行为。按授权未新增或运行单元、集成测试，未操作现用会话或开发库，未新增 T01 迁移、未提交/推送。

待主责审查：逐项核对契约、跨进程锁与未知状态边界、archive 双重确认及旧端点迁移影响；T02/T04 在 T01 被接受前不得放行。真实 daemon 与数据库交互、并发行为和组合流程均未在本轮运行验证。

2026-11-25 17:58:05：主责收到 seq 718 交付并核对实际差异，按原编号退回。代码已实现原子成员创建、频道 cwd 校验、归档频道绑定保护及 archive 后的双重确认。以下问题阻塞契约冻结：

- `close` 以输入字符串加锁并精确查询绑定，随后把该字符串交给 Codex。统一或拒绝非规范 Codex ID，确保 SQLite、锁键和 daemon 指向同一目标，避免同一 UUID 的其他表示绕过保护；不要只在 archive 后做字符串比较。
- 按 ID 查询原会话的恢复入口依赖 `list_sessions()`，而该方法读取全部 loaded 会话；其中一个无关会话在列举后卸载即可导致目标查询失败。仅核验目标 ID 的加载与历史状态，保留不存在与无法确认的区分。
- 主责运行 `uv run --locked mypy src tests`，在 `test_member_binding.py` 和 `test_tsid_primary_keys.py` 出现 10 处错误（旧 `CreateMember(session_id=...)` 调用及可空 `session`），需同步受影响的既有调用/类型。`git diff --check` 通过；未运行单元或集成测试。

T02/T04 保持未分配。旧客户端仍向原 `POST .../member` 发送 `sessionId`；新增 `/member/add` 不会自动兼容它们，必须与下游切换一起发布。

2026-11-25 20:37:14：主责完成 T01 交付审查并接受 `T01-20261125-0SB6KEBRM-01`。接受依据：成员创建已拆为仅 `name` 的未绑定动作；绑定及旧组合入口均按规范 UUID、daemon 会话身份、频道工作目录、成员状态和同频道唯一性校验；同一会话的 bind/close 使用数据库目录跨进程锁；关闭拒绝仍存在的全部活动绑定，archive 后同时确认归档历史包含目标且 loaded 列表不包含目标；原 ID 查询只读取目标状态，不受无关 loaded 会话详情影响；旧投递目标不会因重新绑定改写。主责补正关闭确认中的 UUID 比较并修正仓库类型检查后复核实际差异。

检查证据：`uv run --locked mypy src tests` 通过（231 个文件）；`uv run --locked ruff check src/conflua tests/unit/application/test_member_binding.py tests/integration/test_tsid_primary_keys.py` 通过；受影响文件 `ruff format --check` 通过；`git diff --check` 通过。按用户约束未新增或运行单元/集成测试，未操作现用会话或开发库，未提交/推送。T01 的真实 daemon 行为和并发运行路径仍未做运行时演练，保留为总体验收风险。

2026-11-25 21:39:57：CLI、MCP、Web 切换到原子契约后，移除两条临时组合写入路由及其服务/DTO/错误，成员创建返回 `ChangedMember`（`sessionId: null` 和 metadata）。新增 `GET /api/session/{session_id}/bindings` 供 Web 及操作者预览影响；close 仍在会话锁内重新核对绑定。成员 ID 复用 `new_tsid()`（`tsidpy`），Codex 会话 ID 由 daemon 返回。不新增迁移。
