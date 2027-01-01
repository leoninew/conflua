---
name: conflua
description: 使用 Conflua MCP/CLI 管理聊天室、频道、成员、全局智能体偏好、能力目录和智能体会话（Codex / Antigravity / Grok Build / Claude Code），或处理聊天室消息、定向通信、派发任务与交接时使用。
---

# Conflua 协作

Conflua 将聊天室消息路由到 Codex、Antigravity、Grok Build 或 Claude Code 会话。你在当前会话完成工作，任何需要让用户或同伴看到的信息都必须显式调用 `message_publish`（或 `conflua message publish`），普通模型输出不会进入聊天室。

## 了解当前聊天室

投递正文后空一行，接一行以空格分隔的 `key:value` 元数据（正文为空时只有元数据行）：

```text
<正文>

channelId:<channel_id> messageSeq:<seq> sender:<name>（<sender_id>） recipient:<name>（<recipient_id>）
```

- `messageSeq` 在各频道内从 1 独立递增；跨频道投递时在 `sender:...` 与 `recipient:...` 之间额外附带 `senderChannelId:<源频道ID>`（同频道投递格式不变）；引用消息时行尾追加 `referMessageSeq:<序号>`，可用 `message_get` 或 `member_context` 查原文。
- 用 `member_catalog(channel_id=CH)` 查 `roomId`、`workingPath`（频道实际执行目录，区别于房间规范目录 `workspacePath`）、自身成员身份及活跃同伴（含固定人类成员 `用户`）；用 `member_tree(channel_id=CH)` 查完整分组与成员列表。
- 所有频道作用域工具/CLI 均须显式传 `channel_id`（CLI `--channel-id` 或 `CONFLUA_CHANNEL_ID`）；当前会话身份由 MCP/CLI 自动识别。优先用已连接的 Conflua MCP，CLI 需机器读取 `{requestId, data|error}` 时加 `-o json`。
- 普通频道沿用房间目录，仅 worktree 频道有独立 `workingPath`。同一会话可加入多个**同 `workingPath`** 的频道（同频道仅限一个活动成员）；跨目录绑定已有会话会被拒绝（`session_directory_mismatch`）。

## 添加频道或 Worktree 开启新任务（必读）

管理类工具（`member_add`、`member_tree`、`member_sessions`、成员/分组管理、`channel_skills`、`member_mcp`、**`task_list` / `task_get` / `task_create` / `task_update` / `task_delete`**）以及只读消息查询（`message_list`、`message_get`、`conflua message list/get/updates`）支持**跨频道与跨项目**调用，无需先加入目标频道（目标归档频道仍只读拒写 `409 channel_archived`，未注册会话报 `404 session_not_found`，跨项目/跨频道 `task_create` 自动回退 `createdByMemberId` 为目标频道固定人类成员）；`message_publish`、`message_publication_get` 与 `image_upload` 支持**同项目（同 `room_id`）跨频道**调用（同会话加入多个同项目活跃频道时传 `source_channel_id` / `--source-channel-id` 消歧，跨项目仍报 `session_not_joined`）；其余依赖目标频道成员身份的协作工具（`member_context`、`member_catalog` 等）仍要求调用者已加入目标频道。内置默认直聊项目（`roomKind: "direct"`，界面本地化「对话 / Chats」）受系统保护：不可删除、不可修改工作目录（`409 system_room_protected`），也不可创建 Git Worktree 频道（`409 worktree_not_supported`），其 `repositoryKey` 恒为空。

收到“添加频道”或“添加 Worktree 开启新任务”的需求时，按 `use_worktree` 严格区分两种走法：

### 场景 A：新频道与当前会话的 `workingPath` 相同（常见：从普通频道建 `use_worktree=False` 普通新频道）
1. 调 `channel_create(room_id=ROOM, name=NAME, use_worktree=False)` 建频道，得到 `NEW_CH` 并核对 `NEW_CH.workingPath` 与当前会话 `workingPath` 一致。
2. 如需自己进入 `NEW_CH`，先用 `member_sessions(channel_id=NEW_CH, runtime=RUNTIME)` 查到当前会话的 `id`，再调 `member_add(channel_id=NEW_CH, name=NAME, session={"kind": "existing", "id": SESSION_ID, "runtime": RUNTIME})` 加入；也可直接用 `kind="new"` 建其他成员。
3. 自己加入后，即可在 `NEW_CH` 中 `message_publish` 与管理任务。

### 场景 B：新频道与当前会话的 `workingPath` 不同（建 `use_worktree=True` 独立 Worktree，或从 Worktree 频道建普通新频道）
`NEW_CH` 与当前会话目录不同，**禁止**把当前会话（或其他不同目录的已有会话）以 `kind="existing"` 加入 `NEW_CH`（必然报 `session_directory_mismatch`），且 `member_context` / `member_catalog` 仍需目标频道内成员执行（`task_*` 已支持跨频道/跨项目管理）。

正确步骤（注意区分新频道 `NEW_CH` 与当前原频道 `OLD_CH`）：
1. 调 `channel_create(room_id=ROOM, name=NAME, use_worktree=True, worktree_name=SLUG, base_branch=BASE)`（或按需 `use_worktree=False`）建频道；可先调 `room_worktree_context(room_id=ROOM)` 查主仓当前分支与可选基准分支。启用 worktree 时 `worktree_name` 推荐传可读英文短名（如 `ai-mcp`），会在主仓同级目录创建 `<parent>/<repo>-<slug>` 与分支 `conflua/<slug>`（不传时自动推导短名）；`base_branch` 留空沿用主仓当前 `HEAD` 并自动记录分支名，传入不存在引用直接报 `worktree_base_branch_not_found` 而绝不静默回退 `HEAD`。记下 `NEW_CH`、分支、`baseBranch` 与 `workingPath`。
2. 跨频道调 `member_add(channel_id=NEW_CH, name=NAME, session={"kind": "new", "runtime": RUNTIME, ...})` 在新目录创建主责/执行成员（先查 `session_models`；若用户指定了运行时且返回项存在 `isDefault: true`——已配置默认模型或自动取第 1 个已启用模型——可直接采用或省略 `model`，无需追问；仅在未指定运行时或目标 Agent 无可用模型时向用户确认；`kind` 必须是 `"new"`）。
3. 需直接启动时，可跨频道调 `message_publish(channel_id=NEW_CH, publication_id=..., content=..., mentioned_member_ids=[NEW_MEMBER_ID], source_channel_id=OLD_CH?)`（同一会话在同项目仅加入 1 个活跃频道时可省略 `source_channel_id`，多频道时必填）投递启动指令；随后**必须**回到**当前原频道 `OLD_CH`** 调 `message_publish(channel_id=OLD_CH, ...)` 向 `@用户` 知会新频道名/ID/分支/`workingPath`、已建成员、跨频道投递接收人与消息 `#seq` 及投递目的（若未自动投递，则仍附一段可复制的交接提示词）。

- **Worktree 目录约定**：无论通过 Conflua 建频道还是手工建独立 worktree，均统一建在主仓同级目录 `<parent>/<repo>-<slug>`（不建在用户目录或仓库内部子目录）；不建频道时也可用本机 CLI `conflua worktree create <slug> [--repo PATH] [--branch NAME] [--base-branch REF]`（非强制；从已有 linked worktree 执行时，仍以主仓库名建同级 `<parent>/<repo>-<slug>`，默认起始提交取当前 checkout 的 `HEAD`，传 `--base-branch` 时严格解析并记录 `baseBranch`）。

## 管理成员与智能体会话

`member_add` 覆盖三种场景（`runtime` 可选 `codex`/`antigravity`/`grok`/`claude`，默认 `codex`）：
- **添加会话**：先 `session_models(runtime=RUNTIME)` 查模型、`isDefault`、`configuredReasoningEffort`、`effectiveReasoningEffort` 与 `supportedReasoningEfforts`，再 `member_add(channel_id=CH, name=NAME, session={"kind": "new", "runtime": RUNTIME, "model": MODEL?, "reasoningEffort": EFFORT?})`（在目标频道 `workingPath` 建会话并绑定，默认 `hosting_mode="managed"`；省略 `model` 时服务端自动采用已配置的默认模型或第 1 个已启用/可选模型，仅无可用模型时返回 `422`；省略 `reasoningEffort` 时自动采用该模型的设置页配置或默认 `"high"`）。
- **已有会话**：仅限同 `workingPath` 会话；先 `member_sessions(channel_id=CH, runtime=RUNTIME)` 筛选，再 `member_add(channel_id=CH, name=NAME, session={"kind": "existing", "id": SESSION_ID, "runtime": RUNTIME, "hostingMode": "managed"|"external"})`（不传模型或推理强度；外部终端/IDE 中正在交互的会话必须传 `"external"` 防止 Conflua 二次拉起子进程撞车）。
- **未绑定成员**：省略 `session`，后续用 `member_bind(..., hosting_mode="managed"|"external")` 绑定。

| 动作 | MCP | CLI（原子命令） |
| --- | --- | --- |
| 查模型 / 候选会话 | `session_models(runtime=..., include_all=False)` / `member_sessions(channel_id=CH, runtime=...)` | `conflua session models [--runtime ...] [--all]` / `conflua member sessions --channel-id CH [--runtime ...]` |
| 添加成员 / 独立建会话 | `member_add(channel_id=CH, name=..., session=..., group_id=...)` / `session_create(cwd=..., model?=..., runtime=..., reasoning_effort?=...)` | `session create [--model ...]` + `member add --new [--model ...]` 或 `member create` + `member bind [--hosting-mode managed\|external]` |
| 绑定 / 解绑 / 查绑定 | `member_bind(..., hosting_mode=...)` / `member_unbind` / `session_get` / `session_bindings` | `conflua member bind/unbind` / `conflua session get/bindings S` |
| 改资料 / 分组 / 托管模式 / 迁移频道 / 会话名 | `member_update(channel_id=CH, member_id=M, name=..., group_id=..., clear_group=..., hosting_mode=..., target_channel_id=..., session_name=...)` | `conflua member update M --channel-id CH [--name ...] [--group-id ...\|--ungroup] [--hosting-mode managed\|external] [--target-channel-id CH2]` / `conflua session rename S --name NAME` |
| 中断 / 恢复 / 关会话 / 换模型 | `member_interrupt` / `member_resume` / `member_close_session` / `member_model` / `member_model_update` | `conflua member interrupt/resume/close-session/model/model-update M --channel-id CH ...` |
| 移除成员 / 关闭孤儿会话 | `member_remove(channel_id=CH, member_id=M, close_session=True\|False)` / `session_close(session_id)` | `conflua member delete M --channel-id CH` / `conflua session close S` |
| 本机工具（不连服务） | `codex_queue_list(session_id)` | `conflua migrate`、`conflua codex models/session/queue`、`conflua agy models/session`、`conflua worktree create <slug> [--repo PATH] [--base-branch REF]` |

- 成员名去首尾空白后须为 1–80 字符且不含空白字符；改绑先 `member_unbind` 再 `member_bind`（新绑定失败不会恢复旧绑定）；仅 Codex 支持 `session_name` 改名，其余运行时只读。跨频道迁移传 `target_channel_id`（仅限同聊天室同 `workingPath` 活跃非归档频道，不关闭原会话，不能与非空 `group_id` 同传，迁出后自动移出原分组并在目标频道生成新 `memberId`；目标频道存在同名或同会话成员时拒绝）。
- `member_resume` 恢复原绑定会话（对 `offline` 的托管会话有效，在线/忙碌时直接返回）；`member_close_session` 关闭空闲成员当前运行会话并同步所有关联频道为离线，保留成员与绑定关系（忙碌时拒绝，后续可随时 `member_resume`）；`member_interrupt` 仅中断当前轮次；`member_model_update` 仅影响后续轮次。
- **部分失败与未知结果统一规则**：
  - `member_add_failed` 且 `outcome: partial`：会话已建、成员回滚，改用返回的 `sessionId` 走 `kind="existing"` 补绑，勿重复建会话。
  - `member_update_partial`：成员资料变更或跨频道迁移已保存（见 `error.details.member`），按 `error.details.sessionRenameError` 单独处理改名。
  - `member_remove`、`member_group_delete`、`channel_archive`、`channel_delete`、`room_delete` 默认 `close_session=True`（关闭无其他活跃绑定的会话，均保留历史；传 `close_session=False` 保留会话）。返回 `outcome: partial`（`member_group_removal_partial` / `channel_archive_partial` / `channel_delete_partial` / `room_delete_partial`）时主体删除/归档已完成，**勿重复删除**，仅按 `error.sessionClose`、`sessionCloseFailures`（`unknown` 先用 `session_get` 核对）及 `worktreeCleanupFailure`（含 `stage`、`code`、`path`、`branch`，如关会话失败跳过清理 `worktree_cleanup_skipped_session_open`、移除目录/删分支失败或超时 `worktree_operation_uncertain`）人工核对并清理残留目录或分支。
  - 写操作结果未知时勿盲目重试，先用 `channel_get`、`session_get`、`member_tree` 或 `message_publication_get` 核对。

## 管理全局偏好、分组与能力目录

| 动作 | MCP | CLI |
| --- | --- | --- |
| 读写全局偏好 | `preferences_get()` / `preferences_update(language, theme, user_name, <rt>_path, <rt>_permission, <rt>_models, <rt>_default_model, <rt>_model_reasoning_efforts, <rt>_https_proxy)` | `conflua preferences get` / `update [--<rt>-path ...] [--<rt>-permission ...] [--<rt>-models IDS] [--<rt>-default-model ID] [--<rt>-model-reasoning-efforts JSON] [--<rt>-https-proxy URL]` |
| 应用 Codex 代理 | `preferences_apply_codex_proxy(confirmed=True)` | `conflua preferences apply-codex-proxy --confirm` |
| 查技能 / 成员 MCP | `channel_skills(channel_id=CH, force_reload=False, runtime=...)`（`runtime` 支持单端或多端列表取交集） / `member_mcp(channel_id=CH, member_id=M)` | `conflua channel skills --channel-id CH [--runtime ...]` / `conflua member mcp M --channel-id CH` |
| 成员树与分组 | `member_tree` / `member_group_create` / `member_group_update(..., move_to_root=True)` / `member_group_delete(..., close_session=...)` | `conflua member tree` / `member group create/update/delete ...` |

- `<rt>` 为 `codex`/`antigravity`/`grok`/`claude`：`models` 传 `[]`（CLI `""`）恢复全部模型；`default_model` 传 `""` 清空（取消勾选当前默认模型时会自动清空）；`model_reasoning_efforts` 传 `{"<modelId>": "<effort>"}`（空串值删单条、`{}` 或 CLI `""` 清空全部，未配置时默认 `"high"` 若模型支持）；`https_proxy` 仅接受 `http(s)://host[:port]`，传 `""` 清空并继承服务环境；`user_name` 传 `""` 恢复默认名。Antigravity/Grok/Claude 在下次启动或查模型时生效；Codex 需用户明确授权后调 `preferences_apply_codex_proxy(confirmed=True)` 重启共享 daemon。
- 成员是叶节点不可作父组；`clear_group`/`move_to_root` 不与目标 `group_id` 同传。删除分组前先用 `member_tree` 核对授权范围：MCP `member_group_delete` 默认 `confirm_contents=True` 会一并删除下级组与成员；CLI `member group delete` 不传 `--confirm-contents` 仅删空组。

## 管理聊天室、频道、消息与任务

| 协作动作 | MCP | CLI |
| --- | --- | --- |
| 聊天室增改查删 | `room_list/create/update` / `room_worktree_context(room_id)` / `room_delete(room_id, close_session=...)` | `conflua room list/create/update/delete` / `conflua room worktree-context ROOM` |
| 频道生命周期 | `channel_list(room_id, status=active\|archived\|all, keyword, limit)` / `channel_get/create/update/clear` / `channel_worktree_removal_preview(channel_id)` / `channel_delete(..., remove_worktree=..., delete_branch=..., force_delete_branch=...)` / `channel_archive/unarchive` | `conflua channel list/get/create [--base-branch]/update/worktree-preview/delete [--remove-worktree --delete-branch --force-delete-branch]/clear/archive/unarchive` |
| 上下文与消息 | `member_catalog` / `member_context(message_id\|message_seq\|keyword\|before_seq\|after_seq, limit)` / `message_list` / `message_get` | `conflua member catalog/context` / `conflua message list/get/updates/delete` |
| 发布 / 找回 / 传图 | `message_publish(..., capabilities=..., source_channel_id=...)` / `message_publication_get(..., source_channel_id=...)` / `image_upload(file_path, channel_id)` | `conflua message publish [--mention/--group/--skill/--mcp-server/--source-channel-id]` / `publication [--source-channel-id]` / `image upload` |
| 投递队列 | `queue_list` / `queue_clear(clear_codex=...)` / `queue_delete(message_id\|message_seq)` | `conflua queue list/clear [--clear-codex]/delete` |
| 外部收件箱（`external`） | `inbox_pull(channel_id=CH, limit=50)` / `inbox_ack(channel_id=CH, delivery_ids=[...], up_to_seq=SEQ)` | `conflua inbox pull --channel-id CH [--limit N] -o json` / `conflua inbox wait --channel-id CH [--timeout 300] [--watch-tasks] [--task-id ID...] [--auto-ack] -o json` / `conflua inbox ack --channel-id CH [--delivery-id ID...] [--up-to-seq SEQ]` |
| 频道任务 | `task_list` / `task_get` / `task_create` / `task_update` / `task_delete` | `conflua task list/get/create/update/delete/clear` |

- **归档、恢复与 Worktree 删除清理**：`channel_archive` 只归档非默认频道，归档后只读但仍可读历史消息和任务；`channel_unarchive` 可传 `name` 避开重名（worktree 目录缺失时禁止恢复，且不自动复活旧会话）。删除 worktree 频道需一并清理目录/分支时，先调 `channel_worktree_removal_preview(channel_id)` 检查脏状态与分支合并状态；脏工作区一律拦截不提供强删，未合并分支仅在用户明确二次确认后传 `force_delete_branch=True`。
- **发布与投递规则**：
  - 每次新发布生成唯一 `publication_id`，显式传 `mentioned_member_ids` 和/或 `mentioned_group_ids`（展开去重排除自己及同一 `session_id` 后至少 1 位接收人，否则报 `no_other_recipients`；回复人类请 `@` `用户`）。引用（`reply_to_message_seq` / `reply_to_message_id`）不继承接收人；可传 `capabilities=[{"type": "skill"|"mcp_server", "id": ID, "name": NAME}]`。
  - **跨频道投递与知会用户规范**：`message_publish` / `message_publication_get` / `image_upload` 支持同项目（同 `room_id`）跨频道调用（多活跃频道消歧时传 `source_channel_id` / `--source-channel-id`，否则报 `409 ambiguous_source_channel`）；跨项目仍拒绝（`404 session_not_joined`），归档目标频道只读拒写（`409 channel_archived`）。**凡通过 skill / CLI / MCP 发起跨频道投递，必须在原频道或合适位置向 `@用户` 知会目标频道、接收人、消息 `#seq` 与投递目的，严禁静默跨频道串联或无意义的跨频道“收到”循环。**
  - 仅 `kind=agent` 成员进入投递队列（Codex 走共享 daemon，Antigravity/Grok/Claude 走托管进程，Grok 与 Claude 忙时在 Conflua 等待空闲）。`queued`/`received`/空队列均不证明任务完成；历史投递从 `message_get` 的 `deliveries` 读取。
  - `queue_clear(clear_codex=true)` 仅在用户明确授权时调用，不中断运行中轮次。
  - `member_context` 单条查询与其他筛选互斥，`before_seq` 与 `after_seq` 二选一，limit 1..200。
- **任务规则**（界面「流程」页签）：`task_list/get/create/update/delete` 支持跨频道/跨项目调用（归档频道只读拒写 `409 channel_archived`，未知会话 `404 session_not_found`，跨项目/跨频道创建时 `createdByMemberId` 自动回退目标频道固定人类成员）；状态为 `todo`/`in_progress`/`blocked`/`done`/`cancelled`；`T1` 对应 `task_seq=1`；`parent_task_id`（拆解）与 `depends_on_task_ids`（前置依赖，传 `[]` 清空）须各自无环；改状态不会自动发消息通知成员。

## 外部非托管会话与收件箱（`hosting_mode="external"`）

当你在**外部终端 / IDE** 运行交互式会话并以成员身份加入 Conflua 频道时，必须声明 `hosting_mode="external"`（通过 `member_add(kind="existing", ...)`、`member_bind` 或 `member_update`）：

- **防双进程碰撞**：发给 `external` 成员的 `@` 消息会以 `delivery_mode="pull"` 落入收件箱并推送频道事件，Conflua **绝不自动 `spawn` 或 `session/resume`** 第二进程，删除/归档时也不会误杀外部终端；`member_resume` / `member_close_session` / `member_interrupt` 会返回 `409 external_member_operation_unsupported`。即使外部会话误标为 `managed`，近期携带 `X-Conflua-Session-Id` 活跃的会话也会触发运行时防呆拦截（`409 external_session_active`）。
- **收件箱拉取与事件驱动等待**：
  - `conflua inbox pull --channel-id CH [-o json]`（或 MCP `inbox_pull`）：读取未确认的 `@自己` 消息及快照 `eventId`。
  - `conflua inbox wait --channel-id CH [--timeout 300] [--watch-tasks] [--task-id ID...] [--auto-ack] -o json`：采用**零漏消息两段式算法**（先查存量未确认收件箱，有则立刻返回；无则从快照 `eventId` 订阅频道事件流，命中有新消息或 `--watch-tasks` 关注的终态 `done`/`blocked` 时即退出并输出 JSON；超时返回 `{"reason":"timeout","items":[],"tasks":[]}` 且退出码为 `0`）。长阻塞等待只走 CLI 后台任务，不通过易超时的 MCP 调用。
  - `conflua inbox ack --channel-id CH [--delivery-id ID...] [--up-to-seq SEQ]`（或 MCP `inbox_ack`）：幂等确认已处理投递（将 `queued` 推进为 `received`）。
- **四端适用策略**：

| 运行时 | 推荐模式 | 身份发现与唤醒方式 |
| --- | --- | --- |
| **Antigravity (`agy`)** | **首选 `external` + 后台 `inbox wait`** | 自动读取 `ANTIGRAVITY_CONVERSATION_ID` / MCP `_meta.conversationId`；用后台 `run_command` 挂起 `conflua inbox wait --channel-id CH --watch-tasks -o json`，触发即自动唤醒新一轮。 |
| **Claude Code (`claude`)** | **首选 `external` + 后台 `inbox wait`** | 启用 Conflua 插件后，`SessionStart` Hook 自动将 `session_id` 写入 `$CLAUDE_ENV_FILE`（`CONFLUA_SESSION_ID`）；用 `Bash`（`run_in_background: true`）挂起 `conflua inbox wait --channel-id CH --watch-tasks -o json` 实现零轮询唤醒。 |
| **Codex (`codex`)** | **共享 daemon 走 `managed`，独立实例用 `external`** | 同连共享 daemon 时走原生 `managed` 排队投递（不打断当前轮次）；独立实例或非共享模式声明 `external` 防碰撞，按需用 `inbox pull` / 短超时 `wait` 查收。 |
| **Grok Build (`grok`)** | **`external` 防碰撞 + 手动/短轮询拉取（优先作 `managed` Worker）** | 外部终端声明 `external` 杜绝碰撞并显式传 `--session-id` 调 `inbox pull`；因缺少异步后台命令完成唤醒，外部主责体验较弱，优先以 `managed` Worker 形态运行。 |

## 进行协作

需要四阶段正式意图、计划与验证文档时使用 [Flow](../flow/SKILL.md)；担任任务主责统筹（拉人、拆解、审查与收口）时使用 [Lead](../lead/SKILL.md)；运行或治理多语言质量门禁时使用 [Check](../check/SKILL.md)；按用户授权基于最终暂存 diff 生成提交说明并提交时使用 [Commit](../commit/SKILL.md)。仅在存在交叉修改、接口依赖、阻塞、范围变化或需他人行动/知情时发布消息，汇报带结果、证据与版本，避免无意义的“收到”循环确认。
