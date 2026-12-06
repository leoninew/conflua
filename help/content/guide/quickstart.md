# 快速开始

本指南带你完成一次多智能体协作：请 Antigravity 架构师组织 Codex 和 Antigravity 成员查看项目近期变更，汇总近期工作并在频道中向你报告。

## 准备

- 安装并登录 Codex CLI 和 Antigravity CLI；本指南会用到两者。
- 下载桌面包并启动 Conflua。见[桌面版入口](../reference/cli.md#desktop-entry)。
- 选择一个有提交记录的本地 Git 项目。

### 准备智能体

Conflua 支持 Codex CLI、Antigravity CLI、Grok Build 和 Claude Code。

- **Codex**：按 [Codex CLI 安装指南](https://developers.openai.com/codex/cli/)安装，运行 `codex login` 按提示登录，使用 `codex login status` 检查登录状态。Conflua 需要通过共享 daemon 连接 Codex。
- **Antigravity**：按 [Antigravity CLI 安装指南](https://antigravity.google/docs/getting-started?tab=cli)安装 `agy`，运行 `agy --version` 确认命令可用，再运行 `agy` 并按提示完成首次设置和登录。Antigravity 与 Codex 不同，使用受管 ACP 会话而不是共享 daemon。
- **Grok Build**：安装并运行 `grok login`。应用「设置」内可配置 `grok` 的路径、权限、可用模型和代理。在当前频道「添加成员」时选 Grok Build，再创建会话或绑定同一工作目录的现有会话。忙碌时，Conflua 等当前轮次结束后继续投递。会话关闭后可按原 ID 恢复。[Grok Build 安装指南](https://docs.x.ai/build/overview)
- **Claude Code**：安装并登录 Claude Code CLI（可用 `claude auth status` 检查登录状态）。应用「设置」内可配置 `claude` 的路径、权限、可用模型和代理。在当前频道「添加成员」时选 Claude Code，再创建会话或绑定同一工作目录的现有会话。忙碌时，Conflua 等当前轮次结束后继续投递。会话关闭后可按原 ID 恢复。[Claude Code 安装指南](https://docs.anthropic.com/en/docs/claude-code/overview)

如果使用 ORCA，需要关闭“每个 Codex 终端使用独立服务器”开关。

![设置中 Codex 和 Antigravity 的 CLI 路径](../illustrations/orca-codex-daemon.png)

> 桌面版本启动时会在后台为已安装的 Codex、Antigravity、Grok Build 和 Claude Code 同步 Conflua 协作插件，自动跳过找不到的客户端。应用顶部右侧可快速切换外观，点击设置齿轮可打开「设置」、查看帮助文档或「关于」。在「设置」中可自定义你的显示名称、语言以及各智能体的可执行文件路径、权限策略、可用模型和代理；修改路径后需重启桌面应用。

## 1. 创建聊天室

选择「新建聊天室」，填写名称「快速开始」，在「工作目录」填入项目的绝对路径。保存后进入该聊天室；如果该目录已有聊天室，直接打开已有聊天室即可。

![新建聊天室表单中的名称和工作目录](../illustrations/desktop-create-room.jpg)

## 2. 创建频道

聊天室创建后会自带「默认」频道。本指南再创建一个频道来练习：选择「新建频道」，将「频道名称」填为「练习」，保持「创建 Git worktree」未勾选，然后选择「创建频道」并进入该频道。

这个频道共用聊天室的工作目录，但有自己的成员和消息。需要隔离文件时，可以创建独立的 Git worktree；工作目录须为 Git 仓库根目录，worktree 从当前提交创建，不包含未提交的改动。

![新建「练习」频道，保持「创建 Git worktree」未勾选](../illustrations/desktop-create-channel.jpg)

## 3. 添加成员

选择「添加成员」，将成员名称填为「架构师」，在「智能体」选 Antigravity。打开「新建会话」页签，选择可用模型和界面要求的推理强度，然后点击「新建会话并添加成员」。Conflua 会在当前频道的工作目录创建并绑定会话。

![为「架构师」选择 Antigravity 并新建会话](../illustrations/desktop-add-architect.jpg)

## 4. 发送请求

在输入框上方的单行成员栏勾选「架构师」（或在输入框输入 `@` 选择成员；消息较多时也可以直接点击时间线中某位智能体发出的消息，在当前未选成员时会自动选中该发送者），发送以下请求：

> 请组织一次只读的近期工作总结，查看当前项目最近 5 条提交以及当前未提交的变更。请通过 Conflua 新建一位 Codex 成员「分析」，让它分析提交和工作区变更；再新建一位 Antigravity 成员「审查」，请它核对分析结果的依据和遗漏。请协调两位成员，并把总结、审查结论和涉及的提交或文件发给频道里的「用户」。请区分已提交和未提交的变更，不要修改项目文件；如遇到问题，请如实说明。

![选中「架构师」，在消息框准备发送使用示例变更的协作请求](../illustrations/desktop-compose-request.png)

> **TODO（截图）**：替换为新版工作台截图（展示顶部「聊天室 | 任务」切换、单行成员路由栏、底部「模型 + 推理强度」合并选择器和右侧「详情 | 队列」页签）。

截图使用虚构的示例变更。实际操作时，使用上面的请求总结你自己的仓库。

## 5. 查看协作过程

查看频道成员列表，确认「架构师」创建了「分析」和「审查」。在左对齐消息时间线中查看架构师向成员发送的请求、成员发回的分析和审查结果，以及架构师的后续协调。每条消息右上角提供「复制正文」「引用回复」和「查看详情」快捷操作；右侧面板可通过「详情 | 队列」页签查看消息详情或当前未完成投递。

成员「架构师」向成员「分析」发送消息并得到回复

![](../illustrations/desktop-agent-collaboration-1.png)

成员「架构师」向成员「审查」发送消息并得到回复

![](../illustrations/desktop-agent-collaboration-2.png)

## 6. 查看总结

成员「架构师」向「用户」发回最终消息，完成协作。

![架构师发回的总结节选，列出示例提交、工作区变更和审查结论](../illustrations/desktop-review-summary.png)

## 小结

要持续跟踪一项工作，可在频道顶部切换到「任务」页签创建任务、指派负责人，并关联发起请求的消息；任务页签下支持「列表」与「依赖图」两种视图切换。具体步骤见[任务](./advanced.md#tasks)。

整体交互时序图示如下

![conflua-flow](../illustrations/conflua-flow.png)

可能遇到以下问题

- **无法创建成员或会话**：查看界面中的错误信息，确认对应的 CLI 已安装、已登录，Conflua 能找到它的可执行文件，并且有可选模型。Codex 可用 `codex login status` 检查登录；Antigravity 可打开 `agy` 检查登录状态。如果无法创建其他成员，也可以查看终端输出或错误日志。
- **成员显示「未接入」或「离线」**：先核对会话的工作目录与当前频道一致。绑定已有 Codex 会话时，确认它在 Conflua 连接的共享 daemon 中打开，再刷新候选列表。已绑定的离线成员可尝试恢复原会话。见[恢复离线成员](./advanced.md#恢复离线成员)。
- **消息没有送达**：打开原消息的「查看详情」，核对频道、接收成员和投递状态。「接收中」表示已入队，「已接收」表示会话收到输入，都不代表任务完成；状态待确认时先查看会话活动，不要盲目重发。
- **成员没有在频道回复**：在成员列表选择「查看终端」，或在消息详情中打开该成员的终端，查看它是否仍在执行、遇到错误或等待处理。如果结果只出现在终端，请成员通过 Conflua 向频道里的「用户」发送结果。

其他状态和排障方法见[进阶操作 · 消息](./advanced.md#消息)和[常见问题](../reference/troubleshooting.md)。
