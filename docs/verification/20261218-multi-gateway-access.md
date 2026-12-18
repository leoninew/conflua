# Verification / 验证：multi-gateway-access

最后修改时间: 2026-12-18 15:00:00

## Review status / 审查状态

Accepted（Lead 独立审查真实 diff、全量前后端质量门禁与生产构建全部通过）

## Scope and integration / 范围与集成

- **意图与计划对齐结论**：完全对齐 [20261218-multi-gateway-access.md](../intent/20261218-multi-gateway-access.md) 与总计划 [20261218-multi-gateway-access.md](../plan/20261218-multi-gateway-access.md)（`rev-1`），严格落实已锁定决策 **D01**（复用本机唯一 `server_device_id` 与 `device_secret`，`device_identity.py` 零改动）、**D02**（思路 1 / 宽屏 1B 响应式卡片、静态行、最右 `...` 垂直对齐、窄屏/触屏收敛 `[Switch] [...]` 与点击二维码弹层）、**D03**（维持 `remote_device_grants.access_mode = "gate"`，无 SQLite schema 迁移）、**D04**（新增网关默认关闭、无数量硬上限、已启用网关禁删）。
- **边界核对**：工作区基于 `develop`（`4a6d80b7`），零改动 `gate/`、`mobile/`、`src/conflua/infrastructure/remote_access/device_identity.py`、`src/conflua/__init__.py`、`agent.json`、`plugins/`。
- **子任务有效交付与集成核对**：
  - `T01`（`后端开发` / `0SJJ7NRRM01GB`，分配 `A1`，频道任务 `T1`）：交付后端配置兼容迁移、多隧道池（`tunnel_pool.py`）、按 `gateway_id` 配对回包路由、本地 HTTP API 与桌面桥接及单测。Lead diff 审查发现并顺手加固 1 处边界：`src/conflua/application/remote_access/service.py` 在 `status_map` 非空且某启用网关尚未入表时回落为 `disconnected`，避免串用聚合 `fallback_status`。审查结论：`accepted`。
  - `T02`（`前端开发` / `0SJJ7Q83000Y6`，分配 `A2`，频道任务 `T2`）：交付前端桥接（`remoteAccessBridge.ts`）、思路 1 响应式网关卡片（`RemoteGatewaysCard.vue`）、多网关本机连接地址弹窗（`localConnectionAddresses.ts` / `LocalConnectionAddressDialog.vue`）、Vite 本地多网关 mock、双语文案与单测。Lead diff 审查发现并修复 1 处边界：`RemoteGatewaysCard.vue` 在二维码弹层因网关停用自动关闭时同步清空 `qrTargetId`，防止重新启用该网关时误弹出旧二维码弹层，并补充回归单测。审查结论：`accepted`。
  - `T03`（`Lead` 直接执行，分配 `A3`，频道任务 `T3`）：同步 6 篇中英文帮助文档（`multi-pc.md`、`networking-security.md`、`settings-updates.md` 及 `en/` 对应文档），覆盖多网关并发、宽窄屏扫码/复制入口及统一设备凭据安全边界。审查结论：`accepted`。
  - `T04`（`Lead`，分配 `A4`，频道任务 `T4`）：完成全量 diff 审查、全量后端与前端质量门禁、全量单测、前端生产构建与本验证报告。审查结论：`accepted`。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `tests/unit/infrastructure/remote_access/test_tunnel_pool.py` 验证双网关并发接入、复用同一 `server_device_id`/`device_secret`、单条网关启停/URL 变更/刷新重连/报错均不影响另一条在线网关、撤销授权广播至全部活跃隧道及优雅关闭；`tests/unit/infrastructure/remote_access/test_store.py` 与 `tests/unit/bootstrap/test_remote_access.py` 验证旧单网关配置无感迁移、多网关重启持久化及汇总字段向后兼容写回；`tests/unit/interfaces/http/test_local_remote_access.py` 验证 `PATCH /gateways/{id}` 严格布尔校验与已启用禁删 `409`。 |
| A02 | 通过 | `tests/unit/infrastructure/remote_access/test_tunnel_pool.py` 与 `tests/unit/application/remote_access/test_service.py` 验证经网关 A/B 发起的 `PAIR_REQUEST` 各自写入来源 `gateway_id`，`approve_pairing` / `reject_pairing` 严格回包至来源隧道不串发；停用网关 A 仅清理网关 A 待审批请求，不影响网关 B 及其在线/待审批状态，全部停用才清理全部 `gate` 模式请求。 |
| A03 | 通过 | `web/tests/domains/settings/RemoteGatewaysCard.test.ts`、`SettingsDeviceGroupCard.test.ts`、`RemoteSettingsQrHover.test.ts`、`LocalConnectionAddressDialog.test.ts`、`localConnectionAddresses.test.ts`、`remoteAccessBridge.test.ts` 与源码核对验证：卡片静态行结构、最右 `...` 与紧邻 `Switch` 锚点顺序、已启用行内 `[QR] [Copy]` 快捷入口（悬停预览/点击打开二维码弹层且停用后自动关闭不误重开，窄屏/触屏保持可达不隐藏）、网关 `...` 菜单精简为刷新/重命名/删除（已启用禁删）、连接管理 `...` 菜单「刷新」置顶、逐行独立报错以及「本机连接地址」弹窗多网关列表展示。 |
| A04 | 通过 | 后端全量 `ruff`、`mypy`、`pytest`（1396 项 + 2 项线程测试）与前端全量 `eslint --max-warnings=0`、`prettier --check`、`vue-tsc --build`、`vitest`（174 文件 1126 项，零 Vue/Vitest 警告）、`pnpm run build` 全部通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync ruff check src tests` | 通过（`All checks passed!`） |
| `uv run --locked --no-sync mypy src` | 通过（`Success: no issues found in 356 source files`） |
| `uv run --locked --no-sync pytest` | 通过（`1396 passed in 90.11s`） |
| `uv run --locked --no-sync pytest tests/thread/test_remote_access_thread.py` | 通过（`2 passed in 0.40s`） |
| `cd web && pnpm exec eslint . --max-warnings=0` | 通过（0 errors, 0 warnings） |
| `cd web && pnpm run format` | 通过（`All matched files use Prettier code style!`） |
| `cd web && pnpm run typecheck` | 通过（`vue-tsc --build` 退出码 0） |
| `cd web && pnpm exec vitest run --reporter=default --silent=false --no-color` | 通过（`174 passed (174)`、`1126 passed (1126)`，零 Vue / Vitest 警告） |
| `cd web && pnpm run build` | 通过（`vite build --mode prod` 构建成功，耗时 `51.06s`） |
| `git diff --check` | 通过（无空白字符或冲突标记问题） |

## Risks and conclusion / 风险与结论

- **验收结论**：`A01`–`A04` 全部通过，功能闭环、边界完整、零越界改动，满足合入与发布前质量门禁。
- **残余风险与后续建议**：
  - 本次验证通过 `test_tunnel_pool.py` 的双模拟 WebSocket Gate 完成协议级并发与故障隔离验证，未在真实公网环境中同时接入两台远端 Go Gate 实例及真机移动端做人工点验；建议在合入或发布前按需做一次真实双 Gate + 手机窄屏/触屏的目视冒烟确认。
  - 若未来需要按网关细分「授权管理」的来源标识或按网关局部撤销授权，可在后续迭代再引入 `remote_device_grants` 的 SQLite schema 迁移（本期已按 D03 显式保持零迁移）。
