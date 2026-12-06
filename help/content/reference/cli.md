# CLI 命令总览

在终端中使用 Conflua CLI 管理聊天室、频道、成员和会话。智能体可用的工具见 [MCP 工具总览](./mcp.md)。

## 桌面版入口 {#desktop-entry}

从 [GitHub Releases](https://github.com/leoninew/conflua/releases/latest) 下载对应平台的桌面包并解压。

| 平台 | 启动桌面应用 | CLI 可执行文件 |
| --- | --- | --- |
| Windows x64 | 双击 `conflua.exe`，保留同目录下的 `_internal/`。桌面窗口需要 Microsoft Edge WebView2 Runtime。 | 解压目录中的 `conflua.exe` |
| macOS | 选择 `macos-amd64`（Intel）或 `macos-arm64`（Apple Silicon），双击完整的 `Conflua.app`。 | `Conflua.app/Contents/MacOS/conflua`，按应用的实际位置取绝对路径 |

在终端中使用对应可执行文件的路径，并加 `--help` 查看 CLI 用法。在源码仓库中可用 `uv run --locked conflua` 替代示例中的 `conflua`。

## 命令树 {#cli-commands}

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
│  ├─ list          列出频道（支持 --status active|archived|all）
│  ├─ create        创建频道，可使用 Git worktree（--worktree / --worktree-name）
│  ├─ get           读取频道
│  ├─ update        修改频道名称和描述
│  ├─ archive       归档频道
│  ├─ unarchive     恢复已归档的非默认频道（可选 --name）
│  ├─ delete        删除频道
│  ├─ snapshot      读取频道资源快照和消息页
│  ├─ metadata      读取频道资源和统计
│  ├─ activity      读取频道活动摘要和事件游标
│  ├─ events        补取频道事件
│  ├─ clear         清理当前频道消息和不可用成员
│  └─ skills        查询频道可用的技能目录（支持 --runtime）
│
├─ worktree                     # 按同级目录规范管理本机 Git worktree（不连 Conflua 服务）
│  └─ create        在主仓库同级目录创建 <repo>-<name> worktree（可选 --repo / --branch）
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
│  ├─ resume        恢复成员已绑定的会话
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
│  ├─ rename        重命名服务端 Codex 会话
│  └─ close         关闭未绑定的服务端智能体会话并保留历史
│
├─ preferences
│  ├─ get           读取全局偏好与各智能体运行时的配置
│  ├─ update        更新语言、主题、显示名称或指定运行时的路径、权限、模型和代理
│  └─ apply-codex-proxy  重启共享 Codex daemon 以应用代理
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
├─ task
│  ├─ list          查询当前频道的任务，可按状态或负责人筛选
│  ├─ get           查看任务（支持 TASK_ID 或 --task-seq）
│  ├─ create        新建任务，可指定负责人、父任务和前置依赖
│  ├─ update        修改任务（支持 TASK_ID 或 --task-seq）
│  ├─ delete        删除单条任务（支持 TASK_ID 或 --task-seq）
│  └─ clear         按状态批量清理，默认清理已完成与已取消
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

## 频道任务

用 `--channel-id` 或环境变量 `CONFLUA_CHANNEL_ID` 指定频道。`task list` 默认包含全部状态，可用 `--no-include-closed` 排除已完成和已取消的任务，或用 `--status`、`--assignee-member-id`、`--parent-task-id` 筛选。`task get`、`update` 和 `delete` 接受任务 ID 或频道内序号，两者选一。界面显示的 `T1` 对应 `--task-seq 1`。

```bash
conflua task create --channel-id "$CHANNEL" --title '核对验收结果' --assignee-member-id "$MEMBER_ID"
conflua task update --channel-id "$CHANNEL" --task-seq 1 --status in_progress
```

更新只修改传入的字段。用 `--clear-parent` 移到顶层，`--clear-assignee` 取消指派，`--clear-description`、`--clear-note`、`--clear-source-message-seq` 分别清空描述、备注和来源消息。设置和清空同一字段只能选一种。

`--parent-task-id` 和 `--depends-on` 取同频道任务的完整 ID，可从 `task list -o json` 获取。更新时按顺序重复 `--depends-on` 会替换整份前置依赖列表。省略该选项保留原依赖，用 `--clear-dependencies` 清空。

`task delete` 删除一项任务。`task clear` 默认删除本频道全部 `done` 和 `cancelled` 任务，可重复传 `--status` 指定要删除的状态。两种操作都会移除与已删任务相连的依赖。保留的子任务会上移到最近保留的祖先，没有祖先时移到顶层。

## 频道归档与 Worktree

```bash
conflua channel list "$ROOM_ID" --status archived
conflua channel unarchive "$CHANNEL_ID" --name '新频道名'
conflua worktree create ai-mcp --repo . --branch conflua/ai-mcp
```

`worktree create` 不依赖正在运行的 Conflua 服务，会在主仓库同级目录生成 `<repo>-<name>`。如果目标仓库是已存在的 worktree 子目录，命令会解析其 Git 仓库信息并基于当前 `HEAD` 创建同级目录。

## 全局参数

全局参数放在命令路径前。`-o json` 可放在命令末尾，频道命令也可在子命令后传 `--channel-id`。

| 参数 | 用途与默认值 |
| --- | --- |
| `--version` | 显示当前版本号并退出。 |
| `--channel-id ID` | 频道 ID，默认频道也须指定。可用 `CONFLUA_CHANNEL_ID` 设置。 |
| `--session-id UUID` | 调用者会话 ID，依次回退到 `CONFLUA_SESSION_ID`、`CODEX_THREAD_ID`、`ANTIGRAVITY_CONVERSATION_ID`。 |
| `--base-url URL` | 服务地址，也可用 `CONFLUA_URL` 设置。未设置时，桌面版 CLI 优先使用发现的实例地址，回退地址为 `http://127.0.0.1:9081`。 |
| `--timeout SECONDS` | 覆盖单次 HTTP 请求的超时。默认按操作使用 15、60 或 120 秒，可用 `CONFLUA_HTTP_TIMEOUT` 设置。 |
| `-o, --output text\|json` | 默认 `text`。JSON 输出包含 `requestId` 和 `data` 或 `error`。 |
| `-h, --help` | 查看命令参数。 |

会话命令可用 `--runtime` 指定 `codex`、`antigravity`、`grok` 或 `claude`。`session create --cwd` 接收服务端的绝对目录，可从 `channel list` 的 `workingPath` 获取。`codex` 和 `agy` 的本机诊断参数可用 `--help` 查看。
