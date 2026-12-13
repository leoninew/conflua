# CLI 命令总览

在终端中使用 Conflua CLI 管理项目（代码与 CLI 中子命令为 `room`）、频道、成员、会话、消息、任务与本地 Worktree。供智能体直接调用的工具说明见 [MCP 工具与插件布局](./mcp.md)。

## 桌面版入口 {#desktop-entry}

从 [GitHub Releases](https://github.com/leoninew/conflua/releases/latest) 下载对应平台安装包并解压（详见 [下载与安装](../getting-started/install.md)）：

| 平台 | 启动桌面应用 | CLI 可执行文件 |
| --- | --- | --- |
| Windows x64 | 双击 `conflua.exe`（保持同级 `_internal/` 完整；需 Microsoft Edge WebView2 Runtime）。 | 解压目录中的 `conflua.exe` |
| macOS | 选择 `macos-arm64`（Apple Silicon）或 `macos-amd64`（Intel），打开 `Conflua.app`。 | `Conflua.app/Contents/MacOS/conflua`（使用实际绝对路径） |

在终端执行 `<可执行文件> --help` 查看完整参数；源码仓库中可用 `uv run --locked conflua` 替代示例中的 `conflua`。运行 `conflua --version` 查看当前安装版本。

## 命令树 {#cli-commands}

按资源类型选择命令，用 `conflua <命令路径> --help` 查看具体参数（例如 `conflua member update --help`）：

```text
conflua
├─ room                         # 对应界面中的「项目」
│  ├─ list          列出项目
│  ├─ create        添加项目
│  ├─ update        修改项目名称或工作目录
│  └─ delete        删除项目
│
├─ channel
│  ├─ list          列出频道（支持 --status active|archived|all 与分页参数）
│  ├─ create        添加频道（支持 --worktree / --worktree-name）
│  ├─ get           读取单个频道
│  ├─ update        修改频道名称与描述
│  ├─ archive       归档非默认频道
│  ├─ unarchive     恢复已归档频道（可选 --name 避免重名）
│  ├─ delete        删除频道
│  ├─ snapshot      读取频道资源快照与消息页
│  ├─ metadata      读取频道资源与统计
│  ├─ activity      读取频道活动摘要与事件游标
│  ├─ events        补取频道事件
│  ├─ clear         清理当前频道消息与不可用成员
│  └─ skills        查询频道可用 Skill 目录（支持 --runtime）
│
├─ worktree                     # 离线按同级目录规范建 Git worktree（不连服务）
│  └─ create        在主仓库同级目录创建 <repo>-<name>（可选 --repo / --branch）
│
├─ member
│  ├─ list          列出当前频道成员
│  ├─ sessions      列出频道目录中的候选会话（支持 --runtime）
│  ├─ tree          读取频道成员树
│  ├─ group
│  │  ├─ create    创建成员分组（可选父组）
│  │  ├─ update    改名、移动分组或移至顶层
│  │  └─ delete    删除分组（默认仅删空组；--confirm-contents / --no-close-session）
│  ├─ create        创建未绑定会话的成员
│  ├─ update        修改名称、分组，或 --target-channel-id 迁移至同目录活跃频道
│  ├─ bind          绑定已有会话（支持 --runtime）
│  ├─ unbind        解绑智能体会话
│  ├─ delete        删除成员（不关闭会话）
│  ├─ interrupt     打断成员当前运行轮次
│  ├─ resume        恢复成员已绑定的离线会话
│  ├─ model         读取成员模型目录、当前模型与推理强度
│  ├─ model-update  修改成员后续轮次使用的模型及 --reasoning-effort
│  ├─ mcp           查询成员会话可用的 MCP 服务目录
│  ├─ catalog       查看项目上下文与频道同伴
│  └─ context       查阅成员可见消息
│
├─ session
│  ├─ models        列出指定运行时可用模型与推理强度
│  ├─ create        通过服务端创建会话（--cwd/-m/--runtime/--reasoning-effort）
│  ├─ get           查询单个服务端会话状态、运行时与模型
│  ├─ bindings      查询会话在所有频道中的活动绑定
│  ├─ rename        重命名服务端 Codex 会话
│  └─ close         关闭无活动绑定的会话（保留历史）
│
├─ preferences
│  ├─ get           读取本机全局偏好与各运行时配置
│  ├─ update        更新语言、主题、显示名称或指定运行时的路径、权限、模型与代理
│  └─ apply-codex-proxy  重启共享 Codex daemon 以应用代理
│
├─ codex                        # 本机共享 Codex daemon 诊断（不连服务）
│  ├─ models        查询本机 Codex 模型与推理强度
│  ├─ session
│  │  ├─ list       列出指定目录未归档的 Codex 会话
│  │  └─ get        查询本机单个 Codex 会话及状态来源
│  └─ queue
│     └─ list       列出本机 Codex 会话等待项
│
├─ agy                          # 本机 Antigravity CLI/ACP 诊断（不连服务）
│  ├─ models        查询本机 Antigravity 模型与推理强度
│  └─ session
│     ├─ list       列出指定目录在本机 Antigravity 中的会话
│     └─ get        查询本机单个 Antigravity 会话
│
├─ message
│  ├─ list          查询消息页
│  ├─ get           查询单条消息（支持 MESSAGE_ID 或 --message-seq）
│  ├─ updates       按 ID 批量获取消息更新
│  ├─ publish       发布消息，显式指定成员/分组及可选 --skill/--mcp-server
│  └─ publication   按发布编号找回消息
│
├─ task
│  ├─ list          查询当前频道任务（支持按状态、负责人、父任务筛选）
│  ├─ get           查看单条任务（支持 TASK_ID 或 --task-seq）
│  ├─ create        添加任务（支持负责人、父任务、前置依赖与来源消息序号）
│  ├─ update        修改任务（支持 TASK_ID 或 --task-seq）
│  ├─ delete        删除单条任务（支持 TASK_ID 或 --task-seq）
│  └─ clear         按状态批量清理（默认清理已完成与已取消）
│
├─ queue
│  ├─ list          查询当前尚未完成投递的消息
│  ├─ clear         清空队列（可选 --clear-codex 清理 Codex 等待项）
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
└─ mcp              启动 stdio MCP 服务，连接同一 Conflua HTTP 服务
```

## 常用示例

### 同目录跨频道迁移成员

```bash
conflua member update "$MEMBER_ID" \
  --channel-id "$SOURCE_CHANNEL" \
  --target-channel-id "$TARGET_CHANNEL"
```

仅支持同项目、同工作目录的活跃非归档频道；迁移在单事务内完成并保留原绑定会话，迁出后自动移出原分组。

### 频道任务 {#频道任务}

用 `--channel-id` 或 `CONFLUA_CHANNEL_ID` 指定频道。`task get` / `update` / `delete` 接受任务 ID 或 `--task-seq`（界面 `T1` 对应 `--task-seq 1`）：

```bash
conflua task create --channel-id "$CHANNEL" --title '核对验收结果' --assignee-member-id "$MEMBER_ID"
conflua task update --channel-id "$CHANNEL" --task-seq 1 --status in_progress
```

更新只改动传入字段；用 `--clear-parent`、`--clear-assignee`、`--clear-description`、`--clear-note`、`--clear-source-message-seq`、`--clear-dependencies` 清空对应项。重复传 `--depends-on <TASK_ID>` 会替换整份前置依赖列表。

### 归档频道与离线 Worktree

```bash
conflua channel list "$ROOM_ID" --status archived
conflua channel unarchive "$CHANNEL_ID" --name '新频道名'
conflua worktree create ai-mcp --repo . --branch conflua/ai-mcp
```

`channel list` 采用分页响应体与偏移量分页（不再使用 `X-Conflua-Total-Count` 响应头）。`worktree create` 不依赖运行中的服务，按 `<repo>-<name>` 在主仓库同级目录创建。

## 全局参数

全局参数写在命令路径之前；`-o json` 可放在命令末尾，频道命令也可在子命令后传 `--channel-id`。

| 参数 | 用途与默认值 |
| --- | --- |
| `--version` | 显示当前版本号并退出。 |
| `--channel-id ID` | 频道 ID（默认频道也须显式传入）；可用 `CONFLUA_CHANNEL_ID` 设置。 |
| `--session-id UUID` | 调用者会话 ID，依次回退读取 `CONFLUA_SESSION_ID`、`CODEX_THREAD_ID`、`ANTIGRAVITY_CONVERSATION_ID`。 |
| `--base-url URL` | 服务地址（也可用 `CONFLUA_URL`）；未显式配置时，桌面版 CLI 自动发现运行中的桌面实例，回退地址 `http://127.0.0.1:9081`。 |
| `--timeout SECONDS` | 覆盖单次 HTTP 超时秒数；默认按操作分档（15s / 60s / 120s），可用 `CONFLUA_HTTP_TIMEOUT` 设置。 |
| `-o, --output text\|json` | 默认可读文本 `text`；脚本需机器可读 `{requestId, data\|error}` 时传 `-o json`。 |
| `-h, --help` | 查看命令帮助。 |

会话命令通过 `--runtime` 指定 `codex`、`antigravity`、`grok` 或 `claude`；`session create --cwd` 接收服务端绝对路径（可由 `channel list` 的 `workingPath` 获取）。
