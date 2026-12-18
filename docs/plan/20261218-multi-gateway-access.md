# Plan / 计划：multi-gateway-access

最后修改时间: 2026-12-18 14:05:00

## Review status / 审查状态

Accepted（`rev-1`，2026-12-18 用户授权 Lead 按理解拍板并拉起 `antigravity + gemini-4-neon` 会话统筹实施与验收）

## Intent basis / 意图依据

- 意图文档：[20261218-multi-gateway-access.md](../intent/20261218-multi-gateway-access.md)（状态：`Accepted`）
- 覆盖验收标准：`A01`、`A02`、`A03`、`A04`
- 已锁定决策：
  - **D01**：所有网关统一复用本机同一套 `server_device_id` 与 `device_secret`，不做按网关拆分。
  - **D02（思路 1 / 宽屏 1B）**：网关卡片取消整行点击切换；`...` 贴最右边缘与下方卡片对齐、`Switch` 紧贴 `...` 左侧、逐行下方挂载报错；宽屏（`> 640px` 且精确指针）已启用行保留 `[QR] [复制] [Switch] [...]`，窄屏 / 触屏（`<= 640px` 或 `pointer: coarse`）行内收敛为 `[Switch] [...]`（2 槽），将「查看二维码（点按弹层展示大号二维码 + 复制地址）」与「复制地址」收入 `...`。
  - **D03**：授权记录首期维持 `remote_device_grants.access_mode = "gate"`（不做 SQLite schema 迁移）。
  - **D04**：通过「添加网关」新增的网关默认关闭（`enabled = False`），不设硬性同时启用数量上限。

## Technical decisions / 技术设计与决策

### 1. 零改动边界
- 公网 Go Gate（`gate/`）零协议改动、零重新部署；每个 Gate 服务端彼此独立，仅感知本机发起的一条出站 WebSocket 隧道。
- Android 原生壳与 PC 远端代理（`peer_proxy` / `peer_store`）保持现状，无需修改。
- 设备身份存储（`DeviceIdentityStore`）保持单一 `server_device_id` + `device_secret`（遵循 D01）。

### 2. 配置与向后兼容迁移契约（`T01`）
- `StoredRemoteGateway` / `RemoteGateway` 增加 `enabled: bool = False`（或在配置中持久化 `enabled_gateway_ids`，优先采用逐条目 `enabled` 布尔值，结构更直观且与 `gateways` 列表天然绑定）。
- 兼容读取旧配置：
  - 当已保存的 `gateways` 条目均未显式记录 `enabled` 且旧字段 `stored.enabled == True`、`stored.gate_url` 命中某条目时，将该条目映射为 `enabled = True`，其余为 `False`；
  - 持久化写回时继续同步维护汇总旧字段 `enabled = any(gw.enabled for gw in gateways)` 与 `gate_url = 首个启用网关的 url（无则 ""）`，确保降级/旧测试兼容。
- 「添加网关」默认 `enabled = False`（不自动连隧道），已启用网关仍禁止删除（`GatewayInUseError`）。

### 3. 多隧道管理池与配对回包路由（`T01`）
- 在 `RemoteAccessTunnelClient` 外封装 `RemoteAccessTunnelPool`（按 `gateway_id -> RemoteAccessTunnelClient` 管理）：
  - `apply_config(config)` 按已启用网关集合增量创建、更新或关闭隧道：
    - 新增启用且配置合法 → 启动新 `RemoteAccessTunnelClient`；
    - 取消启用或被移除 → 优雅关闭并回收对应隧道；
    - URL 变更 → 仅重建该网关对应隧道，不影响其他在线隧道；
    - 刷新/重连单个网关 → 仅重连目标 `gateway_id` 的隧道。
  - 提供 `status_by_gateway() -> dict[str, TunnelStatus]` 与汇总 `status() -> TunnelStatus`（任一 `connected` → `connected`，否则按 `connecting` > `auth_error` > `error` > `disconnected` > `disabled` 聚合）。
  - 提供 `send_pair_decision(gateway_id: str, result: PairingApprovalResult)` 按 `gateway_id` 定向回发。
- `PendingPairing` 增加 `gateway_id: str | None = None`（LAN 模式为 `None`，GATE 模式由来源隧道写入其 `gateway_id`）：
  - `approve_pairing` / `reject_pairing` 按 `pending.gateway_id` 定向调用 `tunnel_pool.send_pair_decision(gateway_id, result)`；
  - 关闭单条网关时仅清理 `mode == "gate"` 且 `gateway_id == target_id` 的待审批请求（避免误清其他在线网关进行中的配对）；
  - 当所有网关均停用时清理全部 `gate` 通道待审批请求与 challenge。

### 4. 快照与本地 API / 桌面桥接冻结契约（`T01` ↔ `T02` 边界）
- `RemoteAccessSnapshot.gateways[]` 每项扩展为：
  ```json
  {
    "id": "gw_...",
    "label": "Default Gate",
    "url": "https://conflua.preflite.cn",
    "enabled": true,
    "connectionStatus": "connected",
    "lastError": null,
    "connectedAt": "2026-12-18T12:00:00Z",
    "pairingUrl": "https://conflua.preflite.cn/remote/pair?device=dev-box-01"
  }
  ```
  - 仅当 `enabled == true` 且存在 `serverDeviceId` 时返回非空 `pairingUrl`，未启用网关 `connectionStatus = "disabled"`、`pairingUrl = null`。
  - 保留顶层 `config.enabled`、`config.gateUrl`、`config.pairingUrl`、`connectionStatus`、`lastError`、`connectedAt` 作为汇总兼容字段。
- 本地 HTTP 与 `DesktopWindowBridge` 动作扩展（冻结契约）：
  - `PATCH /local/remote-access/gateways/{gateway_id}` 请求体 `_UpdateGatewayBody` 支持 `{ label?: string, url?: string, enabled?: boolean }`（至少提供一个字段；传入 `enabled` 时独立启停该条网关，不改变其他网关启停状态）；对应 PyWebView 方法 `remote_access_update_gateway({ gatewayId, label?, url?, enabled? })`。
  - `POST /local/remote-access/gateways/{gateway_id}/select`（PyWebView `remote_access_select_gateway(gatewayId)`）语义升级为：**确保该网关 `enabled = True`（不关闭其他已启用网关）并强制重连该网关隧道**，同时供「刷新/重连」动作复用并保持旧接口向后兼容。
  - `POST /local/remote-access/enabled`（PyWebView `remote_access_set_enabled(enabled)`）保持向后兼容：`false` 时关闭全部已启用网关；`true` 时若已有启用网关则保留、否则启用 `gate_url` 对应网关（或首条网关）。
  - 前端 `remoteAccessBridge.ts`：`RemoteGatewayItem` 新增可选字段 `enabled?`、`connectionStatus?`、`lastError?`、`connectedAt?`、`pairingUrl?`（兼容旧测试 fixture，同时 `parseRemoteAccessSnapshot` 校验新字段存在时的合法性）；`UpdateRemoteGatewayInput` 增加 `enabled?: boolean`；新增便捷方法 `setGatewayEnabled(id: string, enabled: boolean)`（走 `updateGateway(id, { enabled })`），重连单网关复用 `selectGateway(id)`。

### 5. 前端「思路 1」响应式 UI 规范（`T02`）
- [RemoteGatewaysCard.vue](../../web/src/domains/settings/RemoteGatewaysCard.vue)：
  - **布局结构对齐 [RemoteLanAccessCard.vue](../../web/src/domains/settings/RemoteLanAccessCard.vue)**：每条 `<li>` 内部采用上行（左侧图标 + 名称/状态徽章/URL，右侧操作区）+ 下行（按需显示该网关独立 `field-error`）；取消整行点击切换（改为静态展示容器，防误触断网）。
  - **右侧锚点顺序**：`...` 固定贴卡片最右边缘（与下方「连接管理 / 授权管理」的 `...` 严格垂直对齐），`Switch` 紧贴 `...` 左侧。
  - **宽屏（`> 640px` 且精确指针）**：
    - 已启用行：`[QR hover] [复制] [Switch] [...]`（1B，已锁定）；
    - 未启用行：`[Switch] [...]`。
  - **窄屏 / 触屏（`<= 640px` 或 `pointer: coarse`）**：
    - 无论是否启用，行内严格收敛为 **`[Switch] [...]`**（仅 2 个大触控目标 `>= 36px`）；
    - `...` 菜单（触屏可适配 `AppSheet` 或复用轻量菜单）按已启用状态提供：「查看二维码」（点击弹 `AppDialog` / `AppSheet` 展示大号 `<QrCodeSvg>` + 一键「复制地址」，替代不可达 hover）、「复制地址」、「刷新（重连）」、「重命名」、「删除」（已启用时禁用）。
- [LocalConnectionAddressDialog.vue](../../web/src/domains/remote/LocalConnectionAddressDialog.vue) & [localConnectionAddresses.ts](../../web/src/domains/remote/localConnectionAddresses.ts)：
  - 将单一 `resolved.gate` 扩展为 `resolved.gateItems: LocalGateAddressItem[]`（展示所有已启用网关，空列表时展示禁用/未配置占位行），视觉与 `lanItems` 完全一致。

### 6. 回退与恢复
- 配置保持向下兼容写回（保留旧 `enabled`/`gate_url` 汇总字段），如遇异常回滚代码不破坏本地 `~/.conflua/preferences.json` 与 `~/.conflua/remote_access.db`。

## Implementation steps / 实施步骤

1. **Wave A（契约确认后前后端并行，零文件重叠）**：
   - `T01`：完成后端配置兼容迁移、多隧道池、按 `gateway_id` 配对路由、本地 HTTP API 与 `DesktopWindowBridge` 及后端全量单测。
   - `T02`：基于冻结快照与桥接契约完成前端 `remoteAccessBridge`、`RemoteGatewaysCard`（思路 1 响应式 UI + 点击查看二维码弹层）、`LocalConnectionAddressDialog`、Vite mock、双语文案与前端单测。
2. **Wave B（依赖 `T01`、`T02` 交付）**：
   - `T03`：同步中英文帮助文档（多网关并发、行内开关与扫码/复制、复用设备凭据说明）。
3. **Wave C（依赖 `T01`、`T02`、`T03` 交付）**：
   - `T04`：独立审查真实 diff、全量前后端门禁与构建、双网关并发与迁移实测，交付 `docs/verification/20261218-multi-gateway-access.md`。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：`rev-1`、`D:/SourceCodes/mywork/conflua`、Conflua 频道 `0SJJ7ERWR001M`（`1218 多网关支持`，主责协调者 `用户 (0SJJ7ERYG01F4)`）
- 阶段授权：2026-12-18 用户授权 Lead 按理解拍板 D02（1B）/D03/D04，拉起 `antigravity + gemini-4-neon (high)` 会话统筹实施与验收。

### 依赖图

```text
T01 (后端配置兼容、多隧道池与配对路由) ──┐
                                         ├──▶ T03 (中英文帮助文档同步) ──▶ T04 (集成审查与全量验证)
T02 (前端思路 1 网关卡片与地址弹窗 UI) ──┘                                   ▲
    (按冻结契约可与 T01 并行，联调验收依赖 T01) ─────────────────────────────┘
```

### 任务定义表

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01 | [T01-backend-multi-gateway-config-and-tunnel-pool.md](../task/20261218-multi-gateway-access/T01-backend-multi-gateway-config-and-tunnel-pool.md) | 无 | 后端多网关配置兼容、多隧道池、按网关配对回包路由、本地 API 与桌面桥接及后端单测（`A01`、`A02`、`A04`） |
| T02 | [T02-web-multi-gateway-settings-and-address-ui.md](../task/20261218-multi-gateway-access/T02-web-multi-gateway-settings-and-address-ui.md) | 无（按冻结契约可与 `T01` 并行；端到端联调需 `T01` 交付） | 前端桥接、思路 1/宽屏 1B 响应式网关卡片（含触屏二维码弹层）、多网关连接地址弹窗、双语文案与前端单测（`A03`、`A04`） |
| T03 | [T03-multi-gateway-help-docs-sync.md](../task/20261218-multi-gateway-access/T03-multi-gateway-help-docs-sync.md) | `T01`、`T02`（均 `accepted`） | 6 篇中英文帮助文档同步（多网关并发、UI 操作与凭据复用说明） |
| T04 | [T04-multi-gateway-integration-verification.md](../task/20261218-multi-gateway-access/T04-multi-gateway-integration-verification.md) | `T01`、`T02`、`T03`（均 `accepted`） | 独立 diff 审查、全量后端/前端门禁与构建、双网关并发/配对/迁移实测及验证文档（`A01`–`A04`） |

### 执行登记表

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | `后端开发` (`0SJJ7NRRM01GB`, `antigravity/gemini-4-neon/high`) | A1 | `4a6d80b7` (`develop`，频道任务 `T1` / `0SJJ7X92800M3`) | 已通过 Lead diff 审查（加固 1 处 `status_map` 回落）与全量后端门禁 |
| T02 | accepted | `前端开发` (`0SJJ7Q83000Y6`, `antigravity/gemini-4-neon/high`) | A2 | `4a6d80b7` (`develop`，频道任务 `T2` / `0SJJ7XE1G02BW`) | 已通过 Lead diff 审查（修复 `qrTargetId` 停用残留）与全量前端门禁 |
| T03 | accepted | `Lead / 用户` (`0SJJ7ERYG01F4`) | A3 | `4a6d80b7` (`develop`，频道任务 `T3` / `0SJJ7XGTW02E1`) | 6 篇中英文帮助文档已同步，`git diff --check` 通过 |
| T04 | accepted | `Lead / 用户` (`0SJJ7ERYG01F4`) | A4 | `4a6d80b7` (`develop`，频道任务 `T4` / `0SJJ7XKTM02TW`) | 全量门禁、构建与验证报告 [20261218-multi-gateway-access.md](../verification/20261218-multi-gateway-access.md) 已通过 |

- 集成顺序与责任：`T01` 独占后端 `src/conflua/`（除 `__init__.py`）与 `tests/`，`T02` 独占 `web/`，`T03` 独占 `help/content/`，三者零文件重叠；`T04` 汇总审查并执行全量联调与质量门禁。
- 分配历史：
  - `2026-12-18 13:02`：创建频道 `0SJJ7ERWR001M`（`1218 多网关支持`）并拉起 `后端开发`（`d089aea3-048e-4949-bca4-90f7ff280716`）与 `前端开发`（`915da142-1f25-49ee-a305-3fdd02600beb`），均为 `antigravity + gemini-4-neon (high)`；派发 `T01`/`A1` 与 `T02`/`A2`。
  - `2026-12-18 14:00`：Lead 完成 `T01`/`T02` 独立 diff 审查与定向门禁验收；直接完成 `T03`/`A3` 帮助文档同步并启动 `T04`/`A4` 全量验证。
  - `2026-12-18 14:05`：`T04` 全量后端/前端门禁与生产构建全部通过，生成验证报告并收口。

## Checks and review / 检查与审查记录

- **计划检查入口（已全部独立执行并通过）**：
  - 后端：`ruff check src tests` 通过、`mypy src` 通过（356 文件）、全量 `pytest` 通过（1396 passed）及 `tests/thread/test_remote_access_thread.py` 通过（2 passed）。
  - 前端：`eslint . --max-warnings=0` 通过、`prettier --check .` 通过、`vue-tsc --build` 通过、全量 `vitest` 通过（174 文件 1126 用例，零警告）、`pnpm run build` 构建成功。
- **验证报告**：[20261218-multi-gateway-access.md](../verification/20261218-multi-gateway-access.md)
- **当前状态**：`Accepted`，`T01`–`T04` 全部验收通过，等待用户审阅并确认是否提交及清理临时会话。
