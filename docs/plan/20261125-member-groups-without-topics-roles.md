# Plan / 计划：退役话题和预置成员角色

最后修改时间: 2026-11-25 14:58:45

## 审查状态

Accepted

## 实施方案

1. 从后端、HTTP、CLI、MCP、Web 和活动帮助移除话题、模板、订阅、角色提示及话题位置入口。
2. 保留显式成员目标与历史 `message_recipients`，重建上下文查询表以去掉 `topic_id`。
3. 新增 `remove_topics_roles_20261125` 迁移；应用启动时由 Alembic 初始化新库或自动升级当前链上的旧库。
4. 删除专用手动清理脚本，保留项目通用迁移入口。
5. 升级开发库，用 `dbtalk` 核对版本、旧表、保留数据行数和完整性；不新增或运行迁移单元、集成测试。

## 数据约束

清理删除 `member_topic_positions`、`message_topics`、`member_topics`、`topic_settings`、`topics`、`member_roles` 及其数据。保留成员、会话、消息正文、实际接收人、投递、上下文查询明细和图片。旧消息不转换成尚未授权的分组模型。

## 明确不做

本轮不实现成员分组、分组树、分组路由、成员/会话六个原子命令、Web/skill 默认组合、Codex attach/reconnect、关闭或永久删除会话，也不加入 `allow_legacy_upgrade` 或运行时兼容层。

## 检查入口

- `uv run --locked pytest -q tests/unit`
- `uv run --locked pytest -q -m integration tests/integration`
- Web `vue-tsc --build`、Vitest、ESLint
- `uv run --locked ruff check .`、`git diff --check`
- 本轮迁移用 `dbtalk` 直接核对开发库，不运行上述单元或集成测试

## 任务登记

方案修订 4。用户授权自动清理、移除专用脚本及本次迁移测试、升级开发库；先前尚未分配的分组任务仍不在本计划内。

| ID | 任务文档 | 直接前置任务与要求 | 预期交付与验收 | 意图验收归属 |
| --- | --- | --- | --- | --- |
| T01 | [删除与清理](../task/20261125-member-groups-without-topics-roles/T01-legacy-deletion-and-cleanup.md) | 无 | 旧入口移除、标准 Alembic 自动迁移、开发库核对记录 | A01–A04 |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线 / 交付位置 | 仲裁结论 / 当前阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | running | 原分配的主责会话 | `T01-20261125-112100-cleanup` | 基线 `72404c6`；交付 `6b96615` | 迁移和 Web 引用修复均已提交。架构已补齐[验证记录（草稿）](../verification/20261125-member-groups-without-topics-roles.md)，执行状态待主责仲裁。 |

### 交付审查记录

2026-11-25 13:44:19，按当时的修订 3 核对工作区，T01 从 `submitted` 退回 `running`。以下四项是当时的返工意见，不是当前迁移指南。

- A02：`create_database()` 无条件调用 `run_migrations()`；临时旧库在普通启动后六表消失，当前测试还把此行为断言为成功。需分开验证空库初始化、非空旧库启动拒绝且无修改，以及显式升级成功。
- A02：`migrations/README.md` 指定的 `scripts/remove-topics-roles.py` 不在交付中。需补齐仅针对指定现有文件的入口，验证有效副本及不存在的路径。
- A04：`RoomComposer.vue` 的 `quote()` 用原消息的 `mentionedMemberIds` 替换当前草稿收件人。需验证已选和未选收件人两种情况下，引用均不从原消息带入目标。
- 基线升级测试传给 `assert_current_schema()` 的是 fixture 定义，而非刚升级的 `path`。本次 Python 单元与集成测试为 535 通过、1 失败；`mypy src tests` 报 10 处，其中一处对应这个断言。Web 类型检查、239 项 Vitest、Ruff 和 `git diff --check` 通过。迁移只使用临时库。

2026-11-25 13:54:36，用户决定采用自动迁移并移除专用脚本及迁移测试，取代修订 3 的迁移相关审查要求。开发库迁移和核对见 T01。

同日，用户明确 A04 的引用对象是消息本体；主责修复并回报 Web 引用行为。该修复与迁移均可在 `6b96615` 核对，原审查中的收件人覆盖问题不再是实现缺口。当前频道仅续办文档，不另行分配分组或会话操作任务。

## 恢复

正式切换前必须停止所有写入者，同时备份数据库和同级图片目录。迁移失败时不切换；切换后的回滚使用原数据库与图片配对备份。代码回退不能恢复物理删除的数据。
