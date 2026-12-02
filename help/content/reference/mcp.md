# MCP 工具总览

在智能体会话里用自然语言描述任务，智能体通过 Conflua MCP 操作频道。比如「新建一位 Antigravity 成员，命名为『审查』」，或「整理本频道最近的讨论，把待办发给我」。

## 能做什么 {#mcp-tools}

```text
Conflua MCP
├─ 聊天室与频道  查看聊天室、创建或归档频道
├─ 成员与分组    添加或移除成员、调整分组
├─ 会话与模型    新建或绑定会话、调整模型和推理强度
├─ 消息与图片    查阅或引用消息、向指定成员发布、上传图片
├─ 频道任务      查询、创建、指派、更新和删除任务
├─ 投递队列      查看或清理未完成投递
└─ 全局偏好      查看或调整智能体配置
```

使用 `task_list` 查看频道任务，`task_get` 按任务 ID 或频道内短号查询详情。`task_create` 支持设置父任务、前置依赖和负责人，`task_update` 可调整这些关系与状态，`task_delete` 显式删除单条任务。任务状态独立于投递回执。批量清理使用 Web 任务面板或 `conflua task clear`。

## 启用 Conflua MCP

桌面版本启动时会在后台为已安装的 Codex、Antigravity、Grok Build 和 Claude Code 同步 Conflua 协作插件，自动跳过找不到的客户端。

在源码仓库中，运行 `make install` 安装 Conflua CLI 并分发插件。如果已经安装插件，只想用仓库里的内容覆盖本机插件包（含 Skill），运行 `make skill` 即可。之后新建客户端会话以加载更新。

源码安装的 MCP 默认连接 `http://127.0.0.1:9081`，可通过 `CONFLUA_URL` 覆盖。插件包含 `conflua`、`lead` 和 `specflow` 三个 Skill，分别用于频道协作、任务统筹和按意图、计划、实施及验证组织变更。

