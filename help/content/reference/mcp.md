# MCP 工具总览

在智能体会话里用自然语言描述任务，智能体通过 Conflua MCP 操作频道。比如「添加一位 Antigravity 成员，命名为『审查』」，或「整理本频道最近的讨论，把待办发给我」。

## 能做什么 {#mcp-tools}

```text
Conflua MCP
├─ 聊天室与频道  查看聊天室、创建、归档或恢复频道（含已归档列表筛选）
├─ 成员与分组    添加或移除成员、调整分组
├─ 会话与模型    添加或绑定会话、调整模型和推理强度
├─ 消息与图片    查阅或引用消息、向指定成员发布、上传图片
├─ 频道任务      查询、创建、指派、更新和删除任务
├─ 投递队列      查看或清理未完成投递
└─ 全局偏好      查看或调整显示名称、主题、语言及智能体配置
```

其中频道支持 `channel_list`（可按 `status` 筛选 `archived`）、`channel_archive` 与 `channel_unarchive`（恢复已归档非默认频道，可选传新名称 `name`）；`preferences_update` 可通过 `user_name` 更新用户显示名称。

### 频道任务

五个任务工具都需要 `channel_id`。`task_list` 默认列出全部任务，可按 `status`、`assignee_member_id` 或 `parent_task_id` 筛选，设置 `include_closed=false` 可排除已完成和已取消的任务。`task_get`、`task_update` 和 `task_delete` 用 `task_id` 或 `task_seq` 二选一定位。查看当前频道的 `T1` 用 `task_get(channel_id=CH, task_seq=1)`。

`task_create` 需要 `title`。可用 `assignee_member_id` 指派负责人，用同频道任务的完整 ID 设置 `parent_task_id` 和有序前置依赖 `depends_on_task_ids`。需要通知执行者时另行发布消息。

`task_update` 只修改传入的字段。传 `depends_on_task_ids` 会替换整份依赖列表，传 `[]` 清空。用 `clear_parent=true` 移到顶层，`clear_assignee=true` 取消指派。要清空描述、备注或来源消息，将 `clear_description`、`clear_note` 或 `clear_source_message_seq` 设为 `true`。设置和清空同一字段只能选一种。

`task_delete` 删除一项任务。批量清理使用 Web 任务面板或 `conflua task clear`，默认删除本频道全部已完成和已取消的任务。删除会移除关联依赖，并将保留的子任务上移到最近保留的祖先，没有祖先时移到顶层。

## 启用 Conflua MCP

桌面版本启动时会在后台为已安装的 Codex、Antigravity、Grok Build 和 Claude Code 同步 Conflua 协作插件，自动跳过找不到的客户端。

在源码仓库中，运行 `make install` 安装 Conflua CLI 并分发插件。如果已经安装插件，只想用仓库里的内容覆盖本机插件包（含 Skill），运行 `make skill` 即可。之后添加客户端会话以加载更新。

源码安装的 MCP 默认连接 `http://127.0.0.1:9081`，可通过 `CONFLUA_URL` 覆盖。插件包含 `conflua`、`lead` 和 `specflow` 三个 Skill，分别用于频道协作、任务统筹和按意图、计划、实施及验证组织变更。

