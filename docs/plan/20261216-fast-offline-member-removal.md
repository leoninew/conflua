# Plan / 计划：fast-offline-member-removal

最后修改时间: 2026-12-16 17:23:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261216-fast-offline-member-removal.md`（状态：`Accepted`）
- 验收范围：A01、A02、A03、A04、A05

## Technical decisions / 技术设计与决策

1. **删除场景专用会话关闭快速路径（`close_session_on_removal`）**：
   - 在 `src/conflua/application/members/sessions.py` 中新增内部辅助 `_close_unreferenced_session(session_id, *, on_removal: bool)`：先加 `self.guard.session(session_id)` 并校验 `session_bindings`（确保仍被其他活跃成员绑定时依旧抛 `SessionBoundElsewhereError`），当 `on_removal=True` 时优先调用 `driver.close_session_on_removal(session_id)`（若驱动未实现则回退 `driver.close_session(session_id)`）。`_close_after_removal()` 调用该辅助，`close_session()` 保持原语义不变。
   - 在 `src/conflua/infrastructure/runtimes/router.py` 的 `RuntimeRouter` 中实现 `close_session_on_removal(thread_id)`，按会话路由到目标适配器，若适配器实现 `close_session_on_removal` 则调用之，否则回退 `close_session`。
   - 在 `src/conflua/infrastructure/acp/adapter.py` 中实现 `close_session_on_removal(session_id)`：在 `_session_lock(session_id)` 内弹出 `_workers` 与 `_worker_launch_keys`；若 `worker is None` 直接返回 `ClosedSession(session_id=session_id, status="closed")`，不触碰 `_summary_lock`、不冷启子进程、不失效缓存；若存在 `worker` 则关闭之并在 `finally` 失效 summary 缓存。原有 `close_session(session_id)` 完整保留显式存在性检查与缓存失效契约。
   - 在 `src/conflua/infrastructure/claude/driver.py` 中实现 `close_session_on_removal(session_id)`：无活跃 worker 时直接返回 `ClosedSession(session_id=session_id, status="closed")`，避免遍历 `~/.claude/projects/*/*.jsonl`；有活跃 worker 时关闭客户端进程。
2. **Codex 关闭核验短路优化**：
   - 在 `src/conflua/infrastructure/codex/sessions.py` 中：
     - `_confirm_closed()` 先检查 `has_loaded_thread(rpc, thread_id)`，若仍在 loaded 中则立即报错，不再扫描 `archived=True` 历史分页。
     - `_handle_close_rejection()` 先查 `loaded`；若 `loaded` 且非 `"no rollout found"`，直接跳过 `unarchived` 与 `archived` 两次全量历史扫描；若查得 `unarchived=True`，跳过 `archived` 扫描。
3. **前端离线成员删除弹窗默认状态**：
   - 在 `web/src/domains/room/roomDeleteDialog.ts` 新增纯函数 `defaultCloseSessionState(target)`：`target?.kind === "member"` 且 `target.node.presence === "offline"` 时返回 `false`，其余返回 `true`。
   - 在 `web/src/domains/room/RoomDeleteDialog.vue` 中使用 `defaultCloseSessionState(target)` 初始化 `closeSession`；当 `closeSession` 为 `false` 时不展示无意义的绑定加载/阻塞提示，仅在勾选 `closeSession` 时触发并展示 `fetchSessionBindings` 校验（避免打开离线成员删除框时多余等待）。

## Implementation steps / 实施步骤

1. 修改 `src/conflua/infrastructure/acp/adapter.py`、`src/conflua/infrastructure/claude/driver.py`、`src/conflua/infrastructure/runtimes/router.py`、`src/conflua/application/members/sessions.py`、`src/conflua/infrastructure/codex/sessions.py`。
2. 修改 `web/src/domains/room/roomDeleteDialog.ts` 与 `web/src/domains/room/RoomDeleteDialog.vue`。
3. 补充后端单元测试（ACP、Claude、Router、Member removal、Codex）与前端单元测试（`web/tests/domains/room/RoomDeleteDialog.test.ts`）。
4. 运行后端 `pytest`、`mypy`、`ruff` 与前端 `vitest`、`typecheck`、`lint`、`format`，记录验证报告并更新频道任务 `T2` 状态。

## Tasks and coordination / 子任务与协调

- 本轮为小变更，不拆分子任务；动态进度维护在 Conflua 频道 `0SHQWAJKG02B9` 任务 `T2`（`0SHZG381801ZB`），负责人：`开发`（`0SHZ8TEWG00G5`）。
- 阶段授权：用户于频道 `0SHQWAJKG02B9` 消息序号 `56` 授权连续推进 Intent → Plan → Implementation → Verification。

## Checks and review / 检查与审查记录

- 已完成全部检查并记入 `docs/verification/20261216-fast-offline-member-removal.md`：
  - 后端：相关 186 项定向单测 + 全量 1263 项单测通过；`mypy src tests`（461 文件零问题）、`ruff check .`、`ruff format --check .` 通过。
  - 前端：`prettier --check .`、`eslint .`、`vue-tsc --build`、`vitest run`（123 文件 / 894 用例）全部通过。
  - 频道任务 `T2`（`0SHZG381801ZB`）已更新为 `done`。
