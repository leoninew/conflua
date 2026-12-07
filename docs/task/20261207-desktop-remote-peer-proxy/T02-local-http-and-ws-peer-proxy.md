# Task / 子任务 T02：local-http-and-ws-peer-proxy

最后修改时间: 2026-12-07 12:39:05

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261207-desktop-remote-peer-proxy.md`、`docs/plan/20261207-desktop-remote-peer-proxy.md`（T02，方案修订 `r1`）
- 交付与验收：落地仅限本机回环访问的 `/local/remote-proxy/{target_id}/api/{path:path}` 流式 HTTP 与双向 WebSocket 代理、双模凭据/Origin 注入、防跳板守卫与撤销状态透传（对应 `A01`、`A02`、`A03`、`A04`）。
- 工作范围与直接依赖：
  - **直接前置**：`T01`（`remote_peer_targets` 存储与目标凭据查询服务已审查接受）。
  - **可写范围**：
    - `src/conflua/infrastructure/remote_access/peer_proxy.py`（新增：流式 HTTP 转发器与 `websockets` 双向转发泵）
    - `src/conflua/interfaces/http/local_remote_proxy.py`（新增：`/local/remote-proxy/{target_id}/api/{path:path}` HTTP 与 WS 路由）
    - `src/conflua/bootstrap/http.py`（挂载代理路由，且在事务/日志中间件边界避免对代理请求误开业务 DB 事务）
    - 对应后端单元测试与线程/并发测试（`tests/unit/interfaces/http/test_local_remote_proxy.py`、`tests/thread/test_peer_proxy_thread.py`）
  - **禁止修改**：`web/**`、`mobile/**`、`gate/**`、业务域 `src/conflua/interfaces/http/{rooms,channels,messages,tasks}/**`。
- 技术方案与检查：
  1. **防跳板与路径白名单守卫**：所有代理 HTTP/WS 路由必须拒绝 `scope.get("conflua_remote")` 为真或非 loopback 来源的请求（返 `403` / WS `4403`）；路径参数规范化后严禁 `..` 越权，仅允许上游 `/api/*` 路径。
  2. **HTTP 流式代理**：基于 `httpx.AsyncClient`（`follow_redirects=False`）流式转发请求体与响应体（覆盖 JSON、multipart 图片上传与图片字节流读取），剥离外部 `Cookie`/`Host`/`X-Conflua-*`，按目标模式注入 `Origin`、`Cookie`（Gate：`conflua_grant_<id>` + `X-Conflua-Instance`；LAN：`conflua_lan_grant`）。
  3. **WebSocket 双向代理**：基于 `websockets`（复用代理失败回退直连连接器）连接上游 `ws://`/`wss://`（Gate 附加 `?instance=<id>`），双向透传文本和二进制帧（覆盖 `event/stream` 与 `terminal/stream`），任一端关闭时优雅清理另一端并准确透传关闭码（`4401` 同步把本地目标状态标为 `revoked`）。
  4. **中间件边界**：在 `RequestTransactionMiddleware` 跳过 `/local/remote-proxy/`，避免为远端代理长连接占用本机业务数据库事务。
  5. 运行 `pytest`（含并发测试）、`mypy`、`ruff`。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `r1`｜分配编号 `C-S3-T02-01`｜执行者：`后端开发（0SEZCBBCC01PR）`｜频道任务 `#13`｜授权依据：频道 `0SEYT29PW0113` `#32` / `#35`
- 工作区、基线和前置版本：`D:\SourceCodes\mywork\conflua`，基线 `develop@0b95dc4` + 已审 T01
- 回报位置与渠道：更新本文件「进展与交付」并在频道 `0SEYT29PW0113` 向 `@架构` 汇报
- 2026-12-07 后端开发按频道 #59 接收 `C-S3-T02-01`，已核对 T01 交付接口并将任务 #13 设为 `in_progress`。

## Progress and submission / 进展与交付

- `C-S3-T02-01` 已在 `develop@0b95dc4` 加已审 T01 的工作区实现，提请独立审查。
- 桌面及服务端通过 `mount_remote_peers` 共用 HTTP 和 WS 路由、回环守卫与 T01 的事务及日志边界。代理按目标快照构造 `/api/` URL，Gate 查询只保留目标实例。HTTP 转发表示头、条件请求头和关联 ID，剥离上游 `Set-Cookie` 和 `Location`，保留重定向状态码。
- 图片上传与下载按块转发。首次读取前后的连接错误与超时在响应头发出前返回 `502` 或 `504`。响应已经开始时，中途断流会终止传输并关闭上游连接。代理最多缓存 16 KiB 的 `401` 错误正文用于判定撤销，并保留原始响应字节。
- 事件及终端 WS 双向传递文本和二进制消息。Gate 使用 WSS 并在代理连接失败时重试直连。HTTP 与 WS 都关闭自动重定向。上游 `4401` 及 HTTP 凭据错误使用 T01 的快照条件更新，重新配对得到的新凭据得以保留。
- 应用关闭时取消活跃转发任务、等待双向泵退出并关闭共享 HTTP 连接池。桌面、服务端和开发重载入口使用 `server.shutdown_grace_seconds`（默认 30 秒）限制 Uvicorn 在 lifespan 清理前等待活跃请求的时间。
- 两个指定测试文件共有 14 项用例，覆盖分块上传和下载、实际回环 WS 文本和二进制收发、握手重定向、模拟 Gate 路由与回退、撤销竞态、越界路径、远端 scope 拒绝，以及 8 条 HTTP 和 8 条 WS 混合连接的并发断开和停机清理。
- 五项指定检查通过。`uv run ruff check`、`uv run ruff format --check`（857 个文件）、`uv run mypy src tests`（387 个源文件）、`uv run pytest -q tests/unit tests/integration tests/thread`（928 passed）及限定范围的 `git diff --check`。真实双进程端到端验收归 T04。
