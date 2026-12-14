# Plan / 计划：desktop-remote-peer-proxy

最后修改时间: 2026-12-07 11:15:30

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261207-desktop-remote-peer-proxy.md`（Accepted，关联三阶段全景第 3 阶段，前置阶段 `20261207-lan-direct-access` 已提交 `12b87e4`，阶段 2 已提交 `0b95dc4`）
- 验收编号：`A01`–`A05`
- 仓库基线：`develop@0b95dc4`

## Technical decisions / 技术设计与决策

1. **远端目标持久化（复用 `remote_access.db` `0600`）**：
   - 在 `SqliteRemoteAccessStore._init_schema()` 幂等新增表 `remote_peer_targets`：
     - 列：`target_id TEXT PRIMARY KEY`、`label TEXT NOT NULL`、`mode TEXT NOT NULL`（`"lan" | "gate"`）、`base_url TEXT NOT NULL`、`instance_id TEXT NOT NULL DEFAULT ''`、`grant_id TEXT`、`grant_token TEXT`、`status TEXT NOT NULL DEFAULT 'unpaired'`（`"unpaired" | "authorized" | "revoked"`）、`created_at TEXT NOT NULL`、`updated_at TEXT NOT NULL`、`last_used_at TEXT`。
   - 对外 DTO（`RemotePeerTargetView`）**严格剔除 `grant_token`**，仅暴露 `hasGrant: bool`、`status`、`mode`、`baseUrl`、`instanceId`、`label` 等安全字段；`grant_token` 仅在服务端内存/代理发包时使用，绝不入日志。
   - 地址校验复用严格规则：`mode == "gate"` 强制 `https://` Origin + 合法 `instanceId`；`mode == "lan"` 允许私网 IPv4（`10/8`、`172.16/12`、`192.168/16`）、私网/链路本地 IPv6、回环及 `.local` 的 `http://` 或 `https://`，拒绝公网明文 `http://`。

2. **统一双模配对客户端（`RemotePeerClient`）**：
   - 基于 `httpx.AsyncClient`（禁用 `follow_redirects`）：
     - **LAN 目标**：`POST {base_url}/lan/pairing`（自动生成本地高熵 `claim_secret` 通过 `X-Conflua-Pairing-Claim` 发送或保留响应 Cookie）→ 轮询 `GET {base_url}/lan/pairing/{request_id}` → 获批后 `POST {base_url}/lan/pairing/{request_id}/claim`（带 `X-Conflua-Claim-Format: token`），从 JSON 取回 `grantToken` 与 `grantId` 落库。
     - **Gate 目标**：使用会话级 `httpx.Cookies` 调用 `POST {base_url}/gate/pairing`（带 `X-Conflua-Instance`）→ 轮询 `GET {base_url}/gate/pairing/{request_id}` → 获批后 `POST {base_url}/gate/pairing/{request_id}/claim`，从响应 `Set-Cookie: conflua_grant_{instance_id}` 提取 `grantToken` 落库（零改动公网 Gate）。
   - 配对进行中的临时 `claim_secret` / Cookie Jar 仅驻留进程内存（带过期清理），不落盘。

3. **仅限本机回环的管理面与流式代理契约（供 T01 / T02 / T03 并行锁定）**：
   - 所有 `/local/remote-peers/*` 与 `/local/remote-proxy/*` 共用严格守卫：
     - `request.scope.get("conflua_remote")` 必须为 falsy（严禁来自 Gate 隧道或 LAN Listener 的跳板请求）；
     - `client_host in {"127.0.0.1", "::1", "localhost", "testclient"}`；
     - 非安全方法及 WS 握手校验 `Origin` 为本机回环（或无 Origin 的原生调用）。
   - **管理接口（`/local/remote-peers`）**：
     - `GET /local/remote-peers` → `{ targets: RemotePeerTargetView[] }`
     - `POST /local/remote-peers`（`{ label?, mode, baseUrl, instanceId? }`）→ `201 RemotePeerTargetView`
     - `PATCH /local/remote-peers/{target_id}`（`{ label }`）→ `200 RemotePeerTargetView`
     - `DELETE /local/remote-peers/{target_id}` → `204`（清除本地配置与 Token，不影响目标机上的历史审计）
     - `GET /local/remote-peers/{target_id}/access` → `{ state: "authorized" | "unpaired" | "revoked" | "offline", target: RemotePeerTargetView }`
     - `POST /local/remote-peers/{target_id}/pairing`（`{ deviceLabel? }`）→ `{ requestId, confirmCode, status, expiresAt, instanceId }`
     - `GET /local/remote-peers/{target_id}/pairing/{request_id}` → `{ requestId, confirmCode, status, expiresAt, instanceId }`
     - `POST /local/remote-peers/{target_id}/pairing/{request_id}/claim` → `{ status: "claimed", target: RemotePeerTargetView }`
   - **代理接口（`/local/remote-proxy/{target_id}/api/{path:path}`）**：
     - **HTTP 代理**：流式读取请求体与上游响应体（支持 multipart 上传图片与二进制图片读取），剥离入站 `Host` / `Cookie` / `X-Conflua-*`，注入上游所需的：
       - `Origin: <target.base_url>`
       - Gate 模式：`X-Conflua-Instance: <instance_id>` + `Cookie: conflua_grant_<instance_id>=<grant_token>`
       - LAN 模式：`Cookie: conflua_lan_grant=<grant_token>`（或 `Authorization: Bearer <grant_token>`）
       - 上游返回 `401` 且错误码为 `grant_revoked` / `grant_missing` 时，标记本地目标状态并原样透传 `401` 响应给前端。
     - **WebSocket 代理**：仅放行 `/api/...` WS 路径（`event/stream`、`terminal/stream`）；使用 `websockets`（复用隧道代理回退直连连接器）以对应 `ws://` / `wss://` 连接上游（Gate 模式附带 `?instance=<instance_id>`、注入 `Origin` 与 `Cookie`），双向转发文本与二进制帧，优雅透传关闭码（`4401` 同步更新目标为 `revoked`）。

4. **前端彻底解耦「宿主壳」与「目标实例」**：
   - 在 `web/src/services/remoteContext.ts` 拆分导出：
     - `isDesktopShell()`：判断当前是否运行在 `pywebview` 桌面壳内；
     - `isLocalTarget()`：桌面壳下未选中远端 peer、或普通本地浏览器直连本机时为 `true`；选中远端 peer 或处于 Gate/LAN 远程模式时为 `false`。
   - 桌面端目标上下文（`desktopPeerContext` 或统一收口于 `remoteContext.ts`）：
     - 维护 `activePeerId: string | undefined`（`undefined` 代表本机）；
     - 统一提供 `resolveTargetApiUrl(path)` 与 `resolveTargetWsUrl(path)`：当 `activePeerId` 存在时，将 `/api/...` 重写为 `/local/remote-proxy/${encodeURIComponent(activePeerId)}/api/...`（`apiClient`、图片 `resolveRemoteApiUrl`、`roomEvents.ts`、`memberTerminal.ts` 全部通过统一 helper 走代理，Markdown 原文始终保留 `/api/channel/.../image/...`）。
     - `desktopPathPicker.ts` 改为检查 `isDesktopShell() && isLocalTarget()`：操作远端 PC 时自动禁用本机目录/文件选择对话框，保留文本输入框填写远端路径。
     - `cacheKeys.ts` 命名空间：`activePeerId` 存在时使用 `conflua:p:${encodeURIComponent(activePeerId)}:`；切换本机/远端目标时触发 `resetInstanceStores()` 并清理旧实时流。
     - `RemoteAccessCard.vue` 与待审批通知继续直连本机原生桥（永远管理 PC-A 自己），不受当前切换到 PC-B 的影响；仅在桌面端侧栏/页脚提供「主机切换器（本机 + 远端 PC 列表 + 添加与配对弹窗）」。

## Implementation steps / 实施步骤

1. **T01（PC-A 目标存储、双模配对客户端与本地管理 API）**：扩展 `remote_access.db` 新增 `remote_peer_targets` 表、实现双模 `RemotePeerClient`（LAN + Gate）、落地仅限回环的 `/local/remote-peers/*` 路由与单元/模拟测试。
2. **T02（仅限回环流式 HTTP + 双向 WS 代理，依赖 T01）**：实现 `/local/remote-proxy/{target_id}/api/{path:path}` HTTP 流式转发与 WebSocket 双向泵、防跳板/防重定向/防越权路径守卫、撤销透传与高并发单测。
3. **T03（前端壳/目标解耦与桌面主机切换器，契约已锁定，可与 T02 并行）**：拆分 `isDesktopShell()` / `isLocalTarget()`、统一 API/WS/图片代理重写与 `cacheKeys` 隔离、实现主机切换器与添加/配对弹窗及 Vitest 单测。
4. **T04（独立验收，依赖 T01/T02/T03）**：审查全量 diff，跑全量后端/前端门禁，并在本机双进程（PC-A + PC-B，分别经 LAN 与 Mock/真实 Gate）完成端到端互联与安全边界复验，回填验证文档。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：`r1`，`D:\SourceCodes\mywork\conflua`（待前置阶段合流后更新实际基线），主责 `架构（0SEYTC8PC006C）`
- 阶段授权：频道 `0SEYT29PW0113` 用户 `#7`（确认方案 A、授权粒度并授权建档与拆任务；待前置阶段完成及用户授权后进入实施）。

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01 | `docs/task/20261207-desktop-remote-peer-proxy/T01-peer-store-pairing-client-and-local-api.md` | 阶段 1 `20261207-lan-direct-access` 合流完成 | `remote_peer_targets` 表、LAN+Gate 双模 `RemotePeerClient`、仅限回环 `/local/remote-peers/*`（A01, A02, A03） |
| T02 | `docs/task/20261207-desktop-remote-peer-proxy/T02-local-http-and-ws-peer-proxy.md` | T01（目标存储与凭据读取就绪） | `/local/remote-proxy/{target_id}/api/*` 流式 HTTP 与双向 WS 代理、防跳板守卫与撤销透传（A01, A02, A03, A04） |
| T03 | `docs/task/20261207-desktop-remote-peer-proxy/T03-web-desktop-target-switcher-and-isolation.md` | 阶段 1 `20261207-lan-direct-access` 合流完成（接口契约已在总计划锁定，可与 T01/T02 并行） | `isDesktopShell`/`isLocalTarget` 解耦、代理路径与缓存隔离、桌面主机切换器与配对弹窗（A01, A02, A03, A04） |
| T04 | `docs/task/20261207-desktop-remote-peer-proxy/T04-desktop-peer-e2e-verification.md` | T01, T02, T03 | 独立审查、全量门禁、双进程 PC-A ↔ PC-B（LAN + Gate）端到端验收记录（A01–A05） |

- 依赖图：`阶段 1 → T01 → T02 → T04`；`阶段 1 → T03 → T04`（T01 与 T03、T02 与 T03 文件严格互斥可并行）。
- 动态负责人与状态维护在 Conflua 频道 `0SEYT29PW0113` 任务板中。

## Checks and review / 检查与审查记录

- 后端检查：`uv run ruff check`、`uv run ruff format --check`、`uv run mypy src tests`、`uv run pytest tests/unit tests/integration tests/thread`。
- 前端检查：`web/` 下 `corepack.cmd pnpm run format`、`lint`、`typecheck`、`test`、`build`。
- 卫生检查：`git diff --check`。
