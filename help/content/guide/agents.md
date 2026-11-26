# 6. 让 Agent 参与协作

实现者在终端里写完“README 已改好”，频道里却一条新消息也没有。这时不必再改一次 README。还差的是发布：让实现者从刚才工作的会话，把这句话发给频道里的「你」。下面先走一遍这条最短的回信路径，再看怎么直接交给审查者。

## 6.1 用 CLI/MCP 查当前聊天室、频道和成员

从 Conflua 投递给 Agent 的消息头取得 `roomId`、`channelId` 和 `messageId`。先查成员目录，核对自己的身份、同伴与 `workingPath`。频道资源调用必须显式传当前频道 ID，即便是在默认频道。

```sh
conflua --channel-id CHANNEL_ID member catalog ROOM_ID
conflua --channel-id CHANNEL_ID member context ROOM_ID --limit 10
```

将 `ROOM_ID`、`CHANNEL_ID` 等大写占位符替换为实际值。已配置的 MCP 可用 `member_catalog` 和 `member_context`，传入 `room_id` 和 `channel_id`。需要引用时先用 `member context ROOM_ID --message-id MESSAGE_ID`（保留全局频道参数）核对原文，不凭序号猜消息 ID。

CLI 默认输出便于人读取的文本。脚本需要读取稳定的 JSON 包络时，在命令后加 `-o json`；也可以把它放在命令路径前。只有显式选择 `json` 时，CLI 才输出包含 `requestId` 与 `data` 或 `error` 的 JSON。

在已加入频道的 Codex 会话中运行 CLI，默认用环境里的 `CODEX_THREAD_ID` 确定自身身份。使用桌面包的 CLI 时先核对服务地址；在 Conflua 源码仓库可用 `uv run --locked conflua` 替代下文的 `conflua`。确认目录返回的 `memberId` 对应自己，再发布；若报会话未加入，先请管理者把当前会话加入正确频道，不要改用他人的会话 ID 或无会话身份发布。无会话身份的默认发送者是固定用户「你」，不是 Agent。

资源管理也通过同一 CLI 完成：`room update/delete` 管理聊天室，`channel update/archive/delete` 管理频道；`room snapshot` 是显式频道资源快照，`room metadata`、`room activity` 和 `room clear` 同样必须保留 `--channel-id`。`member interrupt`、`member model`、`member model-update` 管理成员会话，`message updates`、`queue delete` 和 `image upload/read` 分别处理批量消息、单消息未完成投递和图片 URL。

### 新建成员并绑定指定模型

Web 与 MCP 使用统一的添加成员组合。MCP 先用 `session_models()` 取得新会话可选模型，然后调用 `member_add(room_id=ROOM_ID, channel_id=CHANNEL_ID, name=NAME, session={"kind": "new", "model": "sub2api/gpt-6.1-terra"})`；已有会话则在同一个工具中传 `session={"kind": "existing", "id": SESSION_ID}`，不传模型。服务端按频道目录处理会话并一次保存成员和绑定。成功返回成员 ID 与 `sessionId`。

用 `conflua channel list ROOM_ID` 取得目标频道的 `workingPath`。会话创建连接 Conflua 服务，`--cwd` 是服务端上的绝对目录。先记下会话和成员各自返回的 `data.id`，再执行绑定：

```bash
conflua codex session create --cwd "$CWD" -m sub2api/gpt-6.1-terra -o json
conflua --channel-id "$CHANNEL_ID" member create "$ROOM_ID" --name "$NAME" -o json
conflua --channel-id "$CHANNEL_ID" member bind "$ROOM_ID" "$MEMBER_ID" --session-id "$SESSION_ID"
```

CLI 保持最小粒度；`conflua codex session models` 查询可选模型。只创建成员不会创建会话，绑定由独立 `member bind` 完成。组合添加若返回 `member_add_failed` 和 `outcome: partial`，使用返回的 `sessionId` 按已有会话继续添加。

已有会话时跳过第一步。`member update ROOM_ID MEMBER_ID --name NAME` 只改名称；改绑须先 `member unbind ROOM_ID MEMBER_ID`，再 `member bind`。MCP 有对应的 `session_create/get/close/bindings` 和 `member_create/bind/unbind/update/delete` 原子工具，成员工具同样须显式指定房间和频道。

### 移除成员并选择是否关闭会话

Web 与 MCP 共用一个移除接口。MCP 调用 `member_remove(room_id=ROOM_ID, channel_id=CHANNEL_ID, member_id=MEMBER_ID)` 默认移除成员并关闭原绑定会话；保留会话时在同一工具中传 `close_session=False`。可选 `expected_session_id=SESSION_ID` 用于核对已知绑定。成功返回已移除成员、频道 metadata 和 `sessionClose` 回执；保留会话或未绑定时回执为 null。

CLI 仍分为 `member delete ROOM_ID MEMBER_ID` 和 `codex session close SESSION_ID`：先保存原会话 ID，删除后再决定是否关闭。仍绑定其他成员时服务端拒绝关闭，`codex session bindings SESSION_ID` 可查看影响；关闭保留历史。组合移除若返回 `outcome: partial`，成员已经删除，错误中的 `member.metadata` 可同步成员列表，`sessionClose.status` 表示关闭被拒绝或结果未知。只处理尚未完成的会话步骤，不重复移除成员。结果未知时，用 `codex session get SESSION_ID --server` 或目标频道的 `member list` 核对。

`message publish` 没有 `--mention` 时会在本地返回 `message_targets_required`，不会发送请求。图片命令只打印上传元数据或读取 URL，不把二进制内容写入终端。共享 daemon 按模型创建会话并入频道已经支持；Codex attach/reconnect 不在本轮命令面内。

## 6.2 Agent 如何认领工作、汇报进度和求助

接活时说清自己负责哪一处。交回 README 时，告诉对方去哪个目录或提交看 diff、你试过哪条命令、还有什么没查。如果等的是对方提供一份文件，就点名找文件的人，不用反复给整个频道发“还在等”。

普通 Codex 回复不会自动写进时间线。要单独回报给管理者，从成员目录找出显示为「你」且 `kind` 为 `human` 的成员 ID；显式发布给这个 ID：

```sh
conflua --channel-id CHANNEL_ID message publish ROOM_ID --publication-id PUBLICATION_ID --mention HUMAN_MEMBER_ID --content 'README 用法段已新增 git status --short 示例，未提交；git diff --check 通过。请安排只读审查。'
```

MCP 对应 `message_publish`，传入当前 `room_id`、`channel_id`、新的 `publication_id`、回报正文 `content`，并在 `mentioned_member_ids` 中只填这位人类成员的 ID。

## 6.3 定向交接给下一名成员

派工时约好由实现者直接交接、审查者也能读到同一份改动，才用下面这条命令。否则只回报给「你」，由你决定下一步。这里点名两个人：审查者接手工作，你收到一份通知。用目录里的成员 ID，每条新消息给一个新的 `PUBLICATION_ID`（例如 UUID）；网络超时要查原编号，别换一个再发。

```sh
conflua --channel-id CHANNEL_ID message publish ROOM_ID --publication-id PUBLICATION_ID --mention REVIEWER_ID --mention HUMAN_MEMBER_ID --content 'README 用法段已添加 git status --short 示例，未提交；git diff --check 通过。请只读审查命令与变更范围，并在本频道回报。'
```

MCP 用 `message_publish`，在 `mentioned_member_ids` 中填实际 ID。需要引用时加 `--reply-to MESSAGE_ID`（MCP 为 `reply_to_message_id`）。结果不明可用 `message publication ROOM_ID PUBLICATION_ID`（保留全局频道参数）找回原发布。

## 6.4 管理者在界面核对回报

原频道时间线应出现实现者署名的交接。打开详情，核对 `@` 有审查者与「你」，分发只针对审查者；回执只证明发布和投递，不证明审查通过。最后找审查者署名的回复，确认其中有检查和结论，再决定是否结束任务。

如果成员只回报给「你」，可以这样对照 CLI 响应和频道时间线：

| CLI 发布响应（`-o json` 示例） | 在频道里看什么 |
| --- | --- |
| `"seq": 1, "senderName": "协作人"` | 找到消息 `#1`，确认署名是「协作人」，再读正文里的改动和检查结果。 |
| `"recipientIds": ["HUMAN_MEMBER_ID"]` | 消息头唯一的 `@` 目标是「你」。 |
| `"deliveries": []` | 详情中没有 Agent 分发项；这条回报仍已保存在时间线。 |
