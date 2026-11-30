# 6. 让 Agent 参与协作

实现者在终端里写完“README 已改好”，频道里却一条新消息也没有。这时不必再改一次 README。还差的是发布：让实现者从刚才工作的会话，把这句话发给频道里的「你」。下面先走一遍这条最短的回信路径，再看怎么直接交给审查者。

## CLI 命令总览 {#cli-commands}

从资源类型找到命令，再用 `conflua <命令路径> --help` 查看参数。例如，`conflua member bind --help` 显示绑定成员所需的频道、成员和会话参数。

```text
conflua
├─ room
│  ├─ list          列出聊天室
│  ├─ create        创建聊天室
│  ├─ update        修改聊天室名称和工作目录
│  └─ delete        删除聊天室
│
├─ channel
│  ├─ list          列出频道
│  ├─ create        创建频道，可使用 Git worktree
│  ├─ get           读取频道
│  ├─ update        修改频道名称和描述
│  ├─ archive       归档频道
│  ├─ delete        删除频道
│  ├─ snapshot      读取频道资源快照和消息页
│  ├─ metadata      读取频道资源和统计
│  ├─ activity      读取频道活动摘要和事件游标
│  ├─ events        补取频道事件
│  ├─ clear         清理当前频道消息和不可用成员
│  └─ skills        查询频道可用的技能目录（支持 --runtime）
│
├─ member
│  ├─ list          列出当前频道成员
│  ├─ sessions      列出频道目录中的候选会话（支持 --runtime）
│  ├─ tree          读取频道成员树
│  ├─ group
│  │  ├─ create    创建分组，可指定父组
│  │  ├─ update    改名、移动分组或移至顶层
│  │  └─ delete    删除分组（默认只删空组；--confirm-contents / --no-close-session）
│  ├─ create        创建成员，不绑定会话
│  ├─ update        修改成员名称或归组，不改变会话
│  ├─ bind          绑定已有会话（支持 --runtime）
│  ├─ unbind        解绑智能体会话
│  ├─ delete        删除成员，不关闭会话
│  ├─ interrupt     中断成员当前运行轮次
│  ├─ model         读取成员会话模型目录、当前模型与推理强度
│  ├─ model-update  修改成员后续轮次使用的模型及 --reasoning-effort
│  ├─ mcp           查询成员会话可用的 MCP 服务目录
│  ├─ catalog       查看聊天室和同伴
│  └─ context       查阅成员可见消息
│
├─ session
│  ├─ models        列出指定运行时可用于新建会话的模型与推理强度
│  ├─ create        通过服务端创建会话（--cwd/-m/--runtime/--reasoning-effort）
│  ├─ get           查询单个服务端会话的状态、运行时、模型与推理强度
│  ├─ bindings      查询会话在所有频道中的活动绑定
│  └─ close         关闭未绑定的服务端智能体会话并保留历史
│
├─ preferences
│  ├─ get           读取全局偏好与 Codex/Antigravity 路径和权限配置
│  └─ update        更新语言、主题或 Codex/Antigravity 路径与权限模式
│
├─ codex                        # 本机共享 Codex daemon 诊断（不连 Conflua 服务）
│  ├─ models        查询本机 Codex 可用模型及推理强度
│  ├─ session
│  │  ├─ list       列出指定目录中的未归档 Codex 会话
│  │  └─ get        查询本机单个 Codex 会话及状态来源
│  └─ queue
│     └─ list       列出本机 Codex 会话等待项
│
├─ agy                          # 本机 Antigravity CLI/ACP 诊断（不连 Conflua 服务）
│  ├─ models        查询本机 Antigravity 可用模型及推理强度
│  └─ session
│     ├─ list       列出指定目录在本机 Antigravity 中的会话
│     └─ get        查询本机单个 Antigravity 会话
│
├─ message
│  ├─ list          查询消息页
│  ├─ get           查询单条消息（支持 MESSAGE_ID 或 --message-seq）
│  ├─ updates       按 ID 批量获取消息更新
│  ├─ publish       发布消息，显式选成员/分组与可选 --skill/--mcp-server
│  └─ publication   按发布编号找回消息
│
├─ queue
│  ├─ list          查询 Conflua 中尚未完成投递的消息
│  ├─ clear         清空队列，可选同时删除 Codex 等待项
│  └─ delete        清空单条消息的未完成投递（支持 --message-seq）
│
├─ delivery
│  ├─ list          列出消息的历史投递（支持 --message-seq）
│  └─ get           查询单条历史投递（支持 --message-seq）
│
├─ image
│  ├─ upload        上传本地图片
│  └─ read          获取图片读取 URL
│
└─ mcp              启动 stdio MCP 服务
```

全局参数放在命令路径前；`-o json` 也可以放在整条命令末尾，频道资源子命令直接支持 `--channel-id`。

| 参数 | 用途与默认值 |
| --- | --- |
| `--channel-id ID` | 频道资源操作必须指定，包括默认频道；可在全局或子命令上指定，也可通过 `CONFLUA_CHANNEL_ID` 设置。 |
| `--session-id UUID` | 调用者会话身份；也可通过 `CONFLUA_SESSION_ID` 设置，CLI 未指定时依次读取 `CODEX_THREAD_ID` 与 `ANTIGRAVITY_CONVERSATION_ID`。 |
| `--base-url URL` | Conflua HTTP 服务地址，默认 `http://127.0.0.1:9081`；也可通过 `CONFLUA_URL` 设置。 |
| `--timeout SECONDS` | 单次 HTTP 请求超时，默认 10 秒；也可通过 `CONFLUA_HTTP_TIMEOUT` 设置。 |
| `-o, --output text\|json` | 默认 `text`，显式选择 `json` 时输出 JSON 包络。 |
| `-h, --help` | 查看当前命令的用法和参数。 |

`conflua session ...` 连接 Conflua 服务端管理 Codex 与 Antigravity 会话（`--cwd` 为服务端绝对目录）；`conflua codex ...` 与 `conflua agy ...` 仅做本机运行时诊断（不连接 Conflua 服务，也不校验 `CONFLUA_URL`）。

创建与绑定的操作顺序见[新建成员并绑定指定模型](#add-member)；删除与关闭的组合见[移除成员并选择是否关闭会话](#remove-member)。

## MCP 工具总览 {#mcp-tools}

`conflua mcp` 启动 stdio MCP 服务。通过 `CONFLUA_URL` 配置 Conflua HTTP 地址，`CONFLUA_HTTP_TIMEOUT` 配置 HTTP 超时。Agent 插件同时提供协作 skill 和 MCP 配置；通过 `make install` 同步到本机已安装的 Codex / Antigravity 后，重新开启会话加载。skill 通过下列工具完成操作，包含添加成员、移除成员、改绑、切换模型与推理强度、偏好配置、能力目录、定向派工、回报和交接的用法；skill 本身不新增另一套接口。

```text
Conflua MCP (46 个工具)
├─ 全局偏好        preferences_get / preferences_update / preferences_apply_codex_proxy
├─ 聊天室与频道    room_*、channel_*（自动领号创建、清理、技能目录）
├─ 成员与会话
│  ├─ 成员管理     member_add（新建/已有/未绑定）/ member_remove / member_update / member_bind / member_unbind
│  ├─ 运行控制     member_interrupt / member_model / member_model_update / member_mcp
│  └─ 服务端会话   session_models / session_create / session_get / session_bindings / session_close
├─ 成员分组        member_tree / member_group_create / update / delete
├─ 消息与图片      member_catalog / member_context / message_list / get / publish / publication_get / image_upload
└─ 投递队列        queue_list / queue_delete / queue_clear / codex_queue_list
```

| 用途 | MCP 工具 | 作用域与参数要点 |
| --- | --- | --- |
| 全局偏好与 Agent 配置 | `preferences_get`、`preferences_update`、`preferences_apply_codex_proxy` | 全局作用域；读写语言、主题及 Codex/Antigravity 可执行路径、权限模式、可用模型与 `HTTPS_PROXY`；确认重启共享 Codex daemon 需显式传 `confirmed=true`。 |
| 聊天室管理 | `room_list`、`room_create`、`room_update`、`room_delete` | 创建指定 `name`、`workspace_path`；更新和删除指定 `room_id`。 |
| 频道管理与能力 | `channel_list`、`channel_get`、`channel_create`、`channel_update`、`channel_archive`、`channel_delete`、`channel_clear`、`channel_skills` | `channel_list`、`channel_create` 指定 `room_id`（`channel_create` 省略 `channel_id` 时自动领号）；其余直接传 `channel_id`。 |
| 成员发现与树 | `member_catalog`、`member_tree`、`member_sessions` | 传 `channel_id`；`member_sessions` 支持 `runtime`（`codex` / `antigravity`）。 |
| 成员分组 | `member_group_create`、`member_group_update`、`member_group_delete` | 传 `channel_id`；`member_group_delete` 默认删除内容并关闭无绑定会话，传 `close_session=false` 可保留会话。 |
| 成员生命周期与改绑 | `member_add`、`member_update`、`member_remove`、`member_bind`、`member_unbind` | 传 `channel_id`；`member_add` 的 `session` 支持 `{kind: new, ...}`、`{kind: existing, ...}` 或省略（建未绑定成员）；`member_remove` 默认 `close_session=true`，传 `false` 保留会话。 |
| 成员运行控制与能力 | `member_interrupt`、`member_model`、`member_model_update`、`member_mcp` | 传 `channel_id`、`member_id`；`member_model_update` 支持 `model` 与可选 `reasoning_effort`。 |
| 服务端会话管理 | `session_models`、`session_create`、`session_get`、`session_bindings`、`session_close` | 全局作用域；`session_models` / `session_create` / `session_get` 均支持 `runtime`，`session_create` 支持 `reasoning_effort`。 |
| 消息查阅与发布 | `member_context`、`message_list`、`message_get`、`message_publish`、`message_publication_get` | 传 `channel_id`；`message_get`（含完整历史 `deliveries`）与 `member_context` 均支持 `message_id` 或 `message_seq`；发布支持成员/分组、`reply_to_message_seq` 及 `capabilities`。 |
| 投递队列 | `queue_list`、`queue_delete`、`queue_clear`、`codex_queue_list` | 前三项传 `channel_id`；`codex_queue_list` 直连本机 Codex daemon 查询等待项 ID（无需 Conflua 上下文）。 |
| 图片上传 | `image_upload` | 传 `channel_id` 与本机 `file_path`，返回 URL 与 Markdown。 |

频道工具直接传 `channel_id`（不再需要传 `room_id`）。服务端工具依次从 MCP 请求元数据（`threadId` / `conversationId` / `sessionId`）、`--session-id` / `CONFLUA_SESSION_ID` 或 `ANTIGRAVITY_CONVERSATION_ID` 识别调用者；不接受冒用他人身份的发布参数。本机 Codex/Antigravity 模型与会话排障由 CLI `conflua codex` / `conflua agy` 提供。

### 分组与成员归属

先用 `member_tree(channel_id=CHANNEL_ID)` 取得实际组和成员 ID。`member_group_create` 指定 `name` 和可选 `parent_group_id`；省略父组创建顶层组。`member_group_update` 指定 `group_id`，按需提供新名称或父组，`move_to_root=true` 对应 CLI 的 `--root`。服务端拒绝同级重名、循环移动和跨频道父组。

`member_group_delete` 默认一并删除目标组下的全部成员和子分组，关闭这些成员原来绑定且不再有其他活动成员绑定的 Codex 会话。历史消息和投递记录保留。CLI 的 `member group delete` 默认只删除空组；显式传入 `--confirm-contents` 才执行相同的递归删除和会话清理。

`member_add` 也可传 `group_id`（省略 `session` 即创建未绑定成员）。`member_update` 省略 `group_id` 保持归属，传新 ID 换组，`clear_group=true` 取消归组；CLI 对应 `--group-id` / `--ungroup`。更新组或成员须至少指定一个字段，目标组与清空选项互斥。这些操作不改变会话绑定。

发布给组时只传 `mentioned_group_ids` 即可，也可与 `mentioned_member_ids` 混选。CLI 对应可重复的 `--group` / `--mention`。服务端在发布时展开组及全部下级组的可用成员、合并去重并排除发送者；直接点名只选择该成员。请求保留组 ID，响应以 `recipientIds` 保存实际接收人，历史 `groupMentions` 保留当时的组名。引用不继承任何目标。结果未知时通过原 `publication_id` 找回，不能因成员树变化换目标重发。

### 查询本机共享 daemon 与 Antigravity

| 命令 / MCP 工具 | 参数 | 说明 |
| --- | --- | --- |
| `conflua codex models` | 无参数。 | 查询本机共享 Codex daemon 可用模型与推理强度。 |
| `conflua codex session list` | `--cwd PATH`（默认 `"."`）。 | 列出完整目录下的未归档 Codex 会话，含 `id`、`name`、`status`、`daemonStatus`。 |
| `conflua codex session get` | `SESSION_ID`（完整 UUID），可选 `--cwd`。 | 查询本机单个 Codex 会话目录、模型、运行状态和 `statusSource`（含归档历史）。 |
| `conflua codex queue list` / MCP `codex_queue_list` | `session_id`（完整 UUID），可选 `cwd`。 | `{sessionId, items: [{id, clientUserMessageId}]}`，不返回正文；MCP 无需 Conflua 上下文。 |
| `conflua agy models` / `agy session list/get` | 同上。 | 直连本机 `agy` CLI/ACP 查询模型与会话。 |

`cwd` 必须是本机已经存在的目录，按完整目录匹配，不包含子目录。本机查询不依赖 Conflua HTTP 服务；结果仍使用 `{requestId, data}` 包络，`requestId` 为 null。目录无效返回 `codex_directory_invalid`，目录与会话不匹配返回 `codex_session_directory_mismatch`；daemon 不支持等待队列查询时返回 `codex_queue_unsupported`，不作为空列表处理。

`session_get` 查询 Conflua 服务端，`conflua codex/agy session get` 查询本机运行时；`queue_list` 查询 Conflua 未完成投递，`codex_queue_list` 查询本机 Codex 等待项。核对关闭结果应使用 `session_get`；空队列不能证明接收或任务完成。

## 6.1 用 CLI/MCP 查当前聊天室、频道和成员

从 Conflua 投递给 Agent 的消息头取得 `channelId` 和 `messageId`。先查成员目录，核对自己的身份、同伴与 `workingPath`。频道资源调用必须显式传当前频道 ID，即便是在默认频道，不需要传 `room_id`。

```sh
conflua member catalog --channel-id CHANNEL_ID
conflua member context --channel-id CHANNEL_ID --limit 10
```

将 `CHANNEL_ID` 等大写占位符替换为实际值。已配置的 MCP 可用 `member_catalog` 和 `member_context`，传入 `channel_id`。需要引用时先用 `member context --channel-id CHANNEL_ID --message-id MESSAGE_ID` 核对原文，不凭序号猜消息 ID。

CLI 默认输出便于人读取的文本。脚本需要读取稳定的 JSON 包络时，在命令后加 `-o json`；也可以把它放在命令路径前。只有显式选择 `json` 时，CLI 才输出包含 `requestId` 与 `data` 或 `error` 的 JSON。

在已加入频道的 Codex 会话中运行 CLI，默认用环境里的 `CODEX_THREAD_ID` 确定自身身份。使用桌面包的 CLI 时先核对服务地址；在 Conflua 源码仓库可用 `uv run --locked conflua` 替代下文的 `conflua`。确认目录返回的 `memberId` 对应自己，再发布；若报会话未加入，先请管理者把当前会话加入正确频道，不要改用他人的会话 ID 或无会话身份发布。无会话身份的默认发送者是固定用户「你」，不是 Agent。

### 新建成员并绑定指定模型 {#add-member}

Web 与 MCP 使用统一的添加成员组合。MCP 先用 `session_models(runtime=RUNTIME)` 取得新会话可选模型及推理强度，然后调用 `member_add(channel_id=CHANNEL_ID, name=NAME, session={"kind": "new", "model": MODEL, "runtime": RUNTIME, "reasoningEffort": EFFORT})`；已有会话则在同一个工具中传 `session={"kind": "existing", "id": SESSION_ID, "runtime": RUNTIME}`，不传模型或推理强度。服务端按频道目录处理会话并一次保存成员和绑定。成功返回成员 ID 与 `sessionId`。

用 `conflua channel list ROOM_ID` 取得目标频道的 `workingPath`。会话创建连接 Conflua 服务，`--cwd` 是服务端上的绝对目录。先记下会话和成员各自返回的 `data.id`，再执行绑定：

```bash
conflua session create --cwd "$CWD" --runtime antigravity -m gemini-3-flash --reasoning-effort medium -o json
conflua member create --channel-id "$CHANNEL_ID" --name "$NAME" -o json
conflua member bind "$MEMBER_ID" --channel-id "$CHANNEL_ID" --session-id "$SESSION_ID" --runtime antigravity
```

CLI 保持原子粒度；`conflua session models --runtime codex|antigravity` 查询可选模型与推理强度。只创建成员不会创建会话，绑定由独立 `member bind` 完成。组合添加若返回 `member_add_failed` 和 `outcome: partial`，使用返回的 `sessionId` 按已有会话继续添加。

已有会话时跳过第一步。`member update MEMBER_ID --channel-id "$CHANNEL_ID" --name NAME` 改名，`--group-id` / `--ungroup` 设置或取消归组；改绑须先 `member unbind MEMBER_ID --channel-id "$CHANNEL_ID"`，再 `member bind`。顶层 `--session-id` 表示调用者身份，`member bind` 后的同名参数表示待绑定的目标会话。MCP 对应 `session_create/get/close/bindings` 与 `member_add/bind/unbind/update/remove` 工具。

### 移除成员并选择是否关闭会话 {#remove-member}

Web 与 MCP 共用一个移除接口。MCP 调用 `member_remove(channel_id=CHANNEL_ID, member_id=MEMBER_ID)` 默认移除成员并关闭原绑定会话；保留会话时在同一工具中传 `close_session=False`。可选 `expected_session_id=SESSION_ID` 用于核对已知绑定。成功返回已移除成员、频道 metadata 和 `sessionClose` 回执；保留会话或未绑定时回执为 null。

CLI 仍分为删除成员和关闭会话：先保存原会话 ID，删除后再决定是否执行第二条命令。

```bash
conflua member delete "$MEMBER_ID" --channel-id "$CHANNEL_ID"
conflua session close "$SESSION_ID"
```

仍绑定其他成员时服务端拒绝关闭，`conflua session bindings SESSION_ID` 可查看影响；关闭保留历史。组合移除若返回 `outcome: partial`，成员已经删除，错误中的 `member.metadata` 可同步成员列表，`sessionClose.status` 表示关闭被拒绝或结果未知。只处理尚未完成的会话步骤，不重复移除成员。结果未知时，用 `conflua session get SESSION_ID` 或目标频道的 `member list` 核对。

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
