# Plan / 计划：lan-direct-access

最后修改时间: 2026-12-07 09:22:30

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261207-lan-direct-access.md`（Accepted，关联三阶段全景第 1 阶段）
- 验收编号：`A01`–`A05`
- 仓库基线：`develop@16cedcc`（`v0.128.3`）

## Technical decisions / 技术设计与决策

1. **独立可热启停的 LAN Listener（双入口物理隔离）**：
   - 保持现有桌面端 `LocalApiServer`（`127.0.0.1:<local_port>`）与 `runtime.json` 完全不变。
   - 新增 `LanAccessListener`（`src/conflua/infrastructure/remote_access/lan_listener.py`）：在独立后台线程或共享 asyncio 事件循环上启停一个 `uvicorn.Server`（绑定 `0.0.0.0:<lan_port>`），将同一个 FastAPI `app` 包装在 `LanAccessAsgiGate` 之后。
   - `LanAccessAsgiGate` 为所有经 LAN Listener 进入的请求注入：
     - `scope["conflua_remote"] = True`
     - `scope["conflua_access_mode"] = "lan"`
   - 由此自动复用现有守卫：`/local/remote-access/*` 拒绝 `conflua_remote=True` 返回 `403`；`/api/app` 自动返回 `remote_access_visible=False`；本机回环流量不经过 `LanAccessAsgiGate`，保持零开销免鉴权直通。
   - 根路径 `/` 在 `static_files.py` 或 `routes` 补齐重定向至 `/static/`（对本机与 LAN 均生效，保持 `/api/*` 与 `/static/*` 路径零回归）。

2. **统一存储与 `access_mode` 隔离（复用 `remote_access.db` + `preferences.json`）**：
   - `StoredRemoteAccessPreferences` 与 `RemoteInstanceConfig` 扩展字段：`lan_enabled: bool = False`、`lan_port: int = 9082`（允许 `1024..65535`）、`lan_host: str = ""`（用户可选首选展示 IP，留空自动挑选最佳私网 IPv4）。
   - `remote_device_grants` 表增加 `access_mode TEXT NOT NULL DEFAULT 'gate'`（幂等 `PRAGMA table_info` 检测 + `ALTER TABLE` 迁移），`DeviceGrant` 与 `PendingPairing` 均携带 `access_mode: Literal["gate", "lan"]`。
   - `verify_grant_token(instance_id, grant_token, *, access_mode)` 严格校验 `grant.access_mode == access_mode`：Gate 令牌不可用于 LAN，LAN 令牌不可用于 Gate；且 LAN 访问仅要求 `config.lan_enabled == True`（即使未配置公网 `gate_url` 也能独立使用，并自动确保本机已生成稳定 `instance_id`）。

3. **对齐 Gate 语义的 LAN 配对与鉴权契约（供 T02 与 T03 并行开发锁定）**：
   - 仅当 `scope.get("conflua_access_mode") == "lan"` 时响应 `/lan/*` 路由（本机 `127.0.0.1` 访问返回 `404`，防止误判为 LAN 模式）：
     - `GET /lan/access` → `200 { "mode": "lan", "state": "authorized" | "unpaired" | "revoked", "instanceId": "<id>", "label": "<hostname>" }`
     - `POST /lan/pairing`（body: `{ "deviceLabel"?: string }`）→ `201 { "requestId", "instanceId", "confirmCode", "status": "pending", "expiresAt" }`，同时下发绑定发起浏览器的 `HttpOnly; SameSite=Lax; Path=/lan/pairing` 临时 claim 凭证 Cookie（防旁观者抢领），并限流（同源 IP 滑动窗口）与注册到 `RemoteAccessService`。
     - `GET /lan/pairing/{request_id}` → `200 { "requestId", "instanceId", "confirmCode", "status": "pending" | "approved" | "rejected" | "expired", "expiresAt" }`（要求携带原发起 claim Cookie 或阶段 3 专用 `X-Conflua-Pairing-Claim` 头）。
     - `POST /lan/pairing/{request_id}/claim` → 仅原发起者可一次性领取，返回 `200 { "status": "claimed", "instanceId", "grantId" }`（若客户端请求头声明 `X-Conflua-Claim-Format: token` 且带原 claim 头，则额外返回 `grantToken` 供阶段 3 PC-A 代理持久化；浏览器默认仅通过 `Set-Cookie: conflua_lan_grant=<token>; HttpOnly; SameSite=Lax; Path=/; Max-Age=31536000` 写入，明文不进响应体）。
   - **LAN 鉴权与 CSRF**：
     - LAN Listener 收到的 `/api/*`（HTTP + WS）提取顺序：`Cookie: conflua_lan_grant` → `Authorization: Bearer <token>`（为阶段 3 PC 代理预留）。
     - 缺失返回 HTTP `401 {"code": "grant_missing", ...}` / WS close `4401`（reason `grant_missing`）；无效或已撤销返回 `401 {"code": "grant_revoked", ...}` / WS close `4401`（reason `grant_revoked`）。
     - 对使用 Cookie 鉴权的 LAN 写请求（非 `GET/HEAD/OPTIONS`）及所有 LAN WebSocket 握手，强制校验 `Origin` 头（须与当前 `Host` 同源，否则返回 `403 origin_forbidden` / WS close `4403`）。
   - **实时撤销断流**：
     - `LanConnectionRegistry` 按 `grant_id` 跟踪 LAN Listener 入口上所有活动 WebSocket（含 `event/stream` 与 `terminal`）；`RemoteAccessService.revoke_grant()` 调用注册的回调，同步踢断 Gate 隧道流与 LAN 活动连接。

4. **Bridge Snapshot 扩展契约（供 T01 与 T03 并行开发锁定）**：
   - `remote_access_get_state` / `/local/remote-access/state` 在原有字段上向后兼容地扩展：
     - `lan`: `{ enabled, port, status: "disabled" | "listening" | "error", lastError: string | null, selectedHost: string | null, addresses: Array<{ host: string, label: string, url: string, preferred: boolean }>, pairingUrl: string | null }`
     - `pendingPairings[].accessMode`: `"gate" | "lan"`
     - `grants[].accessMode`: `"gate" | "lan"`
   - 新增控制动作（同时暴露于 `DesktopWindowBridge` 与仅限 loopback 的 `/local/remote-access/lan/*`）：
     - `remote_access_save_lan_config({ enabled, port, host? })` / `PUT /local/remote-access/lan/config`
     - `remote_access_set_lan_enabled(enabled)` / `POST /local/remote-access/lan/enabled`

5. **前端接入上下文解耦**：
   - 在 `web/src/services/remoteContext.ts` 区分 `accessMode: "local" | "gate" | "lan"`：
     - `ensureRemoteModeDetected()` 在 `isDesktopNative()` 为 `false` 时，若非明确 Gate 入口，先后探测 `/gate/access` 与 `/lan/access`（或先并发探测 `/lan/access` 轻量命中）；命中 `/lan/access` 时进入 `accessMode = "lan"`（单实例模式，不强制 URL 附带 `?instance=`，Axios 不强依赖 `X-Conflua-Instance`，`cacheKeys.ts` 保持当前 origin 命名空间）。
     - 复用 `PairingView.vue`、`verifyRemoteAccess()` 与 `onRemoteRevoked()`（收到 `401 grant_revoked/grant_missing` 或 WS `4401` 停流停轮询退回 `/remote/pair`）。
     - 在设置页 `RemoteAccessCard.vue` 中将「局域网访问」与「公网网关」分区块展示，共享待审批与已授权设备表并显示 `LAN` / `Gate` 标签。

## Implementation steps / 实施步骤

1. **T01（被控端存储、服务与独立 LAN Listener）**：扩展偏好配置、`remote_access.db` `access_mode` 迁移、局域网 IP 枚举、独立可热启停 `LanAccessListener`、根路径 `/` 重定向与本机 Bridge/HTTP 控制路由，并补齐单元测试。
2. **T02（LAN 配对、鉴权与 WS 实时踢断，依赖 T01）**：实现 `LanAccessAsgiGate`、`/lan/*` 配对路由、限流与一次性领取 Cookie、1-RTT Grant 校验与同源 `Origin` 校验、`LanConnectionRegistry` 撤销即时断流，并补齐单元测试与并发安全测试。
3. **T03（前端 LAN 直连壳与设置页 UI，契约已锁定，可与 T02 并行）**：扩展 `remoteContext.ts` / `pairingApi.ts` / `remoteNavigation.ts` / `PairingView.vue` 支持 `lan` 模式、补齐非安全上下文剪贴板降级、升级 `remoteAccessBridge.ts` 与 `RemoteAccessCard.vue` 及双语 i18n 和 Vitest 单测。
4. **T04（独立验收，依赖 T01/T02/T03）**：审查全量 diff，实跑后端/前端全套质量门禁与真实本地双端口（`127.0.0.1` + LAN 端口）配对、鉴权、Origin 拦截、即时撤销断流端到端复验，回填 `docs/verification/20261207-lan-direct-access.md`。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：`r1`，`D:\SourceCodes\mywork\conflua`（基线 `develop@16cedcc`），主责 `架构（0SEYTC8PC006C）`
- 阶段授权：频道 `0SEYT29PW0113` 用户 `#7`（建档拆任务）、`#9`（授权 Lead 推进阶段 1 完成，主力开发与测试使用 `codex` + `group/gpt-6.1` `xhigh`；不擅自 `git commit`/`push`）。

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01 | `docs/task/20261207-lan-direct-access/T01-lan-store-service-and-listener.md` | 无（基线 `develop@16cedcc`） | `access_mode` 持久化、LAN 配置、IP 枚举、热启停 `LanAccessListener`、`/` 重定向与本机控制面（A01, A02, A05） |
| T02 | `docs/task/20261207-lan-direct-access/T02-lan-pairing-auth-and-ws-revocation.md` | T01（`LanAccessListener` 与 `access_mode` 存储就绪） | `/lan/*` 配对路由、`LanAccessAsgiGate` 1-RTT 鉴权与 Origin 校验、活动 WS 踢断（A02, A03, A04） |
| T03 | `docs/task/20261207-lan-direct-access/T03-web-lan-client-and-settings-ui.md` | 无（接口契约已在总计划锁定，与 T01/T02 文件严格互斥，可并行） | Web `lan` 模式配对/撤销壳、剪贴板降级、设置页 LAN 开关/IP/二维码与来源标签（A02, A03, A05） |
| T04 | `docs/task/20261207-lan-direct-access/T04-lan-e2e-verification.md` | T01, T02, T03 | 独立 diff 审查、全量检查门禁、局域网直连端到端验收记录（A01–A05） |

- 依赖图：`T01 → T02 → T04`；`T03 → T04`（T01 与 T03 可并行，T02 依赖 T01，T04 汇总验收）。
- 动态负责人与状态维护在 Conflua 频道 `0SEYT29PW0113` 任务板中。

## Checks and review / 检查与审查记录

- 后端检查：`uv run ruff check`、`uv run ruff format --check`、`uv run mypy src tests`、`uv run pytest tests/unit tests/integration`（及新增 `tests/thread` 并发测试）。
- 前端检查：`web/` 下 `corepack.cmd pnpm run format`、`lint`、`typecheck`、`test`、`build`。
- 卫生检查：`git diff --check`。
