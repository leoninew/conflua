# Task / 子任务 T01：peer-store-pairing-client-and-local-api

最后修改时间: 2026-12-07 12:21:15

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261207-desktop-remote-peer-proxy.md`、`docs/plan/20261207-desktop-remote-peer-proxy.md`（T01，方案修订 `r1`）
- 交付与验收：落地 `remote_peer_targets` 持久化存储、面向 LAN 与 Gate 的双模配对客户端 `RemotePeerClient`，以及仅限本机回环访问的 `/local/remote-peers/*` 管理接口（对应 `A01`、`A02`、`A03`）。
- 工作范围与直接依赖：
  - **直接前置**：阶段 1 `20261207-lan-direct-access` 已合流验收。
  - **可写范围**：
    - `src/conflua/application/dto/remote_peers.py`（新增）
    - `src/conflua/application/remote_access/peer_service.py`（新增）
    - `src/conflua/infrastructure/remote_access/store.py`（幂等新增 `remote_peer_targets` 表与 CRUD）
    - `src/conflua/infrastructure/remote_access/peer_client.py`（新增：`httpx` 双模配对与状态探测客户端）
    - `src/conflua/interfaces/http/local_remote_peers.py`（新增：仅限回环 `/local/remote-peers/*` 路由）
    - `src/conflua/bootstrap/http.py`、`src/conflua/bootstrap/remote_access.py`（装配 peer 服务与路由）
    - 对应后端单元测试（`tests/unit/application/remote_access/test_peer_service.py`、`tests/unit/infrastructure/remote_access/test_peer_client.py`、`tests/unit/interfaces/http/test_local_remote_peers.py`）
  - **禁止修改**：`web/**`、`mobile/**`、`gate/**`、`src/conflua/interfaces/http/local_remote_proxy.py`（留给 T02）。
- 技术方案与检查：
  1. 在 `remote_access.db`（`0600`）幂等创建 `remote_peer_targets` 表；所有返回给前端的序列化模型严格排除 `grant_token`，并确保日志不打印明文 Token。
  2. 严格校验目标地址：`mode="gate"` 仅允许 `https://` Origin + 合法 `instanceId`；`mode="lan"` 仅允许私网/回环/`.local` 地址，禁止公网明文 HTTP；禁用 HTTP 自动重定向。
  3. `RemotePeerClient` 实现统一 `check_access`、`create_pairing`、`get_pairing_status`、`claim_pairing`：
     - LAN 走 `/lan/access`、`/lan/pairing*`（`X-Conflua-Claim-Format: token`）；
     - Gate 走 `/gate/access`、`/gate/pairing*`（内存 Cookie Jar 持原发起者 Cookie，领取时从 `Set-Cookie: conflua_grant_<instance_id>` 提取 `grantToken`）。
  4. `/local/remote-peers/*` 强制复用本机回环守卫（`not scope.get("conflua_remote")` + `client_host in _LOOPBACK_HOSTS` + 写请求 loopback `Origin` 校验）。
  5. 运行 `pytest`、`mypy`、`ruff`。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `r1`｜分配编号 `C-S3-T01-01`｜执行者：`后端开发（0SEZCBBCC01PR）`｜频道任务 `#9`｜授权依据：频道 `0SEYT29PW0113` `#32` / `#35`
- 工作区、基线和前置版本：`D:\SourceCodes\mywork\conflua`，基线 `develop@0b95dc4`
- 回报位置与渠道：更新本文件「进展与交付」并在频道 `0SEYT29PW0113` 向 `@架构` 汇报
- 2026-12-07 后端开发按频道 #47 接收 C-S3-T01-01，核对基线 `develop@0b95dc4`，任务 #9 已进入 `in_progress`。

## Progress and submission / 进展与交付

- 2026-12-07 按频道 #55 接续完成 `C-S3-T01-01`，交付版本为 `develop@0b95dc4` 上的工作区变更，待独立审查。
- `remote_peer_targets` 支持重复初始化和重启后读取。POSIX 上在 SQLite 打开前创建或收紧数据库至 `0600`。管理响应通过 `RemotePeerTargetView` 序列化，管理接口日志仅记录请求元数据。
- LAN 使用 32 字节随机 claim secret，获批后以 token 格式领证。Gate 为每张票据保留独立 Cookie Jar，从领取响应读取对应实例的 grant Cookie。客户端限制内存票据的数量和有效期，关闭自动跟随重定向。
- 桌面 `LocalApiServer` 和 `conflua-server` 均挂载八个管理端点。管理和代理路径共用回环、远端 scope 和写请求 / WS Origin 守卫，并跳过本机业务数据库请求事务。
- T02 可从 `app.state.remote_peers` 获取 `RemotePeerService`，在线程池调用 `get_target(target_id)` 读取凭据快照，收到撤销信号后调用 `mark_revoked(snapshot)`。若配对已更新，撤销返回 `409 peer_credentials_changed`，保留新凭据。
- 测试覆盖真实 LAN 审批、领证和撤销，模拟 Gate 票据隔离，桌面回环监听和服务端隐藏配置，以及八个端点的响应、拒绝路径和日志脱敏。双进程端到端验收归 T04。
- `uv run ruff check`、`uv run ruff format --check`（853 个文件）、`uv run mypy src tests`（383 个源文件）和限定范围的 `git diff --check` 通过。`uv run pytest -q tests/unit tests/integration tests/thread` 完整通过（914 passed）。
