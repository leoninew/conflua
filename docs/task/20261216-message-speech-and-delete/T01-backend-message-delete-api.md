# Task / 子任务 T01：backend-message-delete-api

最后修改时间: 2026-12-16 16:12:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：
  - 意图：`docs/intent/20261216-message-speech-and-delete.md`（`Accepted`）
  - 总计划：`docs/plan/20261216-message-speech-and-delete.md`（任务 ID：`T01`，频道任务 `T1`=`0SHYQWY8401Y3`，方案修订：`r1`）
- 交付与验收：
  - 交付：单条消息软删仓储方法、按消息软删投递仓储方法、`RoomChangeKind` 扩展 `"message_deleted"`、`MessageService.delete_message`、`DELETE /api/channel/{channel_id}/message/{message_id}` HTTP 路由及对应后端单元测试。
  - 验收归属：`A03`、`A06`（后端部分）。
- 工作范围与直接依赖：
  - 直接前置任务：无（基线 `2ca823e`，分支 `develop`）。
  - 允许修改文件范围：
    - `src/conflua/domain/rooms/models/rooms.py`
    - `src/conflua/application/messages/ports.py`
    - `src/conflua/application/delivery/ports.py`
    - `src/conflua/application/messages/service.py`
    - `src/conflua/infrastructure/persistence/repositories/messages.py`
    - `src/conflua/infrastructure/persistence/repositories/deliveries.py`
    - `src/conflua/interfaces/http/messages/routes.py`
    - 对应后端单元测试（`tests/unit/` 与必要的测试替身/stub）
  - 共享约束：不得修改 `web/`、`src/conflua/interfaces/_client_messages.py`、`src/conflua/interfaces/cmds/`、`src/conflua/interfaces/mcp.py`、`plugins/`，不新增数据库迁移。
- 技术方案与检查：
  1. `RoomChangeKind` 新增 `"message_deleted"`；
  2. `MessageRepository` / `SQLAlchemyMessageRepository` 新增 `mark_deleted(room_id, channel_id, message_id, deleted_at) -> bool`（条件含 `is_deleted == false()`，更新 `is_deleted/deleted_at/updated_at` 并通过 `returning` 返回是否命中）；
  3. `DeliveryRepository` / `SQLAlchemyDeliveryRepository` 新增 `soft_delete_by_message(room_id, channel_id, message_id, deleted_at) -> int`（软删该消息全部未删投递记录，避免滞留投递队列与污染摘要统计）；
  4. `MessageService.delete_message(room_id, message_id) -> None`：调用 `resolve_active_channel` 拒绝归档只读频道，调用 `mark_deleted`（未命中抛 `RoomNotFoundError("消息不存在", code="message_not_found")`），调用 `soft_delete_by_message`，追加 `"message_deleted"` 事件（`entity_id=message_id, message_id=message_id`）；不撤回或打断外部 Agent 会话；
  5. `src/conflua/interfaces/http/messages/routes.py` 新增 `@router.delete("/message/{message_id}", status_code=204)`；
  6. 补齐单测覆盖：删除人类消息、删除智能体消息、已删消息从列表/单查/队列/摘要统计中消失且 `seq` 不复用、重复删除返回 `404 message_not_found`、归档频道删除返回 `409 channel_archived`、事件流产出 `"message_deleted"` 事件、重放已删消息 `publication_id` 保持既有 `publication_cleared` 语义；
  7. 检查入口：
     - `uv run --locked --no-sync mypy src tests`
     - `uv run --locked --no-sync ruff check .`
     - `uv run --locked --no-sync ruff format --check .`
     - `uv run --locked --no-sync pytest tests/unit`
  8. 风险：同步检查是否有测试里的 fake/in-memory repository 实现了 `MessageRepository` 或 `DeliveryRepository` 协议，需同步补齐新方法签名以免 `mypy` 或单测失败。

## Handoff and reception / 交接与接收

- 分配与授权：权威总计划 `r1` ｜ 分配编号 `A01-T01` ｜ 执行者 `后端开发`（`0SHYZ51AG01HW`） ｜ 授权依据：频道 `0SHYNFFS002J4` `seq: 5`
- 工作区、基线和前置版本：工作区 `D:/SourceCodes/mywork/conflua`，基线 `2ca823e`（`develop`），无前置产物
- 回报位置与渠道：本文件 `Progress and submission` 章节 + 频道 `0SHYNFFS002J4` 定向回报主责 `产品`（`0SHYNJ4T8023P`）
- 接收记录：2026-12-16 16:08:30 已由 `后端开发`（`0SHYZ51AG01HW`）按 `A01-T01` 接收，核对工作区 `D:/SourceCodes/mywork/conflua`、分支 `develop`、基线 `2ca823e` 与总计划 `r1` 契约一致，已将频道任务 `T1`（`0SHYQWY8401Y3`）置为 `in_progress` 并开始实施。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成 `T01`（`A01-T01`）全部代码实施与后端单元测试验证，无阻塞，未执行 `git commit`。
- 交付：
  - `src/conflua/domain/rooms/models/rooms.py`：`RoomChangeKind` 新增 `"message_deleted"`；
  - `src/conflua/application/messages/ports.py` & `src/conflua/infrastructure/persistence/repositories/messages.py`：新增 `mark_deleted(room_id, channel_id, message_id, deleted_at) -> bool`（过滤 `is_deleted == false()`，更新 `is_deleted/deleted_at/updated_at` 并通过 `.returning(MessageRecord.id)` 返回命中结果，不复用 `seq`）；
  - `src/conflua/application/delivery/ports.py` & `src/conflua/infrastructure/persistence/repositories/deliveries.py`：新增 `soft_delete_by_message(room_id, channel_id, message_id, deleted_at) -> int`（软删目标消息下全部未删投递记录，避免残留队列与污染摘要统计）；
  - `src/conflua/application/messages/service.py`：新增 `MessageService.delete_message(room_id, message_id) -> None`，调用 `resolve_active_channel` 拒绝归档只读频道（`409 channel_archived`），软删消息（未命中抛 `404 message_not_found`）及关联投递，并写入 `"message_deleted"` 实时事件（`entity_id=message_id, message_id=message_id`），不撤回或打断外部智能体会话；
  - `src/conflua/interfaces/http/messages/routes.py`：新增 `DELETE /api/channel/{channel_id}/message/{message_id}`（返回 `204 No Content`，接入 `RequestRoomIdDependency` 与 `MessageServiceDependency`）；
  - 单元测试：
    - 更新 `tests/unit/application/conftest.py`（为 `MessageRepository` / `DeliveryRepository` mock 补充新方法默认值）；
    - 更新 `tests/unit/application/test_message_service.py`（新增活跃频道删除、不存在消息 `404 message_not_found`、归档频道 `409 channel_archived` 3 个用例）；
    - 更新 `tests/unit/interfaces/test_http_caller_validation.py`（将 `delete_message` 纳入协作路由作用域断言）；
    - 新增 `tests/unit/infrastructure/test_message_delete_repository.py`（验证消息/投递软删隔离、幂等返回、`next_seq` 单调不复用、列表/队列/摘要过滤与 `publication` 记录保留）；
    - 新增 `tests/unit/interfaces/http/test_message_delete_routes.py`（端到端验证人类与智能体消息删除返回 `204`、从列表/单查/按序号查/队列/活动摘要消失、`seq` 不复用、事件流产出 `"message_deleted"` 且不触发 `resyncRequired`、重复删返回 `404 message_not_found`、不存在频道返回 `404 channel_not_found`、归档频道返回 `409 channel_archived`、重放已删消息 `publication_id` 返回 `409 publication_cleared` 且单查返回 `404 publication_not_found`）。
- 版本和证据：
  - 工作区：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `2ca823e`，未提交工作区变更，严格限定在 `T01` 授权文件范围内，未改动 `web/`、`_client_messages.py`、`cmds/`、`mcp.py`、`plugins/` 或数据库迁移）。
- 检查和验收：
  - `uv run --locked --no-sync mypy src tests`：通过（`Success: no issues found in 459 source files`）
  - `uv run --locked --no-sync ruff check .`：通过（`All checks passed!`）
  - `uv run --locked --no-sync ruff format --check .`：通过（`1076 files already formatted`）
  - `uv run --locked --no-sync pytest tests/unit`：通过（`1212 passed in 49.79s`）
  - `git diff --check -- src tests`：通过（无空白/格式问题）
- 风险与未完成项：
  - 软删消息后，`deliveries.soft_delete_by_message` 仅标记 Conflua 本地投递记录已删，不撤回或中断已送达外部 Agent 会话的上下文（符合 `D03` 与总计划契约）；
  - 依赖本契约的 `T02`（Client/CLI/Skill）待主责审查验收 `T01` 后按序启动；频道任务 `T1` 保持 `in_progress` 待主责复核关闭。
