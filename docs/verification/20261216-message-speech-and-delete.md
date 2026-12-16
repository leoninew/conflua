# Verification / 验证：message-speech-and-delete

最后修改时间: 2026-12-16 16:20:00

## Review status / 审查状态

Draft

## Scope and integration / 范围与集成

- **意图与计划对齐**：对照 `docs/intent/20261216-message-speech-and-delete.md`（`Accepted`）与 `docs/plan/20261216-message-speech-and-delete.md`（`Accepted`，修订 `r1`），三项子任务严格按互斥写入范围交付，无范围偏差，无数据库迁移变更，未执行未授权的 `git commit`。
- **子任务交付与集成核对**（工作区 `D:/SourceCodes/mywork/conflua`，分支 `develop`，基线 `2ca823e`）：
  - `T01`（`A01-T01`，频道 `T1`=`0SHYQWY8401Y3`，`后端开发` `0SHYZ51AG01HW`）：已审查真实 diff（7 个生产文件、5 个单测文件）并验收通过；实现 `RoomChangeKind="message_deleted"`、单条消息与关联投递软删、`MessageService.delete_message` 与 `DELETE /api/channel/{channel_id}/message/{message_id}`（`204`）。
  - `T02`（`A01-T02`，频道 `T3`=`0SHYQXM3W03M5`，`后端开发` `0SHYZ51AG01HW`，前置 `T01` 已验收）：已审查真实 diff（`_client_messages.py`、`cmds/message.py`、`plugins/conflua/skills/conflua/SKILL.md` 及接口单测）并验收通过；实现 `ConfluaClient.message_delete`、`conflua message delete` CLI 与 MCP 不暴露 `message_delete` 契约断言。
  - `T03`（`A01-T03`，频道 `T2`=`0SHYQWYXC01NM`，`前端开发` `0SHYZ62B0007X`）：已审查真实 diff（`web/` 14 个源码文件、8 个测试文件）并验收通过；跨端核对 `deleteRoomMessage` 路径（`/channel/{channel_id}/message/{message_id}`）、`RoomEvent["kind"]` 的 `"message_deleted"` 与错误码映射（`message_not_found`、`channel_archived`）完全对齐 `T01` 锁定契约。
  - `T04`（频道 `T4`=`0SHYQY6TR01RN`，主责 `产品` `0SHYNJ4T8023P`）：已完成跨端审查、全量后端/前端门禁验证、本机插件刷新与 `git diff --check`。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `MessageTimeline.vue` 改为 `v-if="speech.isSupported()"` 显隐朗读按钮（支持 Web `speechSynthesis` 与 Android TTS，含归档只读频道），点击朗读、朗读中图标切为 `stop` 并高亮 `.is-active`/`.is-speaking`、再次点击打断停止、点击他条打断切换；`web/tests/domains/room/MessageTimeline.test.ts`（4 tests）与 `web/tests/services/speechPlayback.test.ts`（5 tests）通过。 |
| A02 | 通过 | `useRoomEventStream.ts` 保持仅在 `speech.autoReadEnabled.value === true` 且处于可见活跃聊天室时自动入队朗读新智能体消息；`zh-CN.ts` 与 `en.ts` 的 `settings.autoReadHint` 已去除与气泡朗读按钮绑定的旧文案，`web/tests/i18n.test.ts` 通过。 |
| A03 | 通过 | `DELETE /api/channel/{channel_id}/message/{message_id}` 在活跃频道支持删除人类与智能体消息并返回 `204`，软删消息及关联投递、`seq` 单调不复用、写入 `"message_deleted"` 增量事件（`resyncRequired=False`），重复删返回 `404 message_not_found`，归档只读频道返回 `409 channel_archived`，重放已删 `publication_id` 保持 `409 publication_cleared`；`test_message_service.py`、`test_message_delete_repository.py`、`test_message_delete_routes.py` 全部通过。 |
| A04 | 通过 | `MessageDetails.vue` 消息区块补齐 `.detail-section-header` + `...` 菜单与红色「删除」项（归档只读频道隐藏）；`useMessageDelete.ts` + `RoomDialogsHost.vue` 接入 `AppDialog` 二次确认弹窗（含 `#{seq}`、不撤回说明、默认焦点在取消、loading 与内联错误）；删除成功与 `"message_deleted"` 实时事件均原地移除消息并联动停止朗读、清除引用回复、关闭对应详情与刷新队列；`MessageDetails.test.ts`、`useMessageDelete.test.ts`、`useRoomEventStream.test.ts`、`roomEventUpdates.test.ts`、`rooms.test.ts` 全部通过。 |
| A05 | 通过 | `ConfluaClient.message_delete` 与 `conflua message delete [MESSAGE_ID] [--message-seq SEQ] --channel-id CH` 支持按 ID 或序号二选一删除并保持 `204` JSON 契约一致；`plugins/conflua/skills/conflua/SKILL.md` CLI 列已同步更新且已刷新本机插件；`test_message_delete_interfaces.py` 显式验证 `READ_TOOLS`/`WRITE_TOOLS`/`create_mcp_server().list_tools()` 均不包含 `message_delete`。 |
| A06 | 通过 | 全量后端 `mypy`/`ruff`/`pytest`、前端 `typecheck`/`lint`/`format`/`vitest`/`build`、插件同步及 `git diff --check` 全部通过，无新增告警。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests` | 通过（`Success: no issues found in 460 source files`） |
| `uv run --locked --no-sync ruff check .` | 通过（`All checks passed!`） |
| `uv run --locked --no-sync ruff format --check .` | 通过（`1077 files already formatted`） |
| `uv run --locked --no-sync pytest tests/unit scripts/test_agent.py` | 通过（`1252 passed in 58.58s`） |
| `web/`: `corepack.cmd pnpm run typecheck` | 通过（`vue-tsc --build` 无错误） |
| `web/`: `corepack.cmd pnpm run lint` | 通过（`eslint .` 零错误零警告） |
| `web/`: `corepack.cmd pnpm run format` | 通过（`All matched files use Prettier code style!`） |
| `web/`: `corepack.cmd pnpm run test` | 通过（`123 passed (123)`，`894 passed (894)`） |
| `web/`: `corepack.cmd pnpm run build` | 通过（`3236 modules transformed`，prod 构建成功） |
| `uv run --no-project python scripts/refresh_plugin.py` | 通过（已同步 claude/codex/grok/agy 本机插件） |
| `git diff --check` | 通过（无空白/行尾格式异常） |

## Risks and conclusion / 风险与结论

- **未运行项说明**：本次未在真机 Android WebView 与运行中桌面实例上手工点击联测（Web `speechSynthesis` 与 Android 原生壳桥接及 HTTP/SSE 链路均已由单元与路由级集成测试覆盖），建议在下次打包或本地启动应用时顺手抽检实际浏览器朗读打断与多端删除同步手感。
- **结论**：`A01`–`A06` 全部验收通过，满足交付标准；待用户终审验收并确认是否清理本次临时开发成员及授权 Git 提交。
- **建议提交信息**：`feat: support always-available message read-aloud and single-message deletion`
