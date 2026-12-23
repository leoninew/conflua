# Task / 子任务 T01：db-metadata-tx-boundary

最后修改时间: 2026-12-23 13:03:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20261223-fs-tx-isolation-and-lan-reconcile.md](../../intent/20261223-fs-tx-isolation-and-lan-reconcile.md)
  - 总计划：[20261223-fs-tx-isolation-and-lan-reconcile.md](../../plan/20261223-fs-tx-isolation-and-lan-reconcile.md)（`rev-1`）
  - 对应频道任务：`T3`（`0SM5R7NQG08CG`，父任务 `T2` / `0SM5R5Z2G0BZB`）
- **交付目标与验收**：
  - 交付纯 DB 版本的 `build_metadata()`、事务外补全函数 `attach_metadata_repository_key()`，以及全仓 11 处调用点向事务外迁移和事务边界单测。
  - 覆盖意图验收标准：`A01`（及支撑 `A05`）。
- **可写范围与前置依赖**：
  - **直接前置依赖**：无（基线 `develop@1baca124`）。
  - **可写文件边界**：
    - `src/conflua/application/persistence.py`
    - `src/conflua/application/rooms/queries.py`
    - `src/conflua/application/rooms/service.py`
    - `src/conflua/application/members/service.py`
    - `src/conflua/application/members/sessions.py`
    - 相关应用层单测（`tests/unit/application/rooms/`、`tests/unit/application/members/`）
  - **共享约束**：不得修改 `infrastructure/git/` 与 `infrastructure/remote_access/`（分属 `T02` / `T03`）；保持 `RoomMetadata` / `RoomSnapshot` / `ChangedMember` / `ClearedRoom` DTO 契约与返回值不变。
- **实施步骤与检查入口**：
  1. 在 `src/conflua/application/persistence.py` 中移除 `build_metadata()` 的 `repository_resolver` 参数及内部的 `attach_repository_key()` 调用；新增 `attach_metadata_repository_key(metadata: RoomMetadata, repository_resolver: RepositoryKeyResolver | None = None) -> RoomMetadata`（若 `room` 发生变化则返回更新后的 `RoomMetadata` 副本）。
  2. 改造 `src/conflua/application/rooms/queries.py`：
     - `RoomReader.metadata()`：在 `with self.scope.read()` 内仅构造纯 DB `metadata`，离开 `with` 后再调用 `attach_metadata_repository_key()`；
     - `RoomReader.snapshot()`：在 `with self.scope.read()` 内构造纯 DB `metadata` 与 `page`，离开 `with` 后再对 `metadata` 补全 `repository_key` 并组装 `RoomSnapshot`。
  3. 改造 `src/conflua/application/rooms/service.py`：`RoomService.clear_room()` 在离开 `with self.scope.write()` 后补全 `ClearedRoom.metadata`。
  4. 改造 `src/conflua/application/members/service.py`：
     - `update_member()`（含 `_migrate_member()` 路径与二次 `rename_session` 后重查路径）、`delete_member()`、`_create_member()`、`_bind()`、`unbind()` 全部在离开 `with scope()` / `with self.scope.read()` / `with self.scope.write()` 块后再补全 `ChangedMember.metadata`（注意 `update_member` 的 `MemberUpdatePartialError` 异常携带 `changed` 时同样已补全 `metadata`）。
  5. 改造 `src/conflua/application/members/sessions.py`：
     - `resume_member_session()`、`close_member_session()` 在离开 `with self.scope.write()` 块后再补全 `ChangedMember.metadata`（注意 `resume_member_session` 的 `try/except` 错误边界保持不变，避免把磁盘补全异常误报成 `observation_save` 失败）。
  6. 补充针对性单测：使用自定义 `RepositoryScope` 探针与 spy `RepositoryKeyResolver`，断言 `RoomReader.metadata()`、`RoomReader.snapshot()`、`RoomService.clear_room()`、`MemberService` 变更方法与 `MemberSessionCoordinator` 在调用 `repository_resolver.resolve()` 时 `in_scope == False`。
  7. 必跑检查：`uv run --locked --no-sync mypy src tests`、`uv run --locked --no-sync ruff check src tests`、`uv run --locked --no-sync pytest tests/unit/application/`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua`（`develop@1baca124`）
- 实际变更与偏差：
  - `src/conflua/application/persistence.py`：移除 `build_metadata()` 的 `repository_resolver` 参数，新增 `attach_metadata_repository_key()`；
  - `src/conflua/application/rooms/queries.py`、`src/conflua/application/rooms/service.py`、`src/conflua/application/members/service.py`、`src/conflua/application/members/sessions.py`：全部 11 处调用点已迁移至 `scope.read()` / `scope.write()` 事务块之外补全 `repository_key`；
  - `tests/unit/application/test_metadata_transaction_boundary.py`：新增 5 项事务边界断言单测（覆盖 `RoomReader`、`RoomService`、`MemberService` 含部分失败异常、`MemberSessionCoordinator`）；
  - 范围无偏差。
- 检查结果：`mypy src tests`（0 issues）、`ruff check .`（passed）、`ruff format --check .`（passed）、`pytest tests/unit/application/test_metadata_transaction_boundary.py`（`5 passed`）及全仓 `pytest tests/unit scripts/test_agent.py`（`1613 passed`）。
- 风险与阻塞：无；写请求在 `RequestTransactionMiddleware` 下的有界保护由 `T02` 协同兜底。
