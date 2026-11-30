# Verification / 验证：GUI 退出按活跃会话条件确认与关闭会话、聊天室删除可选关闭会话

最后修改时间: 2026-11-30 22:03:30

## Review status / 审查状态

Accepted

## Intent alignment / 意图对齐

- 对照已接受意图 [20261130-desktop-exit-and-room-delete-session-close.md](../intent/20261130-desktop-exit-and-room-delete-session-close.md) 与用户决策（频道 `seq: 3`、`seq: 5`、`seq: 25`）：
  - **GUI 退出**：无活跃会话（活跃聊天室活跃频道下 `available`/`busy` 绑定 + 存活托管 ACP worker 为空）时直接退出免确认；有活跃会话时弹出 `<DesktopExitDialog>`，默认勾选（`true`）且非必选「同时关闭所有活跃会话」；勾选时跳过离线通知并关闭活跃会话与回写离线状态，取消勾选时沿用离线通知；部分关闭失败或关闭挂起超时后均可通过「仍要退出」无条件退出。
  - **频道归档**：保留既有默认勾选关闭会话与部分失败恢复交互；后端修正 `POST /api/channel/{channel_id}/archive` 的事务依赖为独立短事务，避免 `409/503` 部分失败响应触发 `RequestTransactionMiddleware` 回滚归档状态。
  - **聊天室删除**：完整对齐频道归档交互，默认勾选（`true`）且非必选「同时关闭未绑定其他聊天室的会话」，短写事务外复用 `MemberService.close_unreferenced_sessions()` 保留跨室共享会话，部分失败返回 `room_delete_partial`（409/503）并在前端移除本地聊天室、切换路由及展示 `<SessionLookup>` 恢复明细；同步对齐 HTTP / Client / CLI / MCP / `SKILL.md`。
  - **非目标遵守**：零 SQLite Schema 改动，未改动分组/成员删除既有流程，未执行 `git commit`/`git push`。

## Plan alignment / 计划对齐

- 对照总计划 [20261130-desktop-exit-and-room-delete-session-close.md](../plan/20261130-desktop-exit-and-room-delete-session-close.md)（修订 1）：
  - 共享契约 1（`DELETE /api/room/{room_id}?close_session=...`、`room_delete_partial` 409/503）与共享契约 2（`window.__confluaRequestDesktopExit({activeSessionCount})`、`window.pywebview.api.{confirm_exit, force_exit, cancel_exit}`）在前后端均严格字段对齐。
  - 验证阶段根据 `T04-01` 实测发现及 `seq: 24/25` 分层审查意见，按 SpecFlow 验证修复流程完成 `T01-02`、`T02-02`、`T03-02` 修复与 `T04-02` 终验复跑，方案修订未发生目标/契约变更（保持修订 1）。

## Task deliveries and integration / 子任务交付与集成

| ID | 当前有效交付版本 / 位置 | 必要检查与审查证据 | 集成与基线核对 | 验收归属与结果 |
| --- | --- | --- | --- | --- |
| T01 | `DERD-20261130-T01-02`（20 文件指纹 `80bd405a...12c8`），基线 `45a2410` | `ruff`/`mypy` 全仓 0 问题，定向与真实中间件文件 SQLite 事务测试全绿；`independent_channel_service` 改由 `bootstrap` 统一装配 | 与 `T03` 共享契约 1 字段级对齐，架构复审 `accepted` | `A01` 通过 |
| T02 | `DERD-20261130-T02-02`（13 文件），基线 `45a2410` | `ruff`/`mypy` 0 问题，`pytest` 36 项桌面/应用单测（含 3 组并发挂起强退用例）与 ACP/Router 单测全绿 | 与 `T03` 共享契约 2 对齐，架构复审 `accepted` | `A02` 通过 |
| T03 | `DERD-20261130-T03-02`（`web/` 16 文件），基线 `45a2410` | `typecheck`/`lint`/`format` 通过，`vitest` 49 文件 / 358 项全绿（含超时强退、严格校验、提示去重单测） | 与 `T01`/`T02` 共享契约 1 & 2 对齐，架构复审 `accepted` | `A03` 通过 |
| T04 | `DERD-20261130-T04-02`（49 文件合并 SHA-256 `ed8ed507...39f3`），基线 `45a2410` | 全量前后端门禁全绿 + Windows 真实 EdgeChromium/PyWebView/Vue 实窗验证 | 覆盖全部 49 个产品与测试文件，架构复审 `accepted` | `A04` 通过 |

## Corrections and scope / 修复与范围

| 对齐依据 | 发现的偏差 | 实际修复 | 复验结果与证据 |
| --- | --- | --- | --- |
| `A02` / 共享契约 2（关闭挂起绝不卡死退出） | 首轮 `T04-01` 复现：`confirm_exit(True)` 挂起时 `force_exit()` 因 `_exit_in_progress` 抛 `RuntimeError`，且前端 `busy=true` 时无「仍要退出」按钮 | `T02-02`：`force_exit()` 改为无条件调用 `_finish_exit(destroy=True)`，`confirm_exit()` 并发感知 `_close_confirmed`；`T03-02`：拆分 `confirming`/`forcing`，超过 3000ms 开放可点击的「仍要退出」且忽略过期 `confirmExit` 结果 | `T04-02` 隔离并发复现 `force_exit()` 约 `0.16ms` 放行；Windows 真实 EdgeChromium 加载 `DesktopExitDialog.vue` 超时后点击「仍要退出」立即关闭窗口 |
| `A03` / 共享契约 2（桥接响应校验） | 首轮 `T04-01` 发现：`parseDesktopExitResult` 允许缺省 `failures` 且静默过滤非法条目，`cancel_exit` 返回值未校验 | `T03-02`：严格要求 `Array.isArray(record.failures)`、`every(isSessionCloseFailure)`、`partial` 非空，及 `cancel_exit` 非 `undefined` 返回值须 `status === "cancelled"` | `T04-02` 真实浏览器注入缺失/空数组/非法条目/未知状态/错误取消状态均被拒绝并走兜底提示 |
| `A03`（UI 文案清晰度） | 首轮 `T04-01` 发现：桌面桥接异常时 `exitFailed` 渲染两遍，聊天室部分失败时状态与 `alert` 语义重复 | `T03-02`：桌面退出仅在 `failures.length > 0` 时渲染 `partial` 状态、`error` 唯一承担失败提示；聊天室部分失败状态改为简短 `notice.roomDeleted` 配合带 `requestId` 的 `errors.room_delete_partial` `alert`，移除无用 `forms.roomDeletedPartial` | `T04-02` 真实 EdgeChromium DOM 中英文实测均无重复文案且保留请求 ID |
| 后端分层规范（`seq: 24/25`） | `interfaces/http/channels/dependencies.py` 直接构造 `GitWorktrees()` 与读取 `database.path` | `T01-02`：在 `HttpDependencies` 新增 `independent_channel_service` 工厂，由 `bootstrap/dependencies.py` 统一装配 | `T04-02` 核验接口层零基础设施引用，`test_dependencies.py` 与 4 项真实事务集成测试通过 |

- **最终 diff 范围**：基线 `45a2410` 之上共 49 个产品与测试文件（后端生产文件 21 个、Skill 文档 1 个、后端测试 11 个、前端生产文件 11 个、前端测试 5 个）及本功能 SpecFlow 过程文档（意图、总计划、T01–T04 任务文档与本文）。工作区另有一份后续独立需求的草稿意图 `docs/intent/20261130-unified-timeout-policy.md`（不属本次提交范围）。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `T01-02` 单测 + 4 项真实 `create_app` / `RequestTransactionMiddleware` / 文件 SQLite 集成测试 + `T04-02` 跨边界字段核对通过 |
| A02 | 通过 | `T02-02` 36 项单测 + ACP/Router 单测 + `T04-02` 并发挂起隔离探测与 Windows 真实 EdgeChromium 实窗验证通过 |
| A03 | 通过 | `T03-02` `typecheck`/`lint`/`format` + Vitest 49 文件 / 358 项测试 + `T04-02` 真实 DOM 中英文与桥接校验复验通过 |
| A04 | 通过 | `T04-02` 全量前后端门禁全绿、全部发现闭环；两处防御性兼容（`cancel_exit` 兼容 `undefined`、`closing` 允许有效 `failures` 不阻断关窗）经架构裁定接受 |

## Check results / 检查结果

| 命令 / 检查 | 实际结果 | 未运行原因 |
| --- | --- | --- |
| `uv run --locked --no-sync mypy src tests migrations` | 通过（328 source files, 0 issues） | 无 |
| `uv run --locked --no-sync ruff check .` | 通过（`All checks passed!`） | 无 |
| `uv run --locked --no-sync ruff format --check .` | 通过（634 files already formatted） | 无 |
| `uv run --locked --no-sync pytest` | 通过（847 passed） | 无 |
| `uv run --locked --no-sync pytest tests/integration` | 通过（19 passed） | 无 |
| `cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test` | 通过（49 test files / 358 tests passed） | 无 |
| `git diff --check` | 通过（exit code 0） | 无 |
| Windows 真实 EdgeChromium / PyWebView + Vue 实窗联合探测 | 通过（零活跃免确认、取消勾选仅通知、部分失败、挂起超时强退、中英文 DOM 去重均通过） | 无 |

## Risks and incomplete items / 风险与未完成项

- **剩余边界说明（非阻塞）**：本次实窗联合探测在 Windows EdgeChromium 环境完成，未在 macOS Cocoa 实机或在线真实 Codex/Antigravity 会话上做手工退出测试（Cocoa 异步销毁路径与运行时驱动关闭路径已由自动化单测覆盖）。
- **已裁定接受的兼容项**：前端 `desktopExit.ts` 保留对 `cancel_exit` 返回 `undefined` 的兼容，且 `closing` 响应携带有效 `failures` 时不阻断退出；Python 侧始终发送规范的 `{"status": "cancelled"}` 与 `{"status": "closing", "failures": []}`。

## Conclusion / 结论

- 本次需求 `A01`–`A04` 全部验收通过，全量前后端静态检查、单测、集成测试及 Windows 实窗联合验证均已通过，达到可交付提交状态。
