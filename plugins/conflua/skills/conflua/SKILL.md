---
name: conflua
description: 收到 Conflua 聊天室消息或需要使用其 MCP/CLI 与成员协作时使用，支持了解聊天室、认领工作、汇报进度、求助、交接和定向通信。
---

# Conflua 协作

Conflua 将聊天室消息路由到当前 Codex 会话。你在当前会话完成工作，通过 MCP 或 CLI 向协作者发布需要共享的信息。

## 了解当前聊天室

投递正文前包含 `roomId`、`channelId`、`messageId`、房间内 `seq`、保存时的 `createdAt`、`sender: <sender_name>（<sender_id>）` 和 `recipient: <recipient_name>（<recipient_id>）`；接收人是当前投递到的会话成员。同一消息投递给多个会话时，每个会话只显示自己的接收人信息。消息引用了其他消息时，`recipient` 后另有一行 `referTo: <被引用消息 ID>`，用 `message_get` 读取该消息核对上下文。用 `member_catalog(room_id, channel_id=channelId)` 获取聊天室说明、频道工作目录、自己的成员身份和同伴。CLI 为 `conflua --channel-id CHANNEL member catalog ROOM`。MCP 接入层自动识别当前 Codex 会话。同一会话在不同频道的身份按当前 `roomId/channelId` 解析。

优先使用已连接的 Conflua MCP，也可使用已配置的 `conflua` CLI。后续仅在需要更新目录信息时重新查询。CLI 默认输出人类可读文本；需要机器读取 `{requestId, data}` 或 `{requestId, error}` 时显式添加 `-o json`。MCP `structuredContent` 仍使用结构化结果。`-o json` 可以放在命令路径前或末尾。

所有频道资源工具必须显式携带消息中的 `channel_id`，默认频道也不例外。CLI 的 `--channel-id CHANNEL` 是全局参数，放在命令组前，也可通过 `CONFLUA_CHANNEL_ID` 配置。省略频道返回 `channel_required`；不要从消息 ID、目标成员或界面最近选择猜频道。房间和频道管理使用各自接口。

`channel_list(room_id)` 用于发现频道；catalog 的 `workspacePath` 是房间规范工作目录，`workingPath` 才是本频道执行目录。房间的 `rawWorkspacePath` 保留用户输入，仅用于查看和编辑，不作为业务工作目录。普通频道沿用房间规范工作目录，只有独立 worktree 频道保存自己的目录。同一会话可加入多个频道，但在同一频道只能绑定一个活动成员。添加成员时按当前频道工作目录查询候选会话，不保存会话目录，也不会自动移动会话。消息 `seq` 在房间全局递增，频道内出现间隔正常；成员、消息、队列和图片均以频道为范围。

## 管理成员与 Codex 会话

CLI 提供原子操作；Web、MCP 和 skill 组合产品流程。添加成员默认新建共享 daemon 会话，也可以绑定已有会话，两种选择共用一个 `member_add` 工具与 HTTP 入口：

- 新建会话：通过 `session_models()` 取得模型，再调用 `member_add(room_id=ROOM, channel_id=CHANNEL, name=NAME, session={"kind": "new", "model": "sub2api/gpt-6.1-terra"})`。服务端使用目标频道的工作目录创建共享 daemon 会话并保存成员绑定。
- 已有会话：通过 `member_sessions` 选择可用会话，再调用 `member_add(room_id=ROOM, channel_id=CHANNEL, name=NAME, session={"kind": "existing", "id": SESSION_ID})`。不传模型，也不重新创建会话。

成功返回成员 `data.id`、绑定的 `data.sessionId` 和频道 `data.metadata`。显式管理底层资源时仍可调用 `session_create`、`member_create`、`member_bind`。`member_create` 只创建未绑定成员；Web 不提供未绑定选项。

移除成员使用同一个组合工具 `member_remove(room_id=ROOM, channel_id=CHANNEL, member_id=MEMBER_ID)`，默认关闭其绑定会话；用户明确保留会话时传 `close_session=False`。可传 `expected_session_id=SESSION_ID` 核对已知绑定，关闭目标始终来自实际移除的成员，不能指定另一会话。成功返回已删除成员和频道 metadata，`data.sessionClose` 为关闭回执；保留会话或成员未绑定时该字段为 null。

使用 CLI 时，通过 `channel_list` 取得频道真实 `workingPath` 作为服务端绝对 `CWD`，按原子步骤组合。先记录返回的会话和成员 `data.id`，再绑定；已有会话跳过会话创建：

```bash
conflua codex session create --cwd "$CWD" -m sub2api/gpt-6.1-terra -o json
conflua --channel-id "$CHANNEL" member create "$ROOM" --name "$NAME" -o json
conflua --channel-id "$CHANNEL" member bind "$ROOM" "$MEMBER_ID" --session-id "$SESSION_ID"
```

| 动作 | MCP | CLI |
| --- | --- | --- |
| 查新建会话模型 | `session_models()` | `conflua codex session models` |
| 查会话状态 | `session_get(session_id)` | `conflua codex session get SESSION_ID --server` |
| 查跨频道绑定 | `session_bindings(session_id)` | `conflua codex session bindings SESSION_ID` |
| 改成员名称 | `member_update(room_id, channel_id, member_id, name)` | `conflua --channel-id CHANNEL member update ROOM MEMBER_ID --name NAME` |
| 解绑 | `member_unbind(room_id, channel_id, member_id)` | `conflua --channel-id CHANNEL member unbind ROOM MEMBER_ID` |
| 移除并关闭会话 | `member_remove(room_id, channel_id, member_id)` | `member delete` 后独立 `codex session close` |
| 移除并保留会话 | `member_remove(room_id, channel_id, member_id, close_session=False)` | `conflua --channel-id CHANNEL member delete ROOM MEMBER_ID` |
| 原子删除成员 | `member_delete(room_id, channel_id, member_id)` | `conflua --channel-id CHANNEL member delete ROOM MEMBER_ID` |
| 关闭会话 | `session_close(session_id)` | `conflua codex session close SESSION_ID` |

- 改绑先 `member_unbind`，确认成功后再 `member_bind`。解绑保留成员和旧会话；新绑定失败不恢复旧绑定。同一频道不能重复绑定同一会话。
- 用户授权移除成员时，产品默认同时关闭会话，优先调用一次 `member_remove`。使用 CLI 时，先记下成员原 `sessionId`，调用 `member delete` 后核对返回的 ID，再独立调用 `codex session close`；保留会话则省略关闭。可用 `session_bindings` 预览其他绑定，关闭仍由服务端复核。
- `member_remove` 返回 `outcome: partial` 时，`error.member` 与其 metadata 表示成员已经删除，`error.sessionClose.status` 为 rejected 或 unknown。不要再次移除成员；仅处理返回的原 `sessionId`。其他成员仍绑定时不会强制关闭，unknown 先查询会话，不能直接重试 close。
- 关闭通过共享 daemon 归档并确认卸载，保留会话历史；不是删除会话、解绑、删除成员或归档频道。服务端在关闭前再次检查绑定，包含归档频道，不提供强制关闭、永久删除或 attach/reconnect。
- 部分成功时保留已知 ID，只继续未完成的步骤。结果未知时不要重试写操作：会话用 `session_get` 查询原 ID，没有 ID 时查 `member_sessions` 或 daemon 的会话列表；成员用 `member_list` 核对当前状态。查不到不等于写入失败。创建、绑定和消息 `received` 是三个独立结果。
- `member_add` 返回 `member_add_failed` 且 `outcome: partial` 时，会话已经创建、成员保存已回滚；用错误中的 `sessionId` 改为 `session={"kind": "existing", "id": SESSION_ID}` 继续添加，避免再建会话。请求响应丢失时仍按未知结果处理，不自动重试或自动关闭新会话。

旧 `member add` 和 `member create --model` 已移除，脚本改用上述步骤。CLI 的创建/关闭需要连接 Conflua 服务；`codex session get` 不带 `--server` 及 `codex session list` 查询本机 daemon。

通过 `channel_list(room_id)`（CLI `conflua channel list ROOM`）按 `isDefault: true` 找默认频道，用该项的 `id` 访问频道资源。用该频道的 `member_catalog(room_id, channel_id=CHANNEL)`（CLI `conflua --channel-id CHANNEL member catalog ROOM`）查找 `kind: "human"` 的成员，使用返回的真实 `id` 发送定向消息。

用 MCP 创建频道时，先调用 `channel_issue_id(room_id)`，保存 `data.channelId`，再调用一次 `channel_create(room_id, channel_id=CHANNEL, name="API", use_worktree=False, description="")`。领号不会创建频道。CLI `conflua channel create ROOM --name API` 会先领号再创建，可传 `--description`。默认沿用房间原目录，只有显式选择 worktree 才从当前 commit 创建独立目录，不带入未提交文件，也不接受基准提交参数。

创建结果未知时，用原 ID 调用 `channel_get(room_id, channel_id)` 或 `conflua channel get ROOM CHANNEL`；CLI 在创建错误的 `error.channelId` 中返回原 ID。不要重新领号、再次创建或自动接管、清理 Git 目录和分支。频道、固定人类成员与事件由请求事务一起提交。`channel_archive(room_id, target_channel_id)`（CLI `channel archive`）只归档非默认频道，保留成员、消息、投递、目录和分支，不取消待投递内容。

| 协作动作 | MCP 工具 | CLI |
| --- | --- | --- |
| 了解聊天室与同伴 | `member_catalog(room_id, channel_id=CHANNEL)` | `conflua --channel-id CHANNEL member catalog ROOM` |
| 最近相关消息 | `member_context(room_id, channel_id=CHANNEL, limit=20)` | `conflua --channel-id CHANNEL member context ROOM --limit 20` |
| 按消息或关键词查阅 | `member_context`，选 `message_id` 或 `keyword` | 在 `context` 后加 `--message-id MESSAGE` 或 `--keyword TEXT` |
| 查频道消息 | `room_get` / `message_list`，传 `channel_id`，可选 `member_id` 和 `keyword` | `conflua --channel-id CHANNEL room snapshot ROOM` / `conflua --channel-id CHANNEL message list ROOM` |
| 定位单条消息 | `message_get(room_id, message_id, channel_id=CHANNEL)` | `conflua --channel-id CHANNEL message get ROOM MESSAGE` |
| 查当前有效积压 | `queue_list`，传 `channel_id`，可选 `member_id/before_seq/limit` | `conflua --channel-id CHANNEL queue list ROOM`，可加 `--member-id`、`--before-seq`、`--limit` |
| 按范围清空有效积压 | `queue_clear`，传 `channel_id`，可选 `member_id/clear_codex` | `conflua --channel-id CHANNEL queue clear ROOM`，可加 `--member-id`、`--clear-codex` |
| 成员发布 | `message_publish(room_id, publication_id, content, channel_id=CHANNEL, ...)` | `conflua --channel-id CHANNEL message publish ROOM --publication-id ID --content TEXT`，并显式选择目标 |
| 找回原发布 | `publication_get(room_id, publication_id, channel_id=CHANNEL)` | `conflua --channel-id CHANNEL message publication ROOM ID` |
| 核对投递 | `delivery_list` / `delivery_get`，传 `channel_id` | `conflua --channel-id CHANNEL delivery list ROOM MESSAGE` / `conflua --channel-id CHANNEL delivery get ROOM MESSAGE DELIVERY` |

`room_get/message_list` 的 `member_id` 匹配发送者或发布时保存的实际接收人。`keyword` 是正文中的字面子串，最长 200 字符。`member_context` 只查询当前调用成员可见的消息，不等同于频道范围筛选。`queue_list` 只返回包含未删除 `pending`、`submitting` 或 `queued` 投递的消息，按 `seq` 从新到旧分页；历史投递请用 `delivery_list/get`，其中原状态和 `deletedAt` 会保留，历史 `queued` 不一定仍是有效积压。

## 进行协作

- **沟通判断**：仅当工作有交叉修改、接口依赖、阻塞、范围影响，或需要他人采取行动/知情时才向相应成员沟通。相互独立的工作留在各自会话，不要求持续或阶段性频道汇报。
- **认领工作**：若请求来自聊天室或会影响共享工作，明确说明承担范围、预期产物和需要的配合。已有其他人认领同一范围时先协调分工。认领是协作消息，Conflua 没有排他抢占或任务锁。
- **汇报进度**：只在实质进展、阻塞、范围变化或完成需要影响协作者时，发布结果、证据及下一步。交接包含改动范围、实际检查、未验证项和证据对应的代码/文档版本。日志、思考过程及频繁无变化的输出留在本会话。
- **延迟与冲突**：消息有明显延迟、过时或与当前工作冲突迹象时，用 `messageId` 查原文，再按需用 `seq` 或关键词查后续可见背景。只有同一事项的明确后续决定才覆盖旧要求。
- **求助与交接**：直接 @ 负责成员，说明问题、已做的工作、需要对方执行的动作及必要引用。实际调用发布工具，才能让同伴收到消息。
- **回应同伴**：处理有明确动作或待解决问题的消息；普通确认、进度通知不要求层层回复，避免互相确认形成循环。

这些动作均使用普通成员发布，正文自由表达，不需要伪造任务 ID、状态或专用命令。

## 发布与查阅规则

每次新发布生成并保留一个唯一 `publication_id`，调用成员发布工具或命令，接入层自动填入自身发布身份。

- 显式填写 `mentioned_member_ids`；CLI 使用可重复的 `--mention`。Conflua 去重并排除发布者，必须至少有一位实际接收成员。
- 成员目录包含固定的人类成员“你”（`kind=human`），不绑定 Codex 会话，始终是有效接收对象。回复用户时，从目录取得其 ID，放入普通 `mentioned_member_ids`；即使房间只有你这一位 Agent，也可以单独发给用户。
- 只有 `kind=agent` 的接收成员会进入 Codex 投递队列。发给人类成员的消息显示在频道时间线，不生成会话投递；需要同时通知 Agent 时，显式增加对应成员。
- `queued` 表示外部队列已确认入队，`received` 表示原会话输入匹配；二者都不表示模型理解或业务任务完成。空队列也不能证明所有工作完成或所有消息均已接收。
- `queue_clear` 仅在用户要求或明确授权的任务范围内调用。它默认只清理 Conflua 中匹配消息的全部未完成 Agent 投递；成员筛选不是只删该成员的投递。仅在获授权清理实际 Codex 队列时设置 `clear_codex: true`（CLI `--clear-codex`），按范围内的保存回执删除等待项，包括此前已在 Conflua 清空的记录；不影响正在执行的轮次。报告时区分 Conflua 移除消息数与 `codexQueue` 的确认删除、未找到、拒绝、未知和无回执项。未找到不证明已经接收，未知结果不要盲目重试。
- 省略成员筛选表示不按成员缩小查询范围，不是发布广播目标。
- 需要引用时，先用 `member_context` 查到对应消息，再填写 `reply_to_message_id`（CLI `--reply-to`）。引用不会继承接收人；找不到唯一对应消息时不要猜消息 ID。
- 普通会话输出和最终答复不会自动进入聊天室。需要共享的认领、进度和结论必须调用发布；发布成功仅表示已保存，投递状态不代表对方完成工作。
- 发布结果未知时，用相同房间和发布编号找回。不要换编号或因等待较久而自动重发；找回失败也不能推断原发布失败。

`member_context` 不带筛选时返回最近可见消息：自己发布的，或发送时将自己保存为实际接收人的消息。可按字面关键词缩小范围，按消息 ID 查单条。单条查询不搭配其他筛选或游标。列表默认 50、最多 200 条；`before_seq` 与 `after_seq` 二选一，按 `hasMore` 和 `nextBeforeSeq` / `nextAfterSeq` 翻页。CLI 使用对应的连字符参数。
