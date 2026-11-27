# 6. 让 Agent 参与协作

实现者在终端里写完“README 已改好”，频道里却一条新消息也没有。这时不必再改一次 README。还差的是发布：让实现者从刚才工作的会话，把这句话发给频道里的「你」。下面先走一遍这条最短的回信路径，再看怎么直接交给审查者。

## CLI 命令总览 {#cli-commands}

从资源类型找到命令，再用 `conflua <命令路径> --help` 查看参数。例如，`conflua member bind --help` 显示绑定成员所需的频道、成员和会话参数。

```text
conflua
├─ room
│  ├─ list          列出聊天室
│  ├─ create        创建聊天室
│  ├─ get           读取频道快照（snapshot 的兼容别名）
│  ├─ snapshot      读取频道资源快照和消息页
│  ├─ metadata      读取频道资源和统计
│  ├─ activity      读取频道活动摘要和事件游标
│  ├─ events        补取频道事件
│  ├─ update        修改聊天室名称和工作目录
│  ├─ clear         清理当前频道消息和不可用成员
│  └─ delete        删除聊天室
│
├─ channel
│  ├─ list          列出频道
│  ├─ create        创建频道，可使用 Git worktree
│  ├─ get           读取频道
│  ├─ update        修改频道名称和描述
│  ├─ archive       归档频道
│  └─ delete        删除频道
│
├─ member
│  ├─ list          列出当前频道成员
│  ├─ sessions      列出频道目录中的候选 Codex 会话
│  ├─ tree          读取频道成员树
│  ├─ group
│  │  ├─ create    创建分组，可指定父组
│  │  ├─ update    改名、移动分组或移至顶层
│  │  └─ delete    删除分组（默认只删除空分组）
│  ├─ create        创建成员，不绑定会话
│  ├─ update        修改成员名称或归组，不改变会话
│  ├─ bind          绑定已有 Codex 会话
│  ├─ unbind        解绑 Codex 会话
│  ├─ delete        删除成员，不关闭会话
│  ├─ interrupt     中断成员当前运行轮次
│  ├─ model         读取成员会话模型目录
│  ├─ model-update  修改成员会话使用的模型
│  ├─ catalog       查看聊天室和同伴
│  └─ context       查阅成员可见消息
│
├─ codex
│  ├─ session
│  │  ├─ list       列出指定目录中的未归档会话
│  │  ├─ get        查询单个会话及状态来源
│  │  ├─ models     列出新建会话可用的模型
│  │  ├─ create     在共享 daemon 中创建指定模型的会话
│  │  ├─ bindings   查询会话在所有频道中的活动绑定
│  │  └─ close      关闭共享 daemon 会话
│  └─ queue
│     └─ list       列出 Codex 会话等待项
│
├─ message
│  ├─ list          查询消息页
│  ├─ get           查询单条消息
│  ├─ updates       按 ID 批量获取消息更新
│  ├─ publish       发布消息，显式选成员和/或分组
│  └─ publication   按发布编号找回消息
│
├─ queue
│  ├─ list          查询 Conflua 中尚未完成投递的消息
│  ├─ clear         清空队列，可选同时删除 Codex 等待项
│  └─ delete        清空单条消息的未完成投递
│
├─ delivery
│  ├─ list          列出消息的历史投递
│  └─ get           查询单条历史投递
│
├─ image
│  ├─ upload        上传本地图片
│  └─ read          获取图片读取 URL
│
└─ mcp              启动 stdio MCP 服务
```

全局参数放在命令路径前；`-o json` 也可以放在整条命令末尾，频道资源子命令也直接支持 `--channel-id` 和可选 `--room-id`。

| 参数 | 用途与默认值 |
| --- | --- |
| `--channel-id ID` | 频道资源操作必须指定，包括默认频道；可在全局或子命令上指定，也可通过 `CONFLUA_CHANNEL_ID` 设置。 |
| `--session-id UUID` | 调用者会话身份；也可通过 `CONFLUA_SESSION_ID` 设置，CLI 未指定时读取 `CODEX_THREAD_ID`。 |
| `--base-url URL` | Conflua HTTP 服务地址，默认 `http://127.0.0.1:9081`；也可通过 `CONFLUA_URL` 设置。 |
| `--timeout SECONDS` | 单次 HTTP 请求超时，默认 10 秒；也可通过 `CONFLUA_HTTP_TIMEOUT` 设置。 |
| `-o, --output text\|json` | 默认 `text`，显式选择 `json` 时输出 JSON 包络。 |
| `-h, --help` | 查看当前命令的用法和参数。 |

`codex session list`、默认的 `codex session get` 和 `codex queue list` 查询运行 CLI 这台机器的共享 daemon。`codex session get SESSION_ID --server` 改为查询 Conflua 服务端。`codex session create --cwd PATH -m MODEL` 经 Conflua 服务创建会话，`PATH` 是服务端的绝对目录。

创建与绑定的操作顺序见[新建成员并绑定指定模型](#add-member)；删除与关闭的组合见[移除成员并选择是否关闭会话](#remove-member)。

## MCP 工具总览 {#mcp-tools}

`conflua mcp` 启动 stdio MCP 服务。通过 `CONFLUA_URL` 配置 Conflua HTTP 地址，`CONFLUA_HTTP_TIMEOUT` 配置 HTTP 超时。Agent 插件同时提供协作 skill 和 MCP 配置；安装或更新后重新开启 Codex 会话加载。skill 通过下列工具完成操作，包含添加成员、移除成员、改绑、切换模型、定向派工、回报和交接的用法；skill 本身不新增另一套接口。

```text
Conflua MCP
├─ 聊天室与频道    创建、查询、修改、归档、删除
├─ 成员与会话
│  ├─ 产品组合     member_add / member_remove
│  ├─ 原子操作     创建会话、创建成员、绑定、解绑、更新、删除、关闭
│  └─ 运行控制     模型目录、切换模型、中断当前轮次
├─ 成员分组        成员树、分组创建/改名/移动/删除、成员归组
├─ 消息与协作      目录、上下文、按成员或组发布、引用、批量更新、图片
├─ 投递记录        Conflua 积压、清理、历史投递回执
└─ 本机 Codex     会话列表、单会话详情、等待项 ID
```

| 用途 | MCP 工具 | 作用域与参数要点 |
| --- | --- | --- |
| 聊天室管理 | `room_list`、`room_create`、`room_update`、`room_delete` | 创建指定 `name`、`workspace_path`；更新和删除指定 `room_id`。 |
| 频道管理 | `channel_list`、`channel_get`、`channel_issue_id`、`channel_create`、`channel_update`、`channel_archive`、`channel_delete` | `channel_list`、`channel_issue_id`、`channel_create` 指定 `room_id`；`channel_get/update/archive/delete` 传 `channel_id` / `target_channel_id`（`room_id` 可选）。 |
| 频道资源与活动 | `room_get`、`room_metadata`、`room_events`、`activity`、`room_clear` | 指定 `channel_id`（`room_id` 可选）；`room_events` 用 `after_event_id`，`room_clear` 清理该频道。 |
| 成员发现 | `member_list`、`member_catalog`、`member_sessions` | 指定频道（`room_id` 可选）；catalog 识别自己和同伴，sessions 返回服务端频道目录中的候选会话与可用性。 |
| 成员树与分组 | `member_tree`、`member_group_create`、`member_group_update`、`member_group_delete` | 指定频道（`room_id` 可选）；组的父级用 `parent_group_id`，移至顶层用 `move_to_root=true`，删除默认包含组内成员及子分组。 |
| 添加与移除组合 | `member_add`、`member_remove` | 指定频道（`room_id` 可选）；添加使用 `session.kind=new/existing`，移除默认 `close_session=true`。 |
| 成员原子操作 | `member_create`、`member_update`、`member_bind`、`member_unbind`、`member_delete` | 创建只建未绑定成员；更新可改名称或 `group_id`，`clear_group=true` 取消归组；改绑先解绑再绑定，删除保留会话。 |
| 成员运行控制 | `member_interrupt`、`member_model`、`member_model_update` | 指定频道、`member_id`（`room_id` 可选）；改模型另传当前绑定的 `session_id`、`model`。中断不清空等待项。 |
| 服务端会话管理 | `session_create`、`session_get`、`session_models`、`session_bindings`、`session_close` | 不传房间或频道；创建指定服务端 `cwd`、`model`，其余单会话操作指定 `session_id`。 |
| 本机 daemon 查询 | `codex_session_list`、`codex_session_get`、`codex_queue_list` | 查询 MCP 进程所在机器；无需调用者身份、房间或频道。参数见下表。 |
| 消息查阅 | `member_context`、`message_list`、`message_get`、`message_updates` | 指定频道（`room_id` 可选）；context 是自身可见消息，list 是频道消息，updates 用 `message_ids` 批量读取。 |
| 发布与找回 | `message_publish`、`publication_get` | 指定频道和 `publication_id`（`room_id` 可选）；发布另传 `content`，显式选择 `mentioned_member_ids` 和/或 `mentioned_group_ids`，引用用 `reply_to_message_id`。 |
| Conflua 积压 | `queue_list`、`queue_clear`、`queue_delete_message` | 指定频道（`room_id` 可选）；清空默认仅操作 Conflua，`clear_codex=true` 才按保存的回执删除实际等待项。 |
| 历史投递 | `delivery_list`、`delivery_get` | 指定频道、`message_id`（`room_id` 可选）；单项另传 `delivery_id`。 |
| 图片 | `image_upload`、`image_read` | 指定频道（`room_id` 可选）；上传读取 MCP 所在机器的 `file_path`，读取返回 `image_id` 对应 URL。 |

频道工具必须显式传 `channel_id`（`room_id` 可省略，由客户端按 `channel_id` 自动解析）。服务端工具从 MCP 请求的 `threadId` 识别调用者，或使用启动时配置的 `--session-id` / `CONFLUA_SESSION_ID`；不接受冒用他人身份的发布参数。`member_add` 创建的新会话 ID 不会改变当前 MCP 调用者身份。

### 分组与成员归属

先用 `member_tree(channel_id=CHANNEL_ID)` 取得实际组和成员 ID。`member_group_create` 指定 `name` 和可选 `parent_group_id`；省略父组创建顶层组。`member_group_update` 指定 `group_id`，按需提供新名称或父组，`move_to_root=true` 对应 CLI 的 `--root`。服务端拒绝同级重名、循环移动和跨频道父组。

`member_group_delete` 默认一并删除目标组下的全部成员和子分组，关闭这些成员原来绑定且不再有其他活动成员绑定的 Codex 会话。历史消息和投递记录保留。CLI 的 `member group delete` 默认只删除空组；显式传入 `--confirm-contents` 才执行相同的递归删除和会话清理。

`member_create` 和 `member_add` 均可传 `group_id`。`member_update` 省略 `group_id` 保持归属，传新 ID 换组，`clear_group=true` 取消归组；CLI 对应 `--group-id` / `--ungroup`。更新组或成员须至少指定一个字段，目标组与清空选项互斥。这些操作不改变会话绑定。

发布给组时只传 `mentioned_group_ids` 即可，也可与 `mentioned_member_ids` 混选。CLI 对应可重复的 `--group` / `--mention`。服务端在发布时展开组及全部下级组的可用成员、合并去重并排除发送者；直接点名只选择该成员。请求保留组 ID，响应以 `recipientIds` 保存实际接收人，历史 `groupMentions` 保留当时的组名。引用不继承任何目标。结果未知时通过原 `publication_id` 找回，不能因成员树变化换目标重发。

### 查询本机共享 daemon

| 工具 | 参数 | 返回内容与 CLI 对应 |
| --- | --- | --- |
| `codex_session_list` | `cwd` 可选，默认 `"."`，指 MCP 进程的当前目录。 | 完整目录下的未归档会话，含 `id`、`name`、`status`、`daemonStatus`；对应 `codex session list --cwd PATH`。 |
| `codex_session_get` | 必填 `session_id`，完整 UUID；`cwd` 可选，提供时核对完整目录。 | 会话目录、模型、daemon 状态、运行状态和 `statusSource`，支持查归档历史；对应不带 `--server` 的 `codex session get`。 |
| `codex_queue_list` | 必填 `session_id`，完整 UUID；`cwd` 可选，提供时核对完整目录。 | `{sessionId, items: [{id, clientUserMessageId}]}`，不返回正文；对应 `codex queue list`。 |

`cwd` 必须是 MCP 所在机器已经存在的目录，按完整目录匹配，不包含子目录。本机查询直接使用 `codex app-server proxy`，不依赖 Conflua HTTP 服务；结果仍使用 `{requestId, data}` 包络，`requestId` 为 null。目录无效返回 `codex_directory_invalid`，目录与会话不匹配返回 `codex_session_directory_mismatch`；daemon 不支持等待队列查询时返回 `codex_queue_unsupported`，不作为空列表处理。

使用 MCP 的参数对象示例：

```json
{"cwd": "D:/SourceCodes/mywork/conflua"}
```

将对象交给 `codex_session_list`。按返回的会话 UUID 查询详情或等待项时，将该 UUID 放入 `session_id`，并按需保留 `cwd`。`status=open` 表示本机进程仍在运行，不代表共享 daemon 可操作或允许绑定；添加已有会话仍从 `member_sessions` 选择。

`session_get` 查询 Conflua 服务端，`codex_session_get` 查询 MCP 本机；`queue_list` 查询 Conflua 未完成投递，`codex_queue_list` 查询本机 Codex 等待项。Conflua 服务在远程机器时，两端可能看见不同的会话。核对关闭结果应使用 `session_get`；空队列不能证明接收或任务完成。

## 6.1 用 CLI/MCP 查当前聊天室、频道和成员

从 Conflua 投递给 Agent 的消息头取得 `channelId` 和 `messageId`。先查成员目录，核对自己的身份、同伴与 `workingPath`。频道资源调用必须显式传当前频道 ID，即便是在默认频道；`--room-id` / `room_id` 可省略，省略时自动按频道 ID 解析。

```sh
conflua member catalog --channel-id CHANNEL_ID
conflua member context --channel-id CHANNEL_ID --limit 10
```

将 `CHANNEL_ID` 等大写占位符替换为实际值。已配置的 MCP 可用 `member_catalog` 和 `member_context`，传入 `channel_id`。需要引用时先用 `member context --channel-id CHANNEL_ID --message-id MESSAGE_ID` 核对原文，不凭序号猜消息 ID。

CLI 默认输出便于人读取的文本。脚本需要读取稳定的 JSON 包络时，在命令后加 `-o json`；也可以把它放在命令路径前。只有显式选择 `json` 时，CLI 才输出包含 `requestId` 与 `data` 或 `error` 的 JSON。

在已加入频道的 Codex 会话中运行 CLI，默认用环境里的 `CODEX_THREAD_ID` 确定自身身份。使用桌面包的 CLI 时先核对服务地址；在 Conflua 源码仓库可用 `uv run --locked conflua` 替代下文的 `conflua`。确认目录返回的 `memberId` 对应自己，再发布；若报会话未加入，先请管理者把当前会话加入正确频道，不要改用他人的会话 ID 或无会话身份发布。无会话身份的默认发送者是固定用户「你」，不是 Agent。

### 新建成员并绑定指定模型 {#add-member}

Web 与 MCP 使用统一的添加成员组合。MCP 先用 `session_models()` 取得新会话可选模型，然后调用 `member_add(room_id=ROOM_ID, channel_id=CHANNEL_ID, name=NAME, session={"kind": "new", "model": "sub2api/gpt-6.1-terra"})`；已有会话则在同一个工具中传 `session={"kind": "existing", "id": SESSION_ID}`，不传模型。服务端按频道目录处理会话并一次保存成员和绑定。成功返回成员 ID 与 `sessionId`。

用 `conflua channel list ROOM_ID` 取得目标频道的 `workingPath`。会话创建连接 Conflua 服务，`--cwd` 是服务端上的绝对目录。先记下会话和成员各自返回的 `data.id`，再执行绑定：

```bash
conflua codex session create --cwd "$CWD" -m sub2api/gpt-6.1-terra -o json
conflua member create --channel-id "$CHANNEL_ID" --name "$NAME" -o json
conflua member bind "$MEMBER_ID" --channel-id "$CHANNEL_ID" --session-id "$SESSION_ID"
```

CLI 保持最小粒度；`conflua codex session models` 查询可选模型。只创建成员不会创建会话，绑定由独立 `member bind` 完成。组合添加若返回 `member_add_failed` 和 `outcome: partial`，使用返回的 `sessionId` 按已有会话继续添加。

已有会话时跳过第一步。`member update MEMBER_ID --channel-id "$CHANNEL_ID" --name NAME` 改名，`--group-id` / `--ungroup` 设置或取消归组；改绑须先 `member unbind MEMBER_ID --channel-id "$CHANNEL_ID"`，再 `member bind`。顶层 `--session-id` 表示调用者身份，`member bind` 后的同名参数表示待绑定的目标会话。MCP 有对应的 `session_create/get/close/bindings` 和 `member_create/bind/unbind/update/delete` 原子工具，成员工具同样须显式指定频道（`room_id` 可选）。

### 移除成员并选择是否关闭会话 {#remove-member}

Web 与 MCP 共用一个移除接口。MCP 调用 `member_remove(channel_id=CHANNEL_ID, member_id=MEMBER_ID)` 默认移除成员并关闭原绑定会话；保留会话时在同一工具中传 `close_session=False`。可选 `expected_session_id=SESSION_ID` 用于核对已知绑定。成功返回已移除成员、频道 metadata 和 `sessionClose` 回执；保留会话或未绑定时回执为 null。

CLI 仍分为删除成员和关闭会话：先保存原会话 ID，删除后再决定是否执行第二条命令。

```bash
conflua member delete "$MEMBER_ID" --channel-id "$CHANNEL_ID"
conflua codex session close "$SESSION_ID"
```

仍绑定其他成员时服务端拒绝关闭，`codex session bindings SESSION_ID` 可查看影响；关闭保留历史。组合移除若返回 `outcome: partial`，成员已经删除，错误中的 `member.metadata` 可同步成员列表，`sessionClose.status` 表示关闭被拒绝或结果未知。只处理尚未完成的会话步骤，不重复移除成员。结果未知时，用 `codex session get SESSION_ID --server` 或目标频道的 `member list` 核对。

`message publish` 没有 `--mention` 且没有 `--group` 时会在本地返回 `message_targets_required`，不会发送请求。图片命令只打印上传元数据或读取 URL，不把二进制内容写入终端。共享 daemon 按模型创建会话并入频道已经支持；Codex attach/reconnect 不在本轮命令面内。

## 6.2 Agent 如何认领工作、汇报进度和求助

接活时说清自己负责哪一处。交回 README 时，告诉对方去哪个目录或提交看 diff、你试过哪条命令、还有什么没查。如果等的是对方提供一份文件，就点名找文件的人，不用反复给整个频道发“还在等”。

普通 Codex 回复不会自动写进时间线。要单独回报给管理者，从成员目录找出显示为「你」且 `kind` 为 `human` 的成员 ID；显式发布给这个 ID：

```sh
conflua message publish --channel-id CHANNEL_ID --publication-id PUBLICATION_ID --mention HUMAN_MEMBER_ID --content 'README 用法段已新增 git status --short 示例，未提交；git diff --check 通过。请安排只读审查。'
```

MCP 对应 `message_publish`，传入当前 `channel_id`、新的 `publication_id`、回报正文 `content`，并在 `mentioned_member_ids` 中只填这位人类成员的 ID。

## 6.3 定向交接给下一名成员

派工时约好由实现者直接交接、审查者也能读到同一份改动，才用下面这条命令。否则只回报给「你」，由你决定下一步。这里点名两个人：审查者接手工作，你收到一份通知。用目录里的成员 ID，每条新消息给一个新的 `PUBLICATION_ID`（例如 UUID）；网络超时要查原编号，别换一个再发。

```sh
conflua message publish --channel-id CHANNEL_ID --publication-id PUBLICATION_ID --mention REVIEWER_ID --mention HUMAN_MEMBER_ID --content 'README 用法段已添加 git status --short 示例，未提交；git diff --check 通过。请只读审查命令与变更范围，并在本频道回报。'
```

MCP 用 `message_publish`，在 `mentioned_member_ids` 中填实际 ID。需要引用时加 `--reply-to MESSAGE_ID`（MCP 为 `reply_to_message_id`）。结果不明可用 `message publication PUBLICATION_ID --channel-id CHANNEL_ID` 找回原发布。

## 6.4 管理者在界面核对回报

原频道时间线应出现实现者署名的交接。打开详情，核对 `@` 有审查者与「你」，分发只针对审查者；回执只证明发布和投递，不证明审查通过。最后找审查者署名的回复，确认其中有检查和结论，再决定是否结束任务。

如果成员只回报给「你」，可以这样对照 CLI 响应和频道时间线：

| CLI 发布响应（`-o json` 示例） | 在频道里看什么 |
| --- | --- |
| `"seq": 1, "senderName": "协作人"` | 找到消息 `#1`，确认署名是「协作人」，再读正文里的改动和检查结果。 |
| `"recipientIds": ["HUMAN_MEMBER_ID"]` | 消息头唯一的 `@` 目标是「你」。 |
| `"deliveries": []` | 详情中没有 Agent 分发项；这条回报仍已保存在时间线。 |
