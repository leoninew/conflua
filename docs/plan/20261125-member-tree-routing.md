# Plan / 计划：独立成员分组树与子树消息路由

最后修改时间: 2026-11-27 14:40:23

## 审查状态

Accepted。修订 2 定义基础成员树。用户继续授权主责自行实现，并在基础树完成后追加拖拽，形成修订 3。方案接受不代表实现或整体验证已接受。

## 基线与范围

承接 `6b96615` 的话题/角色物理清理。开发库已应用旧草稿 `member_tree_20261125`，服务已恢复；[T01](../task/20261125-member-tree-routing/T01-persistence.md)记录保留的差异和迁移约束。分组是频道资源，不改变成员与会话的绑定或生命周期；共享接口按[成员与会话操作计划](20261125-member-session-operations.md)的实际已接受版本合并，不以其草稿充当基线。

## 数据与层级

| 存储 | 修订 2 拟采用的契约 |
| --- | --- |
| `member_groups` | 独立 ID、`room_id`、`channel_id`、`name`、可空 `parent_group_id` 和生命周期字段。同频道复合外键连接父组，按父组索引；`NULL` 为顶层组。活动组在同一父级下不可同名，顶层也须正确处理 `NULL`；不同父级允许同名。 |
| `members.group_id` | 可空，同频道复合外键指向组并建立归属索引。成员是叶节点，不能当父级；现有成员默认未分组。不改变成员/会话唯一性。 |
| `message_mentions` | 只保存显式选择的直接成员；`member_id` 外键仍指向 `members`。 |
| `message_group_mentions` | 按消息保存显式选择的组 ID、位置和发送时组名；按频道约束到消息和组，同一消息同一组选一次。历史无组选择，返回空数组。 |
| `message_recipients` | 继续保存发布时解析得到的实际成员。组不写入成员、实际收件人或投递记录。 |

组支持创建、改名、移动、移至顶层和删除。拒绝自引用、把组移入其后代、跨频道或已删除父组。在同一写事务中先退役活动成员，再由子组到父组软删除，保留历史记录。「全部」是界面固定根，不是可删除的组资源。Web 用单项确认提交递归删除，MCP 与协作 Skill 默认确认；CLI 要求 `--confirm-contents` 才删除非空组。提交后只尝试关闭本次移除的成员原先绑定的会话。仍有其他活动绑定时跳过关闭，不报告为失败；其余关闭失败不回滚已提交的删除。成员删除/解绑不触发组删除；换绑不会隐式改组。树读返回确定排序的 `groups`、`members` 两个列表；展示和刷新依据服务端快照与现有事件机制。

## HTTP 与发布契约草案

以下路径以 `/api/room/{room_id}/channel/{channel_id}` 为前缀，沿用现有频道授权边界。

| 接口 | 输入和输出 |
| --- | --- |
| `GET /member/tree` | 返回 `{groups, members}`；组有 `id`、`name`、`parentGroupId`，成员投影带 `groupId`，未分组为 `null`。相关 snapshot、metadata/catalog 的频道成员投影同步。 |
| `POST /member/group` | `name`、可选 `parentGroupId`；省略或传 `null` 创建顶层组。返回组。 |
| `PATCH /member/group/{group_id}` | `name`、`parentGroupId`；缺省保持，显式 `null` 移到顶层。返回组。 |
| `DELETE /member/group/{group_id}` | 删除目标组及其子树；有内容时要求查询参数 `confirm_contents=true`，否则返回 `409/member_group_not_empty`，保持原树。`close_session` 缺省为 `true`；跳过仍有活动绑定的会话，返回 `204` 表示完成。提交后关闭其他会话被拒绝或结果未知时返回 `409` 或 `503`、`member_group_removal_partial`、`outcome: partial`、`groupId` 和 `sessionCloseFailures`。 |
| `POST /member`、`POST /member/add` | 原子创建未绑定成员，或按 `session.kind = new/existing` 统一添加绑定成员；两条入口均接受 `groupId`，缺省为 `null`。 |
| `PATCH /member/{member_id}` | 可更新名称或仅移动分组；`groupId` 缺省保持、显式 `null` 取消归组，不接受会话替换字段。 |
| `POST /message` | `mentionedMemberIds` 选直接成员，新增 `mentionedGroupIds` 选组，缺省各为 `[]`。响应分开返回两类选择、`groupMentions: [{groupId, name}]` 组名快照和实际 `recipientIds`。 |

- **首次发布**：校验全部显式目标。直接成员不展开；组覆盖直属成员及全部下级组成员。稳定去重，沿用未删除、排除发送者、显式 human 自发限制和 agent 绑定会话判定，不按在线状态筛选。空组合法，但合并后无实际收件人则沿用 `no_recipients` / `no_other_recipients`。不存在、跨频道或已删除的显式目标使整个请求失败；树损坏不得返回部分收件人。
- **原子性与重放**：选择快照、成文、收件人、投递和事件共用现有消息写事务；外部投递仍异步。对相同频道/发布者/`publicationId`，比较正文、引用、能力及分别规范化的两类选择集合；相同请求返回原快照，不校验当前树或重复发送，不同请求沿用 `publication_id_conflict`。消息已清空时沿用原语义。
- **历史与引用**：重命名、移动组、成员换组或删除分组都不改变已发布快照。历史和上下文读取不展开当前树；添加、更换或取消引用只更改 `replyToMessageId`。
- **错误约定**：不存在、已删除或不在当前频道的组统一用 `member_group_not_found`，不暴露外频道资源；名称冲突、非空组分别为 `member_group_name_conflict`、`member_group_not_empty`；自引用或后代环路为 `member_group_cycle`；存储树损坏为 `member_tree_corrupt`，禁止部分发布。T03 用现有 HTTP 错误映射冻结响应及状态；旧话题字段不作为目标解释。

## 迁移与恢复

- 保留已应用的 SQL revision `member_tree_20261125`，不改写、不 stamp、不降级。新增前向 revision，明确接纳 `remove_topics_roles_20261125` 和 `member_tree_20261125`，同步 SQL、ORM、mapper、迁移 head/版本检查和资源打包。
- 过渡列 `parent_member_id` 不是可用归属：移除列及 `members_parent` 索引、删 ORM 自引用。现有开发库过渡列没有非空值；目标库出现非空值时先失败并报告，不自动丢弃或转换为组。若须重建 `members`，保留表内数据、入向外键、索引和历史依赖；验证真实 DDL，不以 ORM 声明代替。
- 用独立数据库验证空库、清理基线、已应用过渡版本和故障注入：schema 与 head 一致、`integrity_check` 为 `ok`、`foreign_key_check` 无行、旧六表未恢复，历史消息/选择/收件人/投递/上下文与成员绑定不变。验证正常启动和显式迁移均可衔接；迁移失败不得就绪。带 schema 的改动按停服务、迁移、再启动顺序切换，不让热重载抢先启用新 ORM。
- 不运行降级。迁移失败应回滚结构、数据与版本；若将来需要回退已切换环境，须在另行授权的停机窗口使用旧应用和同一停机点的数据库及图片备份，不混用版本。

## 子任务与协调

### 协调信息

- 方案修订：3。
- 权威协调根：`D:/SourceCodes/mywork/conflua`。
- 仲裁会话：本任务主责，维护执行登记、基线、审查和验收。按用户最新指示，由主责直接实施，不再分派助手，仍按任务边界推进。
- 阶段授权：用户 #697 及后续指示授权助手实施、主责协调。本次用户在修订 2 交付后明确要求「继续派发任务」，按当前 DAG 进入实施，先分配 T01。仅在隔离代码工作区及独立测试数据库验证，不改实际开发/生产库及运行服务，不部署、不提交 Git；不处理非本任务会话。后续节点按前置交付审查逐项分配。
- 共享写入：T01–T03 串行；T04 只改 Python client/CLI/MCP/skill，T05 只改 Web，两者使用同一 HTTP 版本。T07 继承 T05 的 Web 实现，不改后端接口。若共享契约变化，重新核对所有下游；T06 汇总证据，需返工时退回对应节点。
- 后续检查边界：按用户「不搞集成测试，不搞并发测试，不搞 UI 测试，不搞接口测试，专注核心能力兑现」，不新增或执行这四类测试。实现约束不变；检查聚焦代码审查、静态检查与必要的核心逻辑验证。既往已执行的检查只作为历史记录，不表述为后续验证已通过。

### 任务定义表

| ID | 任务文档 | 直接前置任务与要求 | 预期交付与验收 | 意图验收归属 |
| --- | --- | --- | --- | --- |
| T01 | [分组持久化与迁移](../task/20261125-member-tree-routing/T01-persistence.md) | 无；核对 `6b96615`、已应用过渡版本和共享差异后锁定实际基线。 | 独立组、成员归属和组选择快照的 schema/ORM/仓储；可复核的迁移与启动证据。 | A01 |
| T02 | [组管理与成员归属](../task/20261125-member-tree-routing/T02-member-hierarchy.md) | T01 accepted；使用其可访问的 schema、mapper、仓储版本。 | 组创建/改名/移动/删除、成员归属、树查询、错误及事务约束。 | A02、A03 业务部分 |
| T03 | [消息路由与 HTTP](../task/20261125-member-tree-routing/T03-routing-http.md) | T02 accepted；使用其组与成员服务、树查询及错误契约版本。 | 频道 HTTP 契约、路由、历史快照、发布幂等和引用。 | A03–A05 |
| T04 | [CLI、MCP 与 skill](../task/20261125-member-tree-routing/T04-client-surfaces.md) | T03 accepted；可访问的 HTTP 字段、错误码及样例。 | 组管理、成员归属、树读取和显式双类型寻址。 | A06 |
| T05 | [Web 分组与消息选择](../task/20261125-member-tree-routing/T05-web-tree-ui.md) | T03 accepted；可访问的 HTTP 与历史快照契约版本。 | 组管理、成员归属表单、树形双类型选择、草稿和历史展示。 | A07 |
| T06 | [集成与整体验收](../task/20261125-member-tree-routing/T06-integration-verification.md) | T04、T05、T07 accepted；使用同一有效 HTTP 版本，证据可访问。 | 活动文档收口、跨入口契约审查与 Verification。 | A08、总体验收 |
| T07 | [会话树节点拖拽](../task/20261125-member-tree-routing/T07-web-tree-drag.md) | T05 accepted；Web 树版本可访问；复用成员/组 PATCH，不新增后端或 schema。 | 成员与组的归属拖拽，非法目标拦截，失败后刷新和无组排序兼容。 | A09 |

### 执行登记表

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线 / 交付位置 | 仲裁结论 / 当前阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 助手1（`0SB6JNN1M026P`） | `T01-20261125-163836-group-persistence` | `6b96615` + 封存交付 `D:/SourceCodes/mywork/conflua-member-tree-t01-r2-accepted.tar` | seq 722 返工版本通过 A01 复审；见 [T01 复审结论](../task/20261125-member-tree-routing/T01-persistence.md#主责复审结论)，未合入主工作区 |
| T02 | accepted | 主责架构（`0SB63FM740110`） | `T02-20261125-205102-self`（主责直接执行） | `6b96615` + `D:/SourceCodes/mywork/conflua-member-tree-t02-r2-accepted.tar` | 组生命周期、成员归属及树读取业务交付通过代码审查和静态检查；[T02 交付记录](../task/20261125-member-tree-routing/T02-member-hierarchy.md#交付与审查)，未合入主工作区 |
| T03 | accepted | 主责架构（`0SB63FM740110`） | `T03-20261125-211500-self` | `D:/SourceCodes/mywork/conflua-member-tree-t01`，基于 T02 封存版本 | 局部契约与核心实现复审；见 [T03 交付](../task/20261125-member-tree-routing/T03-routing-http.md#交付与审查) |
| T04 | submitted | 主责架构（`0SB63FM740110`） | `T04-20261125-self-client` | 同一隔离工作区，基于 T03 HTTP | 代码已实现并通过静态检查；此前 MCP 清单断言失败，修正未重跑，见 [T04 交付](../task/20261125-member-tree-routing/T04-client-surfaces.md#交付与审查) |
| T05 | accepted | 主责架构（`0SB63FM740110`） | `T05-20261125-self-web` | 同一隔离工作区，基于 T03 HTTP | Web 基础树通过局部静态审查；见 [T05 交付](../task/20261125-member-tree-routing/T05-web-tree-ui.md#交付与审查) |
| T06 | unassigned | 无 | 无 | 尚无整体验证交付 | T04 待仲裁；整体 Verification 未启动 |
| T07 | accepted | 主责架构（`0SB63FM740110`） | `T07-20261125-224800-self` | 同一隔离工作区，基于 T05 | 已实现并通过本次约定的静态检查；见 [T07 交付](../task/20261125-member-tree-routing/T07-web-tree-drag.md#交付与审查)，不代表浏览器验收 |

### DAG 与实施顺序

`T01 → T02 → T03 → {T04, T05}`；`T05 → T07`；`{T04, T05, T07} → T06`。上游交付由主责审查并接受、版本可访问后才可放行。各节点写入范围和检查见对应 task。

### 分配历史

| 时间 | 任务 ID | 分配编号 | 执行者 | 动作与原因 |
| --- | --- | --- | --- | --- |
| 2026-11-25 15:38:19 | T01 | `T01-20261125-153819-persistence` | 成员树 T01 持久化实现（`0SB6F2DS002GR`） | 用户授权助手实施；分配无前置的 schema/持久化任务，主责负责审查。 |
| 2026-11-25 15:42:27 | T01 | `T01-20261125-153819-persistence` | 成员树 T01 持久化实现（`0SB6F2DS002GR`） | 撤销未接收分配：会话状态/模型接口不可用，投递 pending；清除 1 条未完成投递，未见 received 回执。 |
| 2026-11-25 15:43:50 | T01 | `T01-20261125-154350-persistence-v2` | 成员树 T01 持久化助手 v2（`0SB6GF52000ZC`） | 通过共享 daemon 以 `group/ds` 重建会话并重新分配。 |
| 2026-11-25 15:55:59 | T01 | `T01-20261125-154350-persistence-v2` | 成员树 T01 持久化助手 v2（`0SB6GF52000ZC`） | 撤销未接收分配：`thread not loaded`，投递 pending；清除 1 条未完成投递，未见接收或代码变更。 |
| 2026-11-25 16:02:22 | T01 | `T01-20261125-155559-persistence-v3` | 助手1（`0SB6JNN1M026P`，`group/ds`） | 共享 daemon 已就绪，交接 seq 711 已 received；分配修订 1，基线 `6b96615`。 |
| 2026-11-25 16:28:00 | T01 | `T01-20261125-155559-persistence-v3` | 助手1（`0SB6JNN1M026P`，`group/ds`） | 撤销修订 1 分配。此前已确认原执行轮次 `interrupted`、会话 `idle`；独立组取代成员自引用，未接受旧交付，保留迁移和工作区差异供重新核对。不重派。 |
| 2026-11-25 16:38:36 | T01 | `T01-20261125-163836-group-persistence` | 助手1（`0SB6JNN1M026P`，`group/ds`） | 按用户「继续派发任务」登记修订 2；沿用共享 daemon 会话，使用隔离工作区和独立测试库。前置 task 无，实际基线与记录位置见 T01。 |
| 2026-11-25 16:43:01 | T01 | `T01-20261125-163836-group-persistence` | 助手1（`0SB6JNN1M026P`，`group/ds`） | Conflua 交接 seq 714（`0SB6XCETR00VZ`）已入队，未确认消费；由 Codex 向同一会话提醒处理同一编号，确认新轮次启动。未清除或启动旧队首，不另行分配。 |
| 2026-11-25 16:51:10 | T01 | `T01-20261125-163836-group-persistence` | 助手1（`0SB6JNN1M026P`，`group/ds`） | 核对 seq 715（`0SB6ZW3X4001V`）及 T01 落盘记录，修订、授权、执行者和隔离基线一致，登记 `running`；未接受交付或放行 T02。 |
| 2026-11-25 18:45:09 | T01 | `T01-20261125-163836-group-persistence` | 助手1（`0SB6JNN1M026P`，`group/ds`） | 核对 seq 720（`0SB7R5YHM00RY`）及实际交付，进入 `submitted` 审查；复现三项问题，退回 `running`，沿用原编号和隔离工作区。不合入、不放行 T02。 |
| 2026-11-25 19:12:36 | T01 | `T01-20261125-163836-group-persistence` | 助手1（`0SB6JNN1M026P`） | 核对 seq 722（`0SB7Z8NER0385`）及返工交付，从 `submitted` 复审为 `accepted`。归档实际版本，未合入、未操作运行服务或真实库。 |
| 2026-11-25 20:23:43 | T02 | `T02-20261125-202343-group-service` | 助手1（`0SB6JNN1M026P`，`group/ds`） | 按用户 seq 724（`0SB8G82ZG038Q`）「派发T02」分配修订 2。复用空闲共享 daemon 原会话，确认模型为 `group/ds`；在已接受 T01 的隔离基线串行实施，仅授权 T02。 |
| 2026-11-25 20:49:40 | T02 | `T02-20261125-202343-group-service` | 助手1（`0SB6JNN1M026P`） | 用户明确「不用分派任务了，自行推进」；中断原助手恢复轮次，核定无有效接收或产品交付，撤销原分配。 |
| 2026-11-25 20:51:02 | T02 | `T02-20261125-205102-self` | 主责架构（`0SB63FM740110`） | 主责在已接受的 T01 隔离基线上接手直接实施；不分派助手。 |
| 2026-11-25 21:12:53 | T02 | `T02-20261125-205102-self` | 主责架构（`0SB63FM740110`） | 审查 T02 实际差异、静态检查与封存交付，通过局部业务验收。按用户最新检查边界，移除本轮新增的集成用例，变更未合入，整体验证未启动。 |
| 2026-11-25 21:15:00 | T03 | `T03-20261125-211500-self` | 主责架构（`0SB63FM740110`） | 依据 T02 accepted 封存版本直接接手核心消息路由；用户要求不分派、专注核心能力。HTTP、UI、CLI/MCP 和对应测试留待后续明确授权。 |
| 2026-11-25 21:51:02 | T03 | `T03-20261125-211500-self` | 主责架构（`0SB63FM740110`） | 用户要求「推进实现，提高完成度」。主责继续补齐 HTTP，接受后按 DAG 自行接入 CLI/MCP 与 Web；仍不新增或执行集成、并发、UI、接口测试。 |
| 2026-11-25 22:48:00 | T07 | `T07-20261125-224800-self` | 主责架构（`0SB63FM740110`） | 用户追加会话树节点拖拽需求并要求继续实现。仅修改隔离工作区 Web 交互，复用成员/组 PATCH；不新增后端、数据库字段或测试类别。 |
| 2026-11-25 23:29:00 | T03 | `T03-20261125-211500-self` | 主责架构（`0SB63FM740110`） | 补记 HTTP 和路由的局部审查结论，供 CLI、MCP 和 Web 复用；未做接口或整体验证。 |
| 2026-11-25 23:29:00 | T04 | `T04-20261125-self-client` | 主责架构（`0SB63FM740110`） | 补记主责自行实施和实际交付，未将修正后未重跑的接口断言标为通过。 |
| 2026-11-25 23:29:00 | T05 | `T05-20261125-self-web` | 主责架构（`0SB63FM740110`） | 补记主责自行实施和 Web 基础树的静态审查结论。 |
| 2026-11-25 23:29:00 | T07 | `T07-20261125-224800-self` | 主责架构（`0SB63FM740110`） | 主责复查实现和静态检查，接受局部交付；未合入或部署。 |

## 验证与审查

各节点按验收归属记录实际检查、版本和未运行项；[验证记录](../verification/20261125-member-tree-routing.md)区分开发服务恢复证据与新方案验收。整体重点是数据库衔接、树写入和发布的失败原子性、历史快照、两个发布选择集合的幂等比对，以及所有入口同版本集成。

## 2026-11-26 工作区归并

用户授权「先把有用的东西，拿进 member tree worktree 里，然后再清理主目录」。本轮沿用 Implementation，由主责串行执行工作区归并，不启动整体 Verification 或助手分配。

- 基线仍为 `6b96615`。前序临时归并素材位于 `D:/SourceCodes/mywork/conflua-transfer-20261126-1030`，仅用于核对原成员树差异，不再作为主目录当前内容的覆盖源。用户已明确主目录仍在工作、无须备份，本轮没有继续创建备份；主目录后续由其他工作产生的暂存内容不作修改。
- 先将成员/会话操作、频道与事务修复、帮助及过程文档归并到 `D:/SourceCodes/mywork/conflua-member-tree-t01`，保留组树、路由、历史快照及拖拽实现。共享成员 DTO、服务、HTTP、CLI/MCP 和 Web 根据各自语义合并，不整文件覆盖。
- 独立组取代运行时 `parent_member_id`。实际清理主目录五处：`src/conflua/domain/rooms/models/rooms.py`、已由其他工作搬迁的 `src/conflua/infrastructure/persistence/schema/models.py`、`src/conflua/infrastructure/persistence/schema/mappers.py`、`web/src/services/roomApi.ts`、`web/tests/fixtures/room.ts`。保留 `0006_member_tree` 原文和主目录 `member_tree_20261125` head；worktree 保留 `0007_member_groups` 及 `member_groups_20261125` head，未执行数据库迁移。
- 清理前核对源文件哈希，源文件出现新改动时先重新合并，不覆盖并行会话工作。仅运行 Python/Web 静态检查，不新增或执行集成、并发、UI、接口测试；不操作真实库、运行服务、Git 提交或分支。
- 当前结果：已将主目录截至本轮核对时的会话操作、CLI/MCP/Skill、Web 删除组合、SQLite/事务和频道改动归并到 worktree；高风险共享文件保留成员树字段、组路由和拖拽，同时接入统一添加/移除会话契约。主目录仍在持续工作，后续 ORM、错误契约等重构留在主目录，没有用旧快照覆盖，也不持续复制未完成的重构。
- worktree 检查：`uv run --locked mypy src tests`、`uv run --locked ruff check src tests`、`uv run --locked ruff format --check src tests`、`git diff --check`、Web `typecheck`、`lint`、`format` 均通过。没有运行单元、集成、并发、UI 或接口测试，没有启动服务、操作真实数据库或现用会话。
- 主目录清理：依据实时文件重新核对并移除 `parent_member_id` / `parentMemberId` / `members_parent` 的业务模型、映射、Web 类型和 fixture 残留；保留当前 ORM 重构、会话操作、迁移链和过程文档。主目录全量 Mypy 仍有并行 ORM 重构已有的 repository `session` 类型错误，未在本轮扩大范围修复；其 Web typecheck、lint、format 通过。
- 清理文件的局部证据：主目录三个 Python 文件的 Mypy、Ruff、格式通过，运行代码与 Web 中不再出现旧父成员字段；域模型和 fixture 已回到清理基线。主目录全量格式检查当时还报告并行 ORM repository 文件未格式化，该文件未由本轮修改。两边 `git diff --check` 通过；未暂存、提交或创建分支。
- 先前临时归并目录仍保留：删除该目录的操作被自动审批审查以“被策略阻止”拒绝，未改用其他方式删除。不影响上述归并和主目录代码清理。本轮主目录当前暂存差异已经包含独立组 schema、ORM、mapper、repository 和前向迁移；没有从基于旧 ORM 的 worktree 复制这些后端文件，也没有执行数据库迁移。

## 2026-11-26 主目录集成

用户要求「推进合并」后，主责在主目录 `develop` / `40b300e` 上将成员树 Web 能力接入当前应用；成员树 worktree 仍为 detached `6b96615`，保留其状态，不提交、不建分支、不创建主目录备份。

- 主目录已有的暂存后端差异提供组持久化、成员归属、消息组快照、子树路由、HTTP、CLI/MCP 契约和 `member_groups_20261125` 迁移。本轮保留这些现有改动，未覆盖主目录 ORM 重构，也未操作数据库或运行服务。
- 接入组/成员树投影、组管理和归属表单、双类型消息目标、组选择草稿与历史快照，以及成员和组的父级拖拽。拖拽复用现有成员/组 PATCH；校验自身及后代目标、顶层移出、失败后刷新；无组时保留本机成员排序。
- 更新成员/路由帮助，说明组的子树投递与拖拽归属语义。保留主目录已有成员删除/会话操作代码，不搬入无关的 worktree 删除或 API 测试变更。
- Web `typecheck`、本轮影响文件 ESLint、Prettier 检查及工作区 `git diff --check` 通过。按用户约定未运行单元、集成、并发、UI、接口测试；未运行全量后端检查。暂存区既有 `docs/task/20261125-member-tree-routing/T01-persistence.md` 在 `git diff --cached --check` 中仍报告文件尾空行，本轮未改动该预存任务文档。
- 这是 T05/T07 在主目录的代码集成和静态检查记录，不是 T06 整体验证；T06 仍待后续授权，迁移与运行环境尚未验证。
