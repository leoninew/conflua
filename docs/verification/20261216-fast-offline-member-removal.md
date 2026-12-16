# Verification / 验证：fast-offline-member-removal

最后修改时间: 2026-12-16 17:30:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 对照 `docs/intent/20261216-fast-offline-member-removal.md` 与 `docs/plan/20261216-fast-offline-member-removal.md` 核对全部代码差异（13 个受控源码/测试文件，`+299/-35`），无范围外改动。
- 涉及文件：
  - 后端：`src/conflua/application/members/sessions.py`、`src/conflua/infrastructure/runtimes/router.py`、`src/conflua/infrastructure/acp/adapter.py`、`src/conflua/infrastructure/claude/driver.py`、`src/conflua/infrastructure/codex/sessions.py`
  - 前端：`web/src/domains/room/roomDeleteDialog.ts`、`web/src/domains/room/RoomDeleteDialog.vue`
  - 单测：`tests/unit/application/test_member_binding.py`、`tests/unit/infrastructure/antigravity/test_antigravity_driver.py`、`tests/unit/infrastructure/claude/test_runtime.py`、`tests/unit/infrastructure/codex/test_driver.py`、`tests/unit/infrastructure/runtimes/test_router.py`、`web/tests/domains/room/RoomDeleteDialog.test.ts`

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `test_close_session_on_removal_skips_acp_spawn_when_offline_and_closes_live_worker` 验证离线 ACP 会话 0 次子进程启动且保留缓存、活跃 worker 正常关闭；`test_claude_close_session_on_removal_skips_disk_scan_when_offline` 验证离线 Claude 不扫盘、活跃 worker 正常关闭；`test_runtime_router_close_session_on_removal_prefers_fast_path_with_fallback` 与 `test_remove_member_uses_close_session_on_removal_when_supported` 验证删除链路路由正确。 |
| A02 | 通过 | 既有 `test_presence_cache_tracks_create_close_and_authoritative_lookup[False/True]` 与新增 `test_remove_member_uses_close_session_on_removal_when_supported` 验证显式 `close_session()` 契约（含 `session_not_found` 与缓存失效）完整保留。 |
| A03 | 通过 | `test_close_session_rejects_when_session_is_still_loaded` 与新增 `test_close_session_confirm_short_circuits_when_thread_remains_loaded` 验证 Codex 在 `loaded=True` 时仅执行 `thread/archive` + `thread/loaded/list` 即短路，不再全量扫描历史分页；既有 4 项 Codex 关闭单测全通过。 |
| A04 | 通过 | `RoomDeleteDialog.test.ts` 验证 `defaultCloseSessionState` 对 `offline` 成员返回 `false`，对 `available`/`busy`/`unknown` 成员及房间/频道/分组返回 `true`；`RoomDeleteDialog.vue` 仅在勾选 `closeSession` 时请求并展示 `fetchSessionBindings`。 |
| A05 | 通过 | 后端 `mypy`、`ruff`、`pytest` 与前端 `prettier`、`eslint`、`vue-tsc`、`vitest` 全部通过（见下表）。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync pytest tests/unit scripts/test_agent.py` | 1262 passed（仅新增 `test_antigravity_driver.py` 启动次数断言修正后复验全绿） |
| `uv run --locked --no-sync pytest tests/unit/infrastructure/antigravity/test_antigravity_driver.py tests/unit/infrastructure/claude/test_runtime.py tests/unit/infrastructure/codex/test_driver.py tests/unit/infrastructure/runtimes/test_router.py tests/unit/application/test_member_binding.py tests/unit/application/test_channel_service.py tests/unit/application/test_room_service.py` | 186 passed in 0.75s |
| `uv run --locked --no-sync mypy src tests` | Success: no issues found in 461 source files |
| `uv run --locked --no-sync ruff check .` & `ruff format --check .` | All checks passed; 1083 files already formatted |
| `cd web && corepack.cmd pnpm run format && pnpm run lint && pnpm run typecheck && pnpm run test` | Prettier / ESLint / vue-tsc 全通过；123 test files / 894 tests passed |

## Risks and conclusion / 风险与结论

- **结论**：全部验收项（A01–A05）通过，已消除删除离线成员（及批量清理含离线成员的分组/频道/聊天室）时因 ACP 冷启全量 `session/list` 导致的 10+ 秒卡顿。
- **运行态提示**：本次改动涉及后端与前端源码，需重启运行中的 Conflua 服务 / 重新构建前端桌面包后生效；未执行 `git commit` / `git push`，等待用户授权。
- **建议提交信息**：
  ```text
  fix(members): skip cold session lookup when removing offline members

  - Add close_session_on_removal fast path for ACP and Claude adapters so offline member removal skips subprocess spawns and disk scans
  - Short-circuit Codex close verification when thread remains loaded or unarchived
  - Default closeSession to unchecked for offline members in RoomDeleteDialog and defer bindings lookup until enabled
  ```
