# Verification / 验证：lan-peer-ip-drift

最后修改时间: 2026-12-14 17:36:00

## Review status / 审查状态

Ready for Review

## Scope and integration / 范围与集成

- **意图与计划对齐结论**：实际改动严格对齐 `docs/intent/20261214-lan-peer-ip-drift.md` 与 `docs/plan/20261214-lan-peer-ip-drift.md`（`r1`），覆盖阶段 1 最小闭环与安全加固（`A01`–`A06`），未引入 mDNS / `.local`、未引入经 Gate 交换 LAN 候选地址、未修改 SQLite schema（`REMOTE_ACCESS_SCHEMA_VERSION` 保持 `2`）。
- **代码差异位置与统计（相对基线 `3f0b47c`）**：
  - 本功能共修改 **16 个代码/测试文件**（`1087 insertions(+), 86 deletions(-)`），前后端目录完全隔离，零越界：
    - 后端（`T01`，8 个文件）：`src/conflua/application/remote_access/peer_service.py`、`src/conflua/infrastructure/remote_access/{peer_client.py,peer_store.py,store.py}`、`tests/unit/application/remote_access/test_peer_service.py`、`tests/unit/infrastructure/remote_access/{test_peer_client.py,test_store.py}`、`tests/unit/interfaces/http/test_local_remote_peers.py`。
    - 前端（`T02`，8 个文件）：`web/src/i18n/{zh-CN.ts,en.ts}`、`web/src/domains/remote/{connectionsError.ts,DesktopPeerSwitcher.vue}`、`web/src/domains/settings/useLocalPeerDevices.ts`、`web/tests/domains/remote/connectionsError.test.ts`、`web/tests/domains/settings/useLocalPeerDevices.test.ts`、`web/tests/services/api.test.ts`。
  - **独立无关改动**：工作区预存文件 `web/src/domains/room/member-session.css`（前序表单字体对齐改动）全程未被触碰，提交时需与本功能分离处理。
- **子任务有效交付与审查结论**：
  - **T01（`A01-T01`，执行者 `后端` `0SHAVSRR801CK`）**：两轮审查后 **Accepted**。第一轮（`0SHAVM3JM03TK seq: 5`）发现 `peer_service.py` 存在两处安全与状态健壮性问题（新 IP 迁移向未验证地址发送旧 `grant_token`、未完成配对前覆写原记录）；`后端` 于 `seq: 6` 完成修复并补充回归单测，终审确认仅同地址重连复用旧 `grant_token`，新 IP 走 ECDSA 挑战认证无感迁移，失败则返回草稿并保持原记录完整。
  - **T02（`A01-T02`，执行者 `前端` `0SHAVT0ZW02A2`）**：首轮审查 **Accepted**。`describePeerSwitchError` 准确透传 `409 peer_device_changed`（含 `requestId`），`DesktopPeerSwitcher.vue` 与 `useLocalPeerDevices.ts` 接入一致，并同步更新 `web/tests/services/api.test.ts` 文案断言。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `src/conflua/infrastructure/remote_access/peer_client.py`（`probe_access`）与 `peer_service.py`（`prepare_target`）确保已保存 LAN 端点探测先匿名校验 `serverDeviceId` 再发 `Authorization: Bearer`，新 IP 迁移绝不发旧 token；由 `test_lan_probe_access_verifies_device_identity_before_sending_grant_token` 与 `test_lan_new_ip_never_sends_old_token_and_preserves_existing_until_claimed` 验证。 |
| A02 | 通过 | `peer_service.py`（`prepare_target`）与 `peer_store.py`（`upsert_peer`）对 LAN 先匿名探测获取实时 `serverDeviceId`，按 `(mode='lan', server_device_id)` 归并并原地迁移 `base_url`（保留 `target_id` 与自定义名称）；显式传入 `serverDeviceId` 不一致时仍返回 `409 peer_device_changed`。由 `test_upsert_peer_merges_lan_by_server_device_id_and_reclaims_stale_endpoints`、`test_lan_ip_drift_and_swap_merges_by_device_id_and_reclaims_gate_peers`、`test_http_lan_ip_drift_reprepares_without_409_deadlock_and_returns_409_on_stale_access` 验证。 |
| A03 | 通过 | `peer_store.py`（`reclaim_stale_lan_base_url`）仅在授权/配对入库成功后调用：自动清理含 Gate 等其他端点的旧设备失效 LAN 记录并清理内存态，纯 LAN 旧设备保留记录不删除；未完成配对或取消草稿时绝不破坏旧记录。由 `test_store.py`、`test_peer_service.py`、`test_local_remote_peers.py` 对应测试验证。 |
| A04 | 通过 | `peer_client.py`（`_server_device_id`）与 `peer_service.py`（`prepare_target`）触发 `peer_device_changed` 时均记录 `WARNING` 日志，包含 `target_id`、`base_url`、`expected_server_device_id`、`actual_server_device_id` 且断言不含任何 token。由 `test_peer_client.py` 与 `test_peer_service.py` `caplog` 断言验证。 |
| A05 | 通过 | `web/src/i18n/{zh-CN.ts,en.ts}` 更新 `errors.peer_device_changed` 提示；`connectionsError.ts` 新增 `describePeerSwitchError` 并接入 `DesktopPeerSwitcher.vue` 与 `useLocalPeerDevices.ts`。由 `web/tests/domains/remote/connectionsError.test.ts` 与 `web/tests/domains/settings/useLocalPeerDevices.test.ts` 验证点击失效 LAN 展示 `peer_device_changed` 且同设备 Gate 端点可正常切换。 |
| A06 | 通过 | 全量前后端格式化、Lint、类型检查、单元测试与前端生产构建均由主责独立复跑并 100% 通过，Gate 与既有非冲突 LAN 路径零回归。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `git diff --check` | 通过（无空白字符或冲突标记错误） |
| `uv run --locked --no-sync ruff format --check .` | 通过（`1028 files already formatted`） |
| `uv run --locked --no-sync ruff check .` | 通过（`All checks passed!`） |
| `uv run --locked --no-sync mypy src tests` | 通过（`Success: no issues found in 448 source files`） |
| `uv run --locked --no-sync pytest tests/unit/infrastructure/remote_access tests/unit/application/remote_access tests/unit/interfaces/http/test_local_remote_peers.py` | 通过（`143 passed in 5.62s`） |
| `uv run --locked --no-sync pytest tests/unit` | 通过（`1082 passed in 14.65s`） |
| `web`: `corepack.cmd pnpm format` | 通过（`All matched files use Prettier code style!`） |
| `web`: `corepack.cmd pnpm lint` | 通过（`eslint .` 0 错误） |
| `web`: `corepack.cmd pnpm typecheck` | 通过（`vue-tsc --build` 无错误） |
| `web`: `corepack.cmd pnpm test -- --reporter=default --silent=false --no-color` | 通过（`107 passed (107)` 文件，`799 passed (799)` 用例） |
| `web`: `corepack.cmd pnpm build` | 通过（`vite build --mode prod` 构建成功，耗时 `7.87s`） |

## Risks and conclusion / 风险与结论

- **既定权衡与残留说明**：
  1. 已授权 LAN 端点探活改为两步（先匿名核验 `serverDeviceId`，再发 Bearer token）会多 1 次局域网 RTT（通常 < 5ms），换取消除 IP 被接管时的 token 泄露风险。
  2. 纯 LAN 旧设备在 IP 被其他设备顶替后保留旧记录以防凭空消失，用户在用新 IP 重新添加前若点击旧记录会收到 `409 peer_device_changed` 并看到明确指引。
  3. 尚未执行 `git commit`；另外工作区目前部分文件已暂存（含独立改动 `web/src/domains/room/member-session.css`），待用户授权提交时建议将 `member-session.css` 与本特性分开提交。
- **验收结论**：`T01`、`T02` 均已验收通过，`A01`–`A06` 全部满足，可进入用户终审与提交阶段。
