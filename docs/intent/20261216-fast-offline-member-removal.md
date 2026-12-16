# Intent / 意图：fast-offline-member-removal

最后修改时间: 2026-12-16 17:23:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景与问题**：在频道中删除已经处于 `offline` 状态的成员时，操作耗时极长。结合 2026-12-16 `conflua.log` 实测证据，删除已离线 Antigravity 成员 `测试2`（`0SHQWQRNM00NA`）的 `POST /api/channel/0SHQWAJKG02B9/member/0SHQWQRNM00NA/remove` 耗时 **17,487 ms**，其中数据库删除成员在 1 秒内已完成，几乎全部时间都消耗在同步关闭离线会话上。
- **根本原因**：
  1. 删除确认弹窗（`RoomDeleteDialog.vue`）打开时无论成员是否离线，默认勾选“同时关闭已绑定会话”（`closeSession = true`）。
  2. `AcpSessionAdapter.close_session()`（Antigravity / Grok）在本地已无托管 worker（`worker is None`）时，仍调用 `_find_summary(session_id, refresh=True)` 绕过缓存、冷启新 ACP 子进程执行无 `cwd` 过滤的全量 `session/list`，且在 `finally` 中清空缓存；`ClaudeSessionAdapter.close_session()` 在无 worker 时也会扫描磁盘 JSONL。对删成员/删分组/删频道/归档频道/删聊天室场景而言，本地无托管进程时实际没有任何进程可关，且 `_close_after_removal()` 对 `closed` 与 `session_not_found` 均按成功处理。
  3. Codex 的 `_handle_close_rejection()` 与 `_confirm_closed()` 在核验归档状态时未按已知状态短路，会执行多余的全量历史翻页扫描。
- **目标**：让删除已离线成员（以及批量清理包含离线成员的分组/频道/聊天室）不再为本地无运行进程的运行时冷启子进程查表，缩短至毫秒级完成，同时保留显式 `POST /api/session/{session_id}/close` 的存在性校验契约与 Codex 归档语义。

## Scope / 范围

- **本轮交付**：
  1. 后端：`MemberSessionService._close_after_removal()` 走面向删除清理的会话关闭入口 `close_session_on_removal()`（对不支持该扩展的驱动回退 `close_session()`）；`RuntimeRouter` 转发至对应适配器。
  2. ACP（Antigravity / Grok）与 Claude 适配器实现 `close_session_on_removal()`：存在托管 worker 时正常关闭，无 worker（已离线）时直接返回 `ClosedSession(status="closed")` 不冷启子进程或扫盘；`AcpSessionAdapter.close_session()` 仅在确实关闭了 worker 时失效 summary 缓存。
  3. Codex `sessions.py` 的 `_confirm_closed()` 与 `_handle_close_rejection()` 优化核验顺序与短路逻辑，避免不必要的全工作区历史翻页扫描。
  4. 前端：`RoomDeleteDialog` 对 `presence === "offline"` 的待删成员默认不勾选 `closeSession`（仍保留勾选框供用户按需手动勾选，如显式归档离线 Codex 会话）；在线/忙碌/未知成员以及房间/频道/分组保持原有默认勾选行为。
  5. 补齐前后端离线单元测试并完成完整检查与验证记录。
- **边界（不做）**：
  - 不改变 `POST /api/session/{session_id}/close` 对不存在会话返回 `session_not_found` 的显式接口契约。
  - 不改变 MCP/CLI `member_remove` 的默认参数签名（`close_session=True` 仍生效，只是后端对离线托管会话走快速路径）。
  - 不改动前端确认弹窗之外的其他页面交互或会话轮询策略。

## Acceptance criteria / 验收标准

- A01：删除已离线的 Antigravity / Grok / Claude 成员（即使 `close_session=True`，含 `member_remove` 与批量 `close_unreferenced_sessions`）时，不再冷启 ACP 子进程执行 `session/list` 或扫描 Claude 历史目录，直接返回 `status="closed"`；若成员存在活跃托管 worker，仍完整关闭该 worker。
- A02：显式调用 `AcpSessionAdapter.close_session(session_id)` 与 `ClaudeSessionAdapter.close_session(session_id)`（如 `POST /api/session/{id}/close`）保持原有契约（不存在会话抛 `session_not_found`，关闭后刷新/失效缓存行为不变）；而 `close_session_on_removal()` 在 `worker is None` 时不冷启子进程且保留既有 summary 缓存。
- A03：Codex 的 `_confirm_closed()` 在会话仍处于 loaded 状态时短路不扫归档历史；`_handle_close_rejection()` 在 `loaded`（非 `no rollout found`）或已命中 `unarchived` 时短路，减少无谓全量 `thread/list` 翻页，且既有 4 项关闭语义单测全部通过。
- A04：前端打开成员删除弹窗时，`presence === "offline"` 的成员默认 `closeSession = false`（确认按钮可直接点击且可手动勾选）；非离线成员以及聊天室/频道/分组默认行为保持不变。
- A05：后端 `pytest`、`ruff`、`mypy` 与前端 `vitest`、`typecheck`、`lint`、`format` 全部通过。

## Workload and decomposition / 工作量与拆分

- 总工作量小（约 0.5 小时，改动集中在会话关闭适配器、Codex 关闭核验及删除弹窗默认状态 6 个源码文件 + 对应单测），前后端边界清晰且无并发协作冲突，采用单一计划在当前会话直接实施并验证，不拆分子任务。

## Questions and decisions / 未决问题与决定

- D01：离线成员删除弹窗是否保留 `closeSession` 勾选框？决定保留但默认不勾选（`false`），避免对离线成员产生多余关闭请求，同时允许用户对离线 Codex 会话按需勾选归档。
- D02：是否改写 `AgentRuntimeAdapter.close_session()` 签名？决定不破坏现有单参数签名，通过可选方法 `close_session_on_removal(session_id)`（经 `RuntimeRouter` 与 `MemberSessionService` 回退兼容）实现，保证所有既有驱动与测试桩零破坏。

## Risks and review / 风险与审查记录

- **风险**：前端展示的 `presence === "offline"` 来自最近观测，极端情况下若成员刚在后台恢复而观测尚未刷新，默认不勾选 `closeSession` 只会移除成员而不关会话；用户可手动勾选或后续在会话列表关闭，无数据丢失风险。
- **授权来源**：Conflua 频道 `0SHQWAJKG02B9` 消息序号 `56`（用户授权 `$conflua:specflow 记录任务并实现`），关联频道任务 `T2`（`0SHZG381801ZB`）。
