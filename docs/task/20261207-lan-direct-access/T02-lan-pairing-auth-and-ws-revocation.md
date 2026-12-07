# Task / 子任务 T02：lan-pairing-auth-and-ws-revocation

最后修改时间: 2026-12-07 09:39:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261207-lan-direct-access.md`、`docs/plan/20261207-lan-direct-access.md`（T02，方案修订 `r1`）
- 交付与验收：落地 LAN Listener 入口 ASGI 安全网关、`/lan/*` 配对与领取路由、1-RTT Grant 鉴权与同源 `Origin` 校验、活动 WebSocket 登记与撤销即时断流（对应 `A02`、`A03`、`A04`）。
- 工作范围与直接依赖：
  - **直接前置**：`T01`（`LanAccessListener` 包装点与 `access_mode` 持久化已审查接受）。
  - **可写范围**：
    - `src/conflua/infrastructure/remote_access/lan_gate.py`（新增：ASGI 入口守卫、配对内存经纪、限流器、Cookie/Bearer 提取、Origin 校验与 `LanConnectionRegistry`）
    - `src/conflua/bootstrap/remote_access.py`（将 `LanAccessAsgiGate` 与撤销断流回调接入 `LanAccessListener` 与 `RemoteAccessService`）
    - 对应后端单测与并发/集成测试（`tests/unit/infrastructure/remote_access/test_lan_gate.py`、`tests/thread/test_lan_access_thread.py`）
  - **禁止修改**：`web/**`、`mobile/**`、`gate/**`、`src/conflua/interfaces/http/routes.py` 业务路由契约。
- 技术方案与检查：
  1. **Scope 注入与管理面硬隔离**：所有经 LAN Listener 进入的 HTTP/WS 请求强制写入 `scope["conflua_remote"] = True` 与 `scope["conflua_access_mode"] = "lan"`，并拒绝任何携带外部伪造 `X-Conflua-*` 管理头的请求；确保 `/local/*` 返回 `403`。
  2. **对齐 Gate 的 `/lan/*` 配对经纪**：
     - `GET /lan/access`：校验 `conflua_lan_grant` Cookie 或 `Authorization: Bearer`，返回 `authorized` / `unpaired` / `revoked` 及本机 `instanceId`。
     - `POST /lan/pairing`：按客户端 IP 限流，生成 6 位确认码、一次性高熵 `claim_secret`（仅通过 `HttpOnly; SameSite=Lax; Path=/lan/pairing` Cookie 或阶段 3 专用 `X-Conflua-Pairing-Claim` 绑定原发起者），注册到 `RemoteAccessService(access_mode="lan")`。
     - `GET /lan/pairing/{request_id}` 与 `POST /lan/pairing/{request_id}/claim`：核验 `claim_secret`，审批通过后一次性领取（明文 Token 仅内存限时保存，不落盘不入日志），向浏览器写入 `conflua_lan_grant` Cookie（不带 `Secure`）；若带 `X-Conflua-Claim-Format: token` + 原 claim 头则返回 `grantToken` 供阶段 3 使用。
  3. **`/api/*` 1-RTT 鉴权与 CSRF**：
     - 所有 LAN `/api/*` HTTP 与 WS 请求先验 Grant（`access_mode="lan"`），未带或已撤销分别返回 `401 grant_missing` / `401 grant_revoked`（WS 关闭码 `4401`）。
     - 对 Cookie 鉴权的非安全 HTTP 方法及所有 LAN WS 握手强制校验同源 `Origin`（需匹配请求 `Host`，否则 `403 origin_forbidden` / WS `4403`）。
  4. **活动 WS 实时撤销**：登记每个已鉴权 LAN WS 的 `grant_id` 与主动关闭句柄；当 `RemoteAccessService.revoke_grant(grant_id)` 被触发时立即下发 `4401 grant_revoked` 并关闭对应连接。
  5. 运行 `pytest`（含线程/并发测试）、`mypy`、`ruff`。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `r1`｜分配编号 `C-S1-T02-01`｜执行者：`后端开发（0SEZCBBCC01PR）`｜频道任务 `#6`｜授权依据：频道 `0SEYT29PW0113` `#9`
- 工作区、基线和前置版本：`D:\SourceCodes\mywork\conflua`，前置依赖 T01
- 回报位置与渠道：更新本文件「进展与交付」并在频道 `0SEYT29PW0113` 向 `@架构` 汇报
- 后端开发于 2026-12-07 接收频道消息 `#15` 分配的 `C-S1-T02-01`。已核对总计划、T01 接入点与 T03 配对契约。

## Progress and submission / 进展与交付

- `C-S1-T02-01` 已完成。交付版本为 `develop@16cedcc` 与已审查 T01/T03 基础上的工作区 diff。
- LAN Listener 使用 Selector 事件循环，通过 `LanAccessAsgiGate` 提供根路径跳转、只读静态资源和四个 LAN 配对端点。本机管理路径受入口守卫保护。转发给业务应用的 scope 带 LAN 标记，客户端提供的管理头与入站凭证在此处剥离。
- 浏览器通过临时 claim Cookie 绑定发起者，一次性领取 HttpOnly Grant Cookie。桌面代理可在创建时提供 32–256 个 URL 安全字符的高熵 claim，领取时凭该请求头及 `X-Conflua-Claim-Format: token` 得到 JSON 令牌。配对响应使用 `Cache-Control: no-store`。每个来源 IP 每分钟可创建 10 张票据，审批期限 120 秒，批准后的明文令牌在内存中最多保留 60 秒并受票据剩余期限约束。
- `/api/*` 对每个请求校验 LAN Grant。Cookie 写请求与所有业务 WebSocket 握手校验 Origin。`LanConnectionRegistry` 将握手授权校验和连接登记置于同一把锁内，持久化撤销后向该设备各活动连接所属事件循环发送关闭通知。
- `uv run ruff check`、`uv run ruff format --check`（844 个文件）、`uv run mypy src tests`（374 个文件）和 `git diff --check` 通过。`uv run pytest -q tests/unit tests/integration tests/thread` 全部 **861 passed**。
- 新增 `test_lan_gate.py` 和 `test_lan_access_thread.py`。真实 TCP 测试中，8 个并发领取者仅 1 个取得令牌。撤销目标设备后，事件流与终端流均收到 `4401 grant_revoked`，另一设备仍能收发。T04 承接跨设备浏览器、真实业务终端和目标网络防火墙验收。

### 2026-12-07 审查修订（频道 #25）

- LAN WebSocket 在凭证提取与连接登记前校验 Origin，使用 Cookie 的 HTTP 写请求在 Grant 验证前校验 Origin。携带有效 Cookie 且来源端口不同的 HTTP POST 和 WS 在回归测试中分别返回 `403` 与 `4403`，数据库的 `first_used_at`、`last_seen_at` 均为 `None`。同源对照请求随后正常更新时间戳。
- 同一 WebSocket 的发送与关闭共享异步锁，单条连接的撤销回调异常独立处理。票据查询与领取移入线程池，停用 LAN 时同步清理待审批及已批准未领取的票据。回归测试覆盖重开后旧票据返回 `410`，新票据可正常创建。
- `uv run ruff check`、`uv run ruff format --check`（845 个文件）、`uv run mypy src tests`（375 个文件）与 `git diff --check` 通过。`uv run pytest -q tests/unit tests/integration tests/thread` 共 **869 passed**。
