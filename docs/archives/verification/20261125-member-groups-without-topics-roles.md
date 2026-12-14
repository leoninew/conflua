# Verification / 验证：退役话题和预置成员角色

最后修改时间: 2026-11-25 14:58:45

## 审查状态

Draft。本次按文档续办请求汇总证据，供主责审查；不是新的迁移、测试执行或正式验收。

## 交付版本与范围

[意图 A01–A04](../intent/20261125-member-groups-without-topics-roles.md) 由 [T01](../task/20261125-member-groups-without-topics-roles/T01-legacy-deletion-and-cleanup.md) 单独交付，无前置任务。`git diff --name-status 72404c6 6b96615` 与[计划修订 4](../plan/20261125-member-groups-without-topics-roles.md) 对齐：改动覆盖 SQL 迁移、ORM 和业务路由、HTTP/CLI/MCP、Web、帮助及相应测试契约。Web 引用修复已包含在该提交。没有树形分组、新路由或成员与会话命令拆分，也没有保留专用清理脚本。

## 验收依据

| 验收项 | 依据与检查边界 |
| --- | --- |
| A01 物理删除 | [清理 SQL](../../migrations/sqlite/sql/0005_remove_topics_roles/01_cleanup.up.sql) 重建上下文查询并去掉 `topic_id`，按依赖删除全部六张旧表。T01 记录开发库升级后六表均不存在。 |
| A02 升级与回滚 | [启动入口](../../src/conflua/infrastructure/persistence/dependencies.py) 与显式命令均走 Alembic。[在线迁移](../../migrations/sqlite/env.py) 对标准连接显式开启事务，包含 DDL、数据和 revision。T01 记录开发库显式升级成功；本次未重演启动升级或注入故障验证回滚。 |
| A03 历史保留 | 清理 SQL 回填上下文查询及关联明细，将旧 `topic`、`position` 事件归一为 `room`，不重算历史接收人、不删除普通消息（包括已发出的角色提示）。T01 记录保留表行数未变、完整性和外键检查通过；行数一致不是逐字段比对，本次也未校验图片文件内容。 |
| A04 入口与路由 | [草稿](../../web/src/domains/room/RoomComposer.vue) 的 `quote()` 只改引用 ID；[取消引用](../../web/src/domains/room/RoomPage.vue) 不清空收件人；[发布规则](../../src/conflua/domain/rooms/rules.py) 从本次点名计算接收人。[用户帮助](../../help/content/guide/routing.md) 与仓库内的协作 skill 均要求显式选人。主责对已选、未选、更换和取消引用的核对见 T01。 |

## 复核与剩余风险

- 本次核对提交差异、迁移 SQL、启动及发布代码和活动文档；未操作数据库，未运行单元、集成或浏览器测试。修订 3 的旧测试结果不作为 `6b96615` 的全量通过记录。
- 旧 MCP 进程即使点名正确，也可能附带已退役的 `topicIds: []` 并收到 HTTP 422。更新客户端并重启加载该 MCP 的会话；发布结果不确定时先按原 `publication_id` 查询。原频道 #686、#687 的双向回执证明重启后发布和投递可用，不代替 UI 验证。
- 物理删除后不支持降级。首次启动新版本前须备份数据库及同级图片目录；恢复必须使用同一停机点的配对备份，见[迁移指南](../../migrations/README.md)。

实现和开发库记录支持本轮清理目标；由主责根据上述证据与未运行项决定是否接受 T01，再更新总计划。本文不授权后续分组实现。
