# Task / 子任务 T01：分组持久化与前向迁移

最后修改时间: 2026-11-25 19:12:36

## 审查状态

Accepted。修订 2 的方案已接受，执行进度见权威总计划。

## 父任务与权威记录

- [意图](../../intent/20261125-member-tree-routing.md) · [权威总计划](../../plan/20261125-member-tree-routing.md) · T01 · 方案修订：2。

## 交接依据

- 协议入口：SpecFlow `references/task-coordination.md`。
- 分配编号 `T01-20261125-163836-group-persistence`；执行者助手1（`0SB6JNN1M026P`，共享 daemon `01a211b1-25bf-71b1-8709-f338da7b71b5`，`group/ds`）。授权来源为用户「继续派发任务」及总计划阶段授权；旧分配仅供追溯。
- 代码工作区 `D:/SourceCodes/mywork/conflua-member-tree-t01`，detached `6b96615`。只带过渡迁移的两个文件，以及领域 `Member`、ORM、mapper 和迁移版本检查的四个差异；迁移文件与权威根副本哈希一致。不带入其他任务改动。无前置 task。
- 权威根仍为 `D:/SourceCodes/mywork/conflua`；执行者只可在权威根写本文的时间、接收、进展和交付证据，不能在那里修改产品代码。接收落盘后方可在隔离工作区实施。完工保留可审查的工作区 diff，不提交、不合入；主责审查后再协调共享代码和迁移切换。

## 目标与验收

主要交付是独立组、成员归属和组选择快照的持久化版本，覆盖 A01。

- 按总计划建立 `member_groups`、`members.group_id` 和 `message_group_mentions`，提供对应 ORM、mapper 和仓储读写；现有成员未分组、旧消息组选择为空。
- 验证 SQLite 实际复合外键、索引、活动兄弟组唯一性（含顶层），以及组选择与消息同频道。旧 `message_mentions` 继续只接受真实成员。
- 空库、`remove_topics_roles_20261125` 和 `member_tree_20261125` 都能升级到同一 head，数据及旧六表清理结果保持；故障下 DDL、数据和版本原子回滚。

## 输入与可开始条件

- 无前置 task。读取 `6b96615`、隔离工作区迁移、ORM、mapper、消息读写及启动版本检查；若涉及与主工作区有独立差异的端口或仓储路径，记录待集成点，不覆盖主工作区文件。
- 修订 2 的 Plan、T01 方案已接受，登记有效分配且接收落盘后才可开始；只使用独立测试库。

## 范围与文件

- 允许修改迁移、启动 schema 防护、存储模型、mapper、仓储及存储所需的领域数据字段、端口和测试。不实现组管理业务、消息路由或 HTTP/客户端；分别由 T02、T03、T04/T05 接手。
- 保留已应用的 `0006_member_tree.py` 及其 SQL，新增下游迁移；去除过渡列、索引及代码映射。如果过渡列有非空值则迁移失败并报告，不猜测转换或丢弃。不得改旧消息、旧外键语义、会话绑定或恢复话题/角色。

## 局部技术设计

- `group_id`、`parent_group_id` 为空时不引用任何实体；非空通过频道复合外键限定作用域。组生命周期、成员资格和环路交由 T02；组选择的历史保留规则与直接成员选择一致。
- 给已有 `members` 增加复合外键时，须证明实际 SQL 已建约束；若需重建表，保护所有入向引用及唯一索引，确保失败不会留下半迁移。

## 实施安排

1. 核对两种旧 revision 和根基线，新增 SQL-first revision，合并存储读写及版本检查。
2. 从独立空库、清理库和过渡库验证 schema 与数据；对失败路径注入故障并比对迁移前状态。
3. 验证显式迁移及服务启动；迁移失败不就绪，迁移后快照读取成功。记录有 schema 变更时停服务、迁移、启动的顺序，不用热重载替代。
4. 记录实际 diff、版本、检查和 T02 可使用的存储契约。

## 检查与交付

- 记录项目迁移入口、schema/仓储检查、`PRAGMA integrity_check` 和 `PRAGMA foreign_key_check` 的实际结果，按隔离库记录来源 revision、目标 schema、保留证据与未运行项。
- 核对 `topics`、`topic_settings`、`member_topics`、`message_topics`、`member_topic_positions`、`member_roles` 均不存在，`member_context_queries.topic_id` 未恢复。
- 主责审查实际交付和证据后才可接受，不能以开发库恢复代替检查。

## 风险

- 以实际 revision graph 为准，不按目录号推断版本；无降级路径。非空过渡数据和共享 schema 冲突均需报告，不在执行中自主选择数据处置方式。

## 接收与进展

下表保留修订 1 历史和修订 2 接收、交付事实；仲裁结果见「主责审查」。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-25 15:55:59 | `T01-20261125-154350-persistence-v2` / `0SB6GF52000ZC` | 未接收；共享 daemon `thread/read` 返回 `thread not loaded`，无投递回执；撤销并清除 1 条未完成投递。 | Conflua delivery `0SB6GTV44002Y`；当前工作区 `git status --short src migrations tests` 未显示持久层改动。 |
| 2026-11-25 15:55:59 | `T01-20261125-155559-persistence-v3` / `0SB6JNN1M026P` | 已定向分配；助手此前已确认就绪，待写实现前接收记录并核对共享文件。 | 分配交接将以 Conflua 消息发送；权威计划执行登记。 |
| 2026-11-25 16:10:00 | `T01-20261125-155559-persistence-v3` / `0SB6JNN1M026P` | 已核对并接收。分配编号、执行者（共享 daemon session `01a211b1-25bf-71b1-8709-f338da7b71b5`）、方案修订 1、基线 `6b96615`、授权来源（用户 #697 `0SB6EB87G00KB` 及后续指示）核对一致。git 状态：HEAD=基线 `6b96615`；仅 `src/conflua/application/dto/members.py`、`src/conflua/application/members/sessions.py` 及 docs 未提交改动，持久层（migration/ORM/mapper/repository）无他人未提交改动，无冲突。依据任务「输入与可开始条件」开始 T01 产品修改。 | 本任务「接收与进展」表本行；Conflua 分配消息 `0SB6MSZ9W022G`。 |
| 2026-11-25 16:28:00 | `T01-20261125-155559-persistence-v3` / `0SB6JNN1M026P` | 原执行轮次已中断并停止。因独立组替代成员自引用，主责撤销旧编号，无交付接受或下游放行。 | 总计划分配历史。 |
| 2026-11-25 16:42:10 | `T01-20261125-163836-group-persistence` / `0SB6JNN1M026P` | 已核对并接收。分配编号、执行者（共享 daemon `01a211b1-25bf-71b1-8709-f338da7b71b5`，`group/ds`）、方案修订 2、授权来源（用户「继续派发任务」、总计划阶段授权）核对一致。隔离工作区 `D:/SourceCodes/mywork/conflua-member-tree-t01` 处于 detached `6b96615`，仅含过渡迁移 2 个文件与域模型/ORM/mapper/迁移版本检查 4 处差异，与交接描述一致。旧编号 `T01-20261125-155559-persistence-v3` 已撤销，不再使用。按修订 2 范围在隔离工作区实施 A01，不触碰主工作区产品代码、运行服务与真实数据库。 | 本任务「接收与进展」表本行；Conflua 交接 `0SB6XCETR00VZ`（seq 714）。 |
| 2026-11-25 18:30:00 | `T01-20261125-163836-group-persistence` / `0SB6JNN1M026P` | 修订 2 A01 实现完成，已在隔离工作区完成空库、清理库、过渡库、历史关系保留、非空过渡列拒绝、故障原子回滚、复合外键/索引约束、ORM 存储往返和独立服务启动检查；等待主责审查，未自行接受。 | 本文「交付与审查」修订 2 交付记录；隔离工作区 detached `6b96615` 的未提交快照。 |

保留差异：`migrations/sqlite/versions/0006_member_tree.py` 和 `migrations/sqlite/sql/0006_member_tree/01_tree.up.sql`；它们只作为已应用过渡版本输入。修订 2 的 `0007_member_groups` 前向迁移移除过渡列和 `members_parent`，建立独立组模型，不把组建模为 member。不要把共享工作区整个 diff 视为本任务交付。开发库恢复事实见[验证记录](../../verification/20261125-member-tree-routing.md#开发库恢复事实)。

## 交付与审查

### 修订 2 交付记录（待主责审查）

- **分配与版本**：分配编号 `T01-20261125-163836-group-persistence`；方案修订 2；基线 `6b96615`；工作区 `D:/SourceCodes/mywork/conflua-member-tree-t01`；无 Git 提交或合入。旧 `parent_member_id` 自引用方案只保留为迁移输入，不作为交付契约。
- **实际变更**：保留 `member_tree_20261125` 原文，新增 `member_groups_20261125`（down revision=`member_tree_20261125`）；新增 `member_groups`、`members.group_id`、`message_group_mentions` 的 SQL/ORM/mapper/仓储读写；组和成员归属使用同频道复合外键，活动组根/子组同级名称使用分开的部分唯一索引；消息组选择保存 `group_id`、位置和发送时 `group_name` 快照。没有实现 T02 组管理/环路算法，也没有实现 T03 路由/HTTP 或客户端。
- **历史与迁移证据**：清理库和过渡库升级到 `member_groups_20261125` 后，成员、消息、`message_mentions`、`message_recipients`、投递、上下文查询和上下文消息行数均保持（样本分别为 2、1、1、1、1、1、1）；正文和历史成员关系保持；六张旧表均不存在，`member_context_queries.topic_id` 未恢复。现有成员 `group_id` 全部为 `NULL`。
- **失败与约束证据**：`parent_member_id` 存在非空值时迁移在 DDL 前拒绝，revision 保持 `member_tree_20261125`；注入 SQL 故障后 revision、结构和数据回滚，`member_groups` 与过渡表均不存在；两类组同级名称、跨频道父组/成员归属均由 SQLite 拒绝；成功库 `PRAGMA integrity_check` 为 `ok`，`PRAGMA foreign_key_check` 无记录。
- **检查命令与结果**：`uv run --locked alembic heads` 输出 `member_groups_20261125 (head)`；`uv run --locked pytest` 为 `508 passed`；`uv run --locked pytest -m integration tests/integration` 为 `23 passed`；相关 Python `ruff` 通过；相关 `mypy` 通过；独立临时库 ORM 组读写、成员归属和消息组快照往返通过；独立配置临时库启动 `uv run --locked python -m conflua.server --host 127.0.0.1 --port 19081` 后 `GET /api/app` 返回 `200`，随后停止服务。
- **前置版本与下游契约**：T02 可使用 `MemberGroup`、`Member.group_id`、`member_groups()`、`save_member_group()`、`MessageGroupMention`、`Message.mentioned_group_ids/group_mentions` 及对应 ORM 记录；组生命周期校验、成员组变更业务和消息展开仍由下游实现。
- **未运行项**：未在开发库或生产库执行修订 2 迁移，未启动开发服务验证，未执行 `make check` 全量入口；独立服务只验证应用启动和 `/api/app` 响应。T01 不包含 HTTP、CLI、MCP、Web 和组管理业务验证。
- **风险与待审查事项**：SQLite 关系表重建依赖当前基线的入向外键集合；主责审查实际 diff 后再决定是否合并到共享工作区。下游必须重新核对 HTTP/消息幂等字段与本存储模型的版本，不得把本 task 自报完成视为 accepted。

### 主责审查

2026-11-25 18:45:09，已核对 seq 720 和隔离工作区实际差异。两个过渡迁移文件与权威根哈希一致，`git diff --check` 通过；执行者记录的 508 项单元、23 项集成测试是交付证据，不覆盖以下独立复现。结论：退回原编号返工，尚未接受或合入，不放行 T02。

1. **离线迁移导出回归。** 隔离环境执行 `python -m alembic upgrade head --sql`，`migrations/sqlite/versions/0007_member_groups.py:16` 调用 `MockConnection.scalar` 后退出，生成内容在新 revision 前中断。恢复迁移文档承诺的离线导出，并保留在线迁移的非空过渡列拒绝；不得让离线路径静默绕过数据保护。
2. **组保存静默改写频道。** 用实际 Alembic 初始化的临时库构造同一房间的两个频道；`src/conflua/infrastructure/persistence/repositories/rooms.py:130` 把声明属于 B 的组通过 A 作用域仓储保存到了 A。保存前拒绝对象与仓储作用域不一致，失败不留下组变更。
3. **组选择快照可能静默丢失。** 同一临时库写入 `mentioned_group_ids` 非空但 `group_mentions` 为空的 `Message` 成功，`message_group_mentions` 未产生记录。`src/conflua/infrastructure/persistence/repositories/messages.py:59` 只写后一字段。建立唯一事实来源或在写入前验证两者一致，确保合法选择往返无损、不一致不能部分落库；否则下游发布重放会读到错误的原始组选项。

复审要求：在仓库留下可重复的回归检查，覆盖三项问题；至少一项测试应经 Alembic 从含历史关系的过渡库升级，验证实际 SQL，不依赖 `Base.metadata.create_all()`。补上隔离启动后的频道快照读取证据，`/api/app` 只能证明进程已启动。继续在原隔离工作区操作，不改开发/生产库或服务，不提交、不合入。

### 返工交付（待复审）

- **分配和位置**：沿用 `T01-20261125-163836-group-persistence`、方案修订 2、基线 `6b96615`；交付为 `D:/SourceCodes/mywork/conflua-member-tree-t01` 的未提交工作区快照，未提交或合入。
- **三项修复**：`0007_member_groups` 将非空 `parent_member_id` 检查改为 SQL 临时触发器保护，在执行任何永久结构变更前中止；离线导出包含同一保护。`save_member_group` 在合并前拒绝对象频道与仓储频道不一致；`insert_message` 在任何写入前要求 `mentioned_group_ids` 与组名快照的 ID 和顺序完全一致。
- **持久回归证据**：新增 `tests/integration/test_member_group_persistence.py`，实际用 Alembic 生成带成员、历史消息、选择、接收人、投递和上下文关系的 `member_tree_20261125` 临时库，再升级至 head；验证历史读取、完整性及外键。测试覆盖离线 SQL 导出及其在非空过渡列上的拒绝、在线迁移拒绝和版本/原值保留、跨频道组保存拒绝且无记录、不一致组选择拒绝且无消息、合法组快照往返。
- **隔离启动与快照**：同一测试通过 FastAPI `TestClient` 启动独立应用生命周期，使用独立 Alembic 临时库、模拟后台 runner，读取 `GET /api/room/{room_id}/channel/{channel_id}/snapshot` 返回 200，核对频道 ID、成员 `groupId=null` 和空消息列表。此项为进程内隔离启动与 HTTP 请求，不是外部端口测试；先前独立端口 `/api/app` 的证据仍仅证明进程启动。
- **实际检查**：`uv run --locked pytest tests/integration -m integration -q`：26 passed；`uv run --locked pytest -q`：508 passed；相关 Python `ruff check` 和 `ruff format --check`：通过；相关 `mypy`：32 个源文件通过；`git diff --check`：通过。`uv run --locked alembic upgrade head --sql` 成功输出到 `member_groups_20261125` 并包含保护 SQL。
- **限制与下游影响**：未在开发/生产库执行返工迁移，也未操作运行中的服务、启动真实 Codex 后台 runner 或进入 T02；未跑项目 Web 检查和 `make check` 全量入口。T02/T03 须使用一致的组 ID 与组名快照，主责复审接受前不得放行。离线执行者需沿用项目的事务边界，在 SQL 报错时停止并回滚；此任务不提供降级。

### 主责复审结论

2026-11-25 19:12:36，核对 seq 722 和返工差异，接受 T01 的 A01 交付。接受版本为 Git 基线 `6b96615` 加 `D:/SourceCodes/mywork/conflua-member-tree-t01-r2-accepted.tar` 内 18 个交付文件，SHA-256 为 `8FCFAA17D64339471BCB15623B6FE7A8EB065E19822B9A6B5E57B113FA935BCE`。临时数据库、构建缓存、环境配置和主工作区其他任务的改动未归档。

- 独立运行 `python -m pytest tests/integration/test_member_group_persistence.py -m integration -q`，3 项通过。覆盖跨频道保存拒绝、组选项与快照不一致时无消息写入、合法组选择与历史实际收件人读取。`git diff --check` 通过。
- 复测空库和清理基线的标准 Alembic 升级。离线输出包含 `PRAGMA foreign_keys=ON`、事务边界和前置保护 SQL；干净过渡库可执行导出并保留历史。在重建后、revision 更新前注入 SQL 错误，停止执行并回滚，数据库完整 SQL dump 与迁移前一致。`RAISE(ABORT)` 只中止当前语句；离线 SQL 是审阅产物，手工执行必须遇错停止并回滚，实际升级走项目标准迁移入口。
- 不注入已迁移数据库，直接从两个过渡临时库构建隔离应用，后台 runner 和驱动使用替身。空过渡列自动升级至 `member_groups_20261125`，频道 snapshot 返回 200；非空过渡列在准备后台 runner 前拒绝启动，revision 保持不变。未改开发/生产库或运行服务。
- T02 可用此隔离基线串行实施。此次通过不等于已合入主工作区、部署或整体功能验收。

