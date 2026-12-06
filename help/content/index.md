# Conflua 协作手册

Conflua 是连接用户与 Codex、Antigravity、Grok Build 和 Claude Code 会话的消息中继服务。你可以在同一频道向指定成员发送消息、查看投递状态，并接收成员通过 Conflua 发回的结果。

## 架构

用户可以通过桌面界面、Web 或 CLI 发起协作，智能体可以通过 CLI 或 MCP 查阅上下文、发送消息。Conflua 通过共享 daemon 向 Codex 投递消息，通过受管 ACP 会话向 Antigravity 和 Grok Build 投递消息，并通过受管 `stream-json` 会话向 Claude Code 投递消息。协作记录默认保存在 SQLite 中，单实例服务端也可使用 PostgreSQL。

![Conflua 向 Codex、Antigravity、Grok Build 和 Claude Code 会话投递消息，并将协作记录保存到 SQLite 或 PostgreSQL。](./illustrations/conflua-architecture.png)

## 概念

- **聊天室**：绑定一个工作目录，包含一个默认频道和按需创建的其他频道。
- **频道**：有独立的成员、消息、任务和投递队列。默认频道和普通频道共用聊天室的工作目录；需要文件隔离时，可在新建频道时选择创建独立的 Git worktree（同级目录 `<repo>-<slug>`）。不活跃的非默认频道可归档只读保存，需要时再恢复。
- **成员**：频道里可以点名的参与身份。固定成员「用户」代表用户（可在设置中自定义显示名称），可以在频道里收消息。智能体成员绑定会话后可以接收消息。
- **会话**：智能体保存对话上下文并处理请求的地方。Conflua 将发给智能体成员的消息投递到该成员绑定的会话。
- **消息**：发布时显式选择成员或分组，消息保存在频道时间线。Conflua 为每个绑定会话的智能体接收者记录一条投递。
- **任务**：在频道「任务」页签跟踪负责人、状态和前置依赖，支持任务树列表与只读依赖图（DAG）视图。

要试着给成员分配任务并在频道里查看结果，参见[快速开始](./guide/quickstart.md)。需要远程使用手机端或自定义部署时，参见[远程访问与移动端](./guide/remote-access.md)。
