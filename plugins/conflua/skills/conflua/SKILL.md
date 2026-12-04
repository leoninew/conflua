---
name: conflua
description: 使用 Conflua MCP/CLI 管理聊天室、频道、成员、全局智能体偏好、能力目录和智能体会话（Codex / Antigravity / Grok Build / Claude Code），或处理聊天室消息、定向通信、派发任务与交接时使用。
---

# Conflua 协作

Conflua 将聊天室消息路由到 Codex、Antigravity、Grok Build 或 Claude Code 会话。你在当前会话完成工作，通过 MCP 或 CLI 向协作者发布需要共享的信息。托管的 Grok Build 和 Claude Code 会话通过 `CONFLUA_SESSION_ID` 取得成员身份，忙碌时新消息在 Conflua 中等待当前轮次结束。

## 了解当前聊天室

投递正文后空一行，接一行以空格分隔的 `key:value` 元数据。正文为空时只发送元数据行。

```text
<正文>

channelId:<channel_id> messageSeq:<seq> sender:<name>（<sender_id>） recipient:<name>（<recipient_id>）
```

`messageSeq` 是频道内从 1 递增的序号。引用消息时行尾追加 ` referMessageSeq:<序号>`，可用 `message_get(channel_id=..., message_seq=...)` 或 `member_context(channel_id=..., message_seq=...)` 查原文。每个会话只看到自己的 `recipient`。投递元数据中的成员引用先移除历史成员名中的空白，超长时按服务端配置（默认 40 字符）截断并加 `…`，最后附上完整 `（<id>）`。常规界面展示成员名时也按同一配置阈值截断，只有投递元数据在名称后附加 ID。

用 `member_catalog(channel_id=CHANNEL)` 获取 `roomId`、说明、频道工作目录、自身成员身份和活跃同伴，用 `member_tree(channel_id=CHANNEL)` 查完整分组与成员列表。所有频道作用域工具和 CLI 命令直接按 `channel_id`（CLI `--channel-id` 或 `CONFLUA_CHANNEL_ID`）定位，省略频道返回 `channel_required`。MCP 与 CLI 自动识别当前会话身份（Codex：`threadId`/`CODEX_THREAD_ID`，Antigravity：`conversationId`/`CONFLUA_SESSION_ID`/`ANTIGRAVITY_CONVERSATION_ID`，Grok Build / Claude Code：`CONFLUA_SESSION_ID`）。

优先使用已连接的 Conflua MCP，也可使用 `conflua` CLI。CLI 默认输出文本，需机器读取 `{requestId, data|error}` 时显式加 `-o json`（可放命令路径前或末尾）。Skill 不注册额外工具，目录以 `tools/list` 为准；更新插件后重开会话生效。

`channel_list(room_id, status="active", keyword=None, limit=None)` 发现频道（`status` 可选 `"active"`、`"archived"` 或 `"all"`，默认 `"active"`，支持按名称关键词和数量上限筛选）；catalog 的 `workspacePath` 是房间规范目录，`workingPath` 才是频道执行目录（`rawWorkspacePath` 仅用于查看/编辑）。普通频道沿用房间目录，仅 worktree 频道保存独立目录。同一会话可加入多频道，但在同一频道只能绑定一个活动成员。消息 `seq` 在各频道内独立递增；成员、消息、队列和图片均以频道为范围。

## 管理成员与智能体会话

CLI 提供原子命令，Web、MCP 和 skill 提供组合流程。MCP 的 `member_add` 统一覆盖三种场景，`runtime` 可选 `"codex"`、`"antigravity"`、`"grok"` 或 `"claude"`，默认 `"codex"`。

- 新建会话：先用 `session_models(runtime=RUNTIME)` 查模型及 `defaultReasoningEffort` / `supportedReasoningEfforts`，再调 `member_add(channel_id=CHANNEL, name=NAME, session={"kind": "new", "model": MODEL, "runtime": RUNTIME, "reasoningEffort": EFFORT})`（`reasoningEffort` 可省）。服务端在目标频道工作目录建会话并绑定。
- 已有会话：先用 `member_sessions(channel_id=CHANNEL, runtime=RUNTIME)` 选可用会话，再调 `member_add(channel_id=CHANNEL, name=NAME, session={"kind": "existing", "id": SESSION_ID, "runtime": RUNTIME})`（不传模型或推理强度）。
- 未绑定成员：省略 `session`（`member_add(channel_id=CHANNEL, name=NAME)`），后续可用 `member_bind` 绑定。

移除成员统一用 `member_remove(channel_id=CHANNEL, member_id=MEMBER_ID)`，默认关闭绑定会话；保留会话传 `close_session=False`，可传 `expected_session_id` 核对绑定。返回已删除成员、metadata 和 `data.sessionClose`（`"closed"`、原会话失效时 `"not_found"`，保留或未绑定时为 null）。

CLI 使用原子步骤组合（先经 `channel list` 取 `workingPath` 作服务端绝对 `CWD`，服务端会话统一用 `conflua session`；`conflua codex` 与 `conflua agy` 仅用于本机诊断，不连 Conflua 服务）：

```bash
conflua session models --runtime antigravity -o json
conflua session create --cwd "$CWD" --runtime antigravity -m gemini-3-flash --reasoning-effort medium -o json
conflua member create --channel-id "$CHANNEL" --name "$NAME" -o json
conflua member bind "$MEMBER_ID" --channel-id "$CHANNEL" --session-id "$SESSION_ID" --runtime antigravity
```

| 动作 | MCP | CLI（原子命令） |
| --- | --- | --- |
| 查新建会话模型与推理强度 | `session_models(runtime=RUNTIME, include_all=False)` | `conflua session models [--runtime codex\|antigravity\|grok\|claude] [--all]` |
| 查频道成员与分组 | `member_tree(channel_id=CH)` / `member_catalog(channel_id=CH)` | `conflua member list/tree/catalog --channel-id CH` |
| 查频道候选会话 | `member_sessions(channel_id=CH, runtime=RUNTIME)` | `conflua member sessions --channel-id CH [--runtime codex\|antigravity\|grok\|claude]` |
| 添加成员（新建/已有/未绑定） | `member_add(channel_id=CH, name=NAME, session=..., group_id=G)` | `session create` + `member create` + `member bind` |
| 独立新建服务端会话 | `session_create(cwd=CWD, model=MODEL, runtime=..., reasoning_effort=...)` | `conflua session create --cwd CWD -m MODEL [--runtime ...] [--reasoning-effort ...]` |
| 绑定 / 解绑已有会话 | `member_bind` / `member_unbind` | `conflua member bind M --channel-id CH --session-id S [--runtime ...]` / `unbind` |
| 查服务端会话与跨频道绑定 | `session_get(session_id, runtime=...)` / `session_bindings(session_id)` | `conflua session get/bindings SESSION_ID` |
| 本机运行时排障（不连服务） | `codex_queue_list(session_id)`（Codex 等待项） | `conflua codex models/session/queue`、`conflua agy models/session` |
| 改成员名称、分组或绑定会话名 | `member_update(channel_id=CH, member_id=M, name=..., group_id=..., clear_group=..., session_name=...)` | `conflua member update M --channel-id CH [--name ...] [--group-id ...] [--ungroup]` / `conflua session rename SESSION_ID --name NAME` |
| 中断当前轮次 | `member_interrupt(channel_id=CH, member_id=M)` | `conflua member interrupt M --channel-id CH` |
| 恢复成员已绑定的会话 | `member_resume(channel_id=CH, member_id=M)` | `conflua member resume M --channel-id CH` |
| 查/改模型与推理强度 | `member_model` / `member_model_update(channel_id=CH, member_id=M, session_id=S, model=..., reasoning_effort=...)` | `conflua member model M` / `member model-update M --session-id S -m MODEL [--reasoning-effort ...]` |
| 移除成员 / 关闭孤儿会话 | `member_remove(channel_id=CH, member_id=M, close_session=True\|False)` / `session_close(session_id)` | `conflua member delete M --channel-id CH` / `conflua session close S` |

- `session_models` 默认按全局偏好中的可用模型列表过滤。传 `include_all=True`（CLI `--all`）可查询运行时提供的全部模型。
- 创建或修改成员时，名称去除首尾空白后须为 1–80 字符，且不能含空格、制表符或其他空白字符。展示与投递引用截断阈值同服务端配置（默认 40 字符）。
- `member_update` 的 `session_name` 用于修改该成员绑定的 Codex 会话名。省略时保持原名，Antigravity、Grok Build 和 Claude Code 会话名为只读。直接改指定会话可用 `conflua session rename SESSION_ID --name NAME`。会话名上限由服务端配置（默认 40 字符），可通过 `GET /api/app` 的 `sessionNameMaxLength` 查询。收到 `member_update_partial` 时，成员资料已经保存，按 `error.details.sessionRenameError` 单独处理改名失败。
- 改绑先 `member_unbind` 再 `member_bind`，非 Codex 运行时须传对应的 `runtime`（`"antigravity"`、`"grok"` 或 `"claude"`）。新绑定失败后旧绑定不会恢复。同频道不可重复绑定同一会话。
- Antigravity、Grok Build 和 Claude Code 没有托管连接时显示 `offline`。`member_resume` 恢复原绑定会话，已在线或忙碌时直接返回并保留当前轮次。原会话已归档或失效时返回错误，恢复操作只适用于原会话。
- `member_remove` 返回 `outcome: partial` 时成员已删，不要重复移除，仅按 `error.sessionClose` 处理原 `sessionId`；仍有其他绑定不会强关，`unknown` 先查 `session_get`，勿盲目重试 close。
- Codex 通过共享 daemon 归档并卸载，Antigravity、Grok Build 和 Claude Code 关闭托管进程。均保留历史。服务端在关闭前只复核活跃频道的绑定。
- `member_add` 返回 `member_add_failed` 且 `outcome: partial` 时会话已建、成员回滚，改用 `session={"kind": "existing", "id": SESSION_ID, "runtime": RUNTIME}` 继续，勿重复建会话。结果未知时不要重试写操作：用 `session_get`（含 `runtime`、`model`、`reasoningEffort`）、`member_sessions` 或 `member_tree` 核对。
- `queue_list` 列出 Conflua 未完成投递。`codex_queue_list` 查询本机 Codex daemon 等待项，无正文且无需 Conflua 上下文，不支持时返回 `codex_queue_unsupported`。Antigravity 与 Grok 通过 ACP 直连投递，Claude Code 通过托管 `stream-json` 进程直连投递。Antigravity 支持轮次内追加；Grok 与 Claude Code 正在发送提示或执行轮次时，后续消息在 Conflua 等待会话空闲。`member_interrupt` 只中断当前轮次。`member_model_update` 的 `session_id` 核对绑定，模型与 `reasoning_effort` 仅影响后续轮次。

## 管理全局偏好与能力目录

| 动作 | MCP | CLI（原子命令） |
| --- | --- | --- |
| 读全局偏好与 Agent 配置 | `preferences_get()` | `conflua preferences get` |
| 改语言/主题/Agent 路径与权限 | `preferences_update(language=..., theme=..., codex_path=..., codex_permission=..., antigravity_path=..., antigravity_permission=...)` | `conflua preferences update [--language ...] [--theme ...] [--codex-path ...] [--codex-permission full-access\|workspace-write\|read-only] [--antigravity-path ...] [--antigravity-permission full-access\|sandbox-auto\|accept-edits\|plan]` |
| 配置 Grok 路径与权限 | `preferences_update(grok_path=..., grok_permission=...)` | `conflua preferences update [--grok-path ...] [--grok-permission full-access\|default]` |
| 配置 Claude Code 路径与权限 | `preferences_update(claude_path=..., claude_permission=...)` | `conflua preferences update [--claude-path ...] [--claude-permission full-access\|accept-edits\|default]` |
| 配置 Agent 可用模型 | `preferences_update(codex_models=..., antigravity_models=..., grok_models=..., claude_models=...)` | `conflua preferences update [--codex-models IDS] [--antigravity-models IDS] [--grok-models IDS] [--claude-models IDS]` |
| 配置 Agent `HTTPS_PROXY` | `preferences_update(codex_https_proxy=..., antigravity_https_proxy=..., grok_https_proxy=..., claude_https_proxy=...)` | `conflua preferences update [--codex-https-proxy URL] [--antigravity-https-proxy URL] [--grok-https-proxy URL] [--claude-https-proxy URL]` |
| 应用已保存的 Codex 代理 | `preferences_apply_codex_proxy(confirmed=True)` | `conflua preferences apply-codex-proxy --confirm` |
| 查频道技能目录 | `channel_skills(channel_id=CH, force_reload=False, runtime=RUNTIME)` | `conflua channel skills --channel-id CH [--force-reload] [--runtime codex\|antigravity\|grok\|claude]` |
| 查成员 MCP 服务目录 | `member_mcp(channel_id=CH, member_id=M)` | `conflua member mcp M --channel-id CH` |

- 更新 Codex、Antigravity、Grok 或 Claude Code 的路径或权限后，新建或后续重连的托管会话按新偏好启动。
- Grok 与 Claude Code 代理格式和清空规则与 Antigravity 相同。查询模型、启动托管进程和桌面启动时同步插件均使用已配置的代理。
- `codex_https_proxy`、`antigravity_https_proxy`、`grok_https_proxy` 和 `claude_https_proxy` 仅接受仅含主机与可选端口的 `http://` 或 `https://` 地址（不含凭据、路径或查询串）；传 `""` 清空并继承 Conflua 服务进程环境，省略则保留原设置。Antigravity、Grok 和 Claude Code 在下一次启动受管进程或查询模型时生效；Codex 保存后不会自动重启共享 daemon，仅在用户明确授权时调用 `preferences_apply_codex_proxy(confirmed=True)`（CLI `--confirm`）重启默认套接字对应的共享 Codex daemon（可能中断运行中的会话）。
- `codex_models`、`antigravity_models`、`grok_models` 和 `claude_models` 接受模型 ID 列表。CLI 接受逗号分隔的模型 ID。传 `[]`（CLI 空字符串）恢复对应运行时的全部模型，省略该字段则保留原设置。
- `channel_skills(channel_id=CH, runtime="claude")` 与 `member_mcp(channel_id=CH, member_id=M)` 支持查询 Claude Code 托管会话可用的技能与 MCP 服务目录。
- 发布消息可通过 MCP `message_publish(..., capabilities=[{"type": "skill"|"mcp_server", "id": ID, "name": NAME}])` 或 CLI `--skill ID[=NAME]` / `--mcp-server ID[=NAME]` 附带能力引用。

## 管理分组与选择接收人

用 `member_tree(channel_id=CH)` 取 `{groups, members}` 真实 ID；成员是叶节点不可作父组。

| 动作 | MCP | CLI |
| --- | --- | --- |
| 读成员树 | `member_tree(channel_id=CH)` | `conflua member tree --channel-id CH` |
| 建/改/移至顶层 | `member_group_create` / `member_group_update(..., move_to_root=True)` | `member group create/update ... [--parent-group-id P \| --root]` |
| 删分组及内容 | `member_group_delete(channel_id=CH, group_id=G, close_session=True\|False)` | `member group delete G --channel-id CH --confirm-contents [--no-close-session]` |
| 成员归组/取消 | `member_update(..., group_id=G \| clear_group=True)` | `member update M --channel-id CH [--group-id G \| --ungroup]` |

`member_add` 可传 `group_id`。更新成员或组时省略分组字段表示保持，`clear_group`/`move_to_root` 不可与目标组 ID 同传；拒绝同级重名、循环移动和跨频道父组。删除前用成员树核对授权：`member_group_delete` 默认删下级组与成员并关闭不再有绑定的会话（传 `close_session=False` 或 CLI `--no-close-session` 可保留会话；CLI 不传 `--confirm-contents` 仅删空组）。返回 `member_group_removal_partial` 时删除已完成，按 `sessionCloseFailures` 排查，勿重复删。

发布传 `mentioned_member_ids` 和/或 `mentioned_group_ids`（CLI `--mention` / `--group`）；组在发布时展开子树并排除发送者。响应保留显式组选择、`groupMentions` 快照和实际 `recipientIds`。结果未知查原 `publication_id`，不换目标重发；引用不继承接收人。

## 管理聊天室与频道

通过 `channel_list(room_id)` 按 `isDefault: true` 找默认频道，用 `member_catalog(channel_id=CH)` 找 `kind: "human"` 的“用户”真实 ID。`channel_create`（MCP 与 CLI 均）自动领号并创建一次；结果未知时用 `error.channelId` 调 `channel_get` 核对，勿重复创建或自动清 Git 目录。

`channel_archive` 只归档非默认频道，保留记录与目录。默认 `close_session=True`，关闭已无活跃频道绑定的关联会话。传 `close_session=False`（CLI `--no-close-session`）可保留会话。已归档频道处于只读态（常规频道写操作与运行时会话查询返回 `channel_archived`，编辑频道元数据沿用兼容码 `channel_unavailable`），即使原 worktree 目录已移除仍可读取历史消息与任务；可用 `channel_delete` 直接软删除，或用 `channel_unarchive`（可选传 `name` 避开重名冲突）恢复为活跃状态（worktree 目录缺失时禁止恢复，返回 `channel_directory_missing`；恢复不会自动复活旧会话）。

返回 `channel_archive_partial` 且 `outcome: partial` 时，频道已归档。按 `sessionCloseFailures` 逐个排查，`unknown` 先用 `session_get` 核对原会话。保持频道归档状态，单独处理未关闭的会话。

`room_delete` 软删除聊天室、活跃频道、Agent 成员和待投递记录。默认 `close_session=True`，关闭原活跃频道下已无其他活跃聊天室绑定的会话。传 `close_session=False`（CLI `--no-close-session`）可保留会话。

返回 `room_delete_partial` 且 `outcome: partial` 时，聊天室已删除。按 `sessionCloseFailures` 逐个排查，`unknown` 先用 `session_get` 核对原会话，勿重复删除聊天室。

| 协作动作 | MCP | CLI |
| --- | --- | --- |
| 列出、创建与更新聊天室 | `room_list/create/update` | `conflua room list/create/update` |
| 删除聊天室 | `room_delete(room_id=ROOM, close_session=True\|False)` | `conflua room delete ROOM [--no-close-session]` |
| 频道生命周期与清理 | `channel_list(room_id=ROOM, status=..., keyword=..., limit=...)` / `channel_get/create/update/delete/clear` | `conflua channel list ROOM [--status active\|archived\|all] [--keyword TEXT] [--limit N]`、`create ROOM`，`get/update/delete CH`，`clear/snapshot/metadata/activity/events --channel-id CH` |
| 归档 / 恢复非默认频道 | `channel_archive(channel_id=CH, close_session=True\|False)` / `channel_unarchive(channel_id=CH, name=...)` | `conflua channel archive CH [--no-close-session]` / `conflua channel unarchive CH [--name NAME]` |
| 同伴与自身可见上下文 | `member_catalog` / `member_context(message_id\|message_seq\|keyword\|before_seq\|after_seq)` | `conflua member catalog/context --channel-id CH` |
| 查频道消息 / 单条与历史投递 | `message_list` / `message_get(message_id\|message_seq)`（含完整 `deliveries`） | `conflua message list/get [ID \| --message-seq SEQ]/updates --channel-id CH`、`delivery list/get` |
| 队列查询 / 清空 / 删单条 | `queue_list` / `queue_clear(clear_codex=...)` / `queue_delete(message_id\|message_seq)` | `conflua queue list/clear [--clear-codex]/delete [ID \| --message-seq SEQ]` |
| 发布 / 找回原发布 | `message_publish(..., capabilities=...)` / `message_publication_get` | `conflua message publish [--mention/--group/--skill/--mcp-server]` / `message publication ID` |
| 上传图片 | `image_upload(file_path, channel_id)` | `conflua image upload --file PATH` / `image read IMAGE_ID` |

`image_upload` 读本机文件返 URL 与 Markdown。`queue_list` 只含未删的 `pending`/`submitting`/`queued` 消息；单条消息的历史投递（含 `deletedAt`）直接从 `message_get` 返回的 `deliveries` 字段读取。

## 管理频道任务

`Task` 记录当前频道的工作进展。状态为 `todo`、`in_progress`、`blocked`、`done`、`cancelled`。`T1` 表示当前频道中 `seq=1` 的任务，MCP 传 `task_seq=1`，CLI 传 `--task-seq 1`。`Delivery` 记录消息投递事实。修改任务状态时，需要通知成员的话另行发布消息。

| 动作 | MCP | CLI |
| --- | --- | --- |
| 查询任务 | `task_list` | `conflua task list` |
| 查看单条 | `task_get` | `conflua task get TASK_ID` 或 `conflua task get --task-seq SEQ` |
| 创建 | `task_create` | `conflua task create` |
| 更新 | `task_update` | `conflua task update TASK_ID` 或 `conflua task update --task-seq SEQ` |
| 删除 | `task_delete` | `conflua task delete TASK_ID` 或 `conflua task delete --task-seq SEQ` |
| 批量清理 | 使用 Web 面板或 CLI | `conflua task clear` |

MCP 传 `channel_id`。CLI 传 `--channel-id` 或使用 `CONFLUA_CHANNEL_ID`，需要结构化输出时加 `-o json`。MCP 查看、更新和删除使用 `task_id` 或 `task_seq` 二选一。

- 父任务表示拆解关系，前置依赖表示执行顺序。MCP 使用同频道的任务 ID 填写 `parent_task_id` 和 `depends_on_task_ids`。CLI 使用 `--parent-task-id` 和可重复的 `--depends-on`。更新时传 `depends_on_task_ids=[]` 或使用 CLI 的 `--clear-dependencies` 清空依赖。父子链和前置依赖各自必须无环。执行者开工前检查前置任务的状态。
- 主责创建并用 `assignee_member_id` 指派任务。执行者推进自己名下的任务，遇阻时更新状态和备注，交付后通知主责验收。
- 频道清空、归档、删除或成员移除后，任务数据和已有指派仍保留。显式删除会移除关联依赖边，并将仍保留的子任务提升至最近保留的祖先。批量清理默认针对 `done` 和 `cancelled`。

## 进行协作

通过意图、计划、实施和验证组织变更，或需要按计划派发任务与审查交付时，使用同一插件的 [SpecFlow](../specflow/SKILL.md)。担任任务主责统筹角色（需拉起或编排其他角色会话、拆解派发并验收交付）时，使用同一插件的 [Lead](../lead/SKILL.md)。

- **沟通判断**：仅当存在交叉修改、接口依赖、阻塞、范围影响或需他人行动/知情时沟通；独立工作留在本会话。
- **认领与汇报**：认领写明范围、产物与所需配合（无排他锁）；仅在实质进展、阻塞、范围变化或交接时发布结果、证据与对应版本，日志和思考过程留在本会话；但需要让用户或同伴看到的进度与结论必须显式调用 `message_publish`（或 `conflua message publish`），不要只在本地 CLI/TUI 中输出普通回复。
- **延迟、求助与回应**：有延迟或冲突迹象时用 `messageId`/`messageSeq` 核对原文，后决定覆盖旧要求；求助直接 @ 负责成员并附引用；处理有明确动作的消息，避免无意义循环确认。

## 发布与查阅规则

每次新发布生成唯一 `publication_id`，接入层自动填入自身身份：

- 显式指定 `mentioned_member_ids` 和/或 `mentioned_group_ids`，展开去重并排除自己后至少有一位实际接收人。
- 固定人类成员“用户”（`kind=human`）不绑定智能体会话，始终可作为接收对象；仅 `kind=agent` 成员会进入 Agent 投递队列（Codex 走共享 daemon 排队，Antigravity / Grok / Claude Code 走托管进程直连投递）。
- `queued`（外部队列入队）与 `received`（输入匹配或直连提交）均不代表任务完成；空队列也不能证明全部完成。
- `queue_clear` 仅在用户授权范围内调用：默认仅清 Conflua 未完成 Agent 投递；仅获授权时设 `clear_codex=true`（CLI `--clear-codex`）删除匹配回执的 Codex 等待项（对非 Codex 运行时无外部等待项可删），不中断运行中轮次；未知结果勿盲目重试。
- 引用可传 `reply_to_message_seq`（`--reply-to-seq`）或 `reply_to_message_id`（`--reply-to`），不继承接收人；普通模型输出不会自动发布；发布结果未知时用原 `publication_id` 找回，勿换号重发。
- `member_context` 仅返回自身可见消息，单条查询（`message_id`/`message_seq`）与其他筛选互斥；列表默认 50、最多 200 条，`before_seq` 与 `after_seq` 二选一。
