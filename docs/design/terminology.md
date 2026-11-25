# Conflua 统一术语
最后修改时间: 2026-11-17 22:10:00

## 状态与适用范围

Accepted。2026-11-07 用户接受统一术语建议；2026-11-14 增补 Channel/Worktree 术语；2026-11-17 统一产品界面中的聊天室称谓，并把聊天室绑定的文件系统目录统一称为“工作目录 / workspace path”。界面、错误文案、设计、计划和后续实现采用本文；第三方协议名和真实证据字段保留原名。相关业务规则见[总体设计](codex-session-chat-collaboration.md)与[后端计划](../plan/20261107-backend-from-web.md)。

## 概念与命名

| 英文 | 统一中文 | 含义与命名边界 |
| --- | --- | --- |
| Room | 聊天室 | 绑定一个工作目录的协作空间，包含成员和消息；上下文明确时可简称房间。代码使用 Room/roomId |
| Project | 项目 | 真实代码仓库或发布对象的统称，只用于项目版本、许可证等仓库语义；不是聊天室实体、聊天室列表或工作目录的称谓。 |
| Channel | 频道 | 聊天室内独立组织成员、消息、队列和草稿的协作范围。默认频道绑定房间原目录；其他频道可选择独立 worktree。代码使用 Channel/channelId |
| Member | 成员 | 聊天室中的参与身份，分为固定用户与 Agent；只有 Agent 绑定会话。固定用户在所有产品场景统一称为“你”，英文界面显示“You”，不显示管理员称谓。代码使用 Member/memberId |
| Session | 会话 | Conflua 对模型持续交互上下文的通用抽象。代码使用 Session/sessionId |
| Codex Thread | Codex 会话 | Codex 持久保存对话历史和上下文的对象，是当前 Session 的底层实现。协议保持 thread/start、thread/resume、threadId |
| Turn | 轮次 | 会话中的一轮模型执行，保留 turnId；不承诺一条聊天室消息独占一个轮次 |
| Message | 消息 | Conflua 持久接收并在聊天室中呈现的发布内容，携带明确路由目标 |
| Delivery | 投递记录 | 一条消息向一个 Agent 接收成员绑定会话的分发事实；用户接收消息不生成会话投递。queued 表示目标队列已确认入队，received 表示匹配原会话输入，二者均不表示模型理解或任务完成 |
| OS / runtime thread | 线程 | 程序并发执行的技术概念，不能用来称呼成员的模型会话 |
| Worktree | worktree | Git 的独立工作目录。新建频道时可选择是否创建 worktree，默认不创建；不能用它指代频道或会话 |

## 用词约束

- Room 的产品称谓统一使用“聊天室”，不使用“项目”或“项目聊天室”指代聊天室实体。聊天室绑定的文件系统目录统一称为“工作目录”，代码字段使用 `workspace_path` / `workspacePath` 与 `raw_workspace_path` / `rawWorkspacePath`；“项目”只用于真实代码仓库或许可证等仓库语义。上下文明确时可简称“房间”，不用于区分项目与聊天室。
- Channel 是聊天室内的独立协作范围。消息属于频道，接收成员由发布时显式选择。所有频道资源接口显式包含 channelId，默认频道同样适用。
- Session 和 Codex Thread 是抽象与底层实现的关系，不是两份独立对话历史。映射由会话绑定记录维护；不因中文统一而更改 Codex 协议名或当前 HTTP 的 sessionId。
- “你 / You”是按固定成员身份在展示层本地化的产品称谓；规范名、ID、SQL 约束、MCP instructions 和历史消息正文不随界面语言改写。
- 产品叙述写“发现会话、选择会话、添加成员、绑定会话”。添加成员不等于创建会话；Codex 技术字段保持真实 threadId，Session/sessionId 对应被选择的原会话。
- 如果以后引入围绕某条消息展开的一组回复，称为“讨论串”，另行定义。本次没有增加该实体；replyToMessageId 仍只是消息引用关系。

统一表述：**Agent 成员绑定会话，固定用户成员“你”始终可接收消息；消息显式 @ 成员，Conflua 去重、排除发布成员并校验非空，仅向 Agent 接收成员绑定的会话入队。**
