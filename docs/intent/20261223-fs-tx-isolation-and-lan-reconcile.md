# Intent / 意图：fs-tx-isolation-and-lan-reconcile

最后修改时间: 2026-12-23 13:03:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **故障复盘（生产现场根因）**：
  1. **局域网/虚拟网卡 IP 漂移导致监听失联**：`LanAccessListener` 仅在应用启动及桌面端手动点「刷新」时调用 `reconcile_lan_listener()`。当主机长时间无人值守运行且 EasyTier / VPN 虚拟网卡（如 `utun0`）或 Wi-Fi DHCP 发生 IP 变更时，监听套接字继续永久绑定在已失效的旧 IP 上，导致跨网/局域网访问全部失联，被迫重启应用。
  2. **数据库事务内执行本地磁盘 Git 探测，引发连接池雪崩**：`application/persistence.py` 中的 `build_metadata()` 在持着数据库事务（`scope.read()` / `scope.write()`）时同步调用 `attach_repository_key()` → `GitRepositoryResolver.resolve()` 读取工作区 `.git/config`。在 macOS 锁屏态（如 `adhoc` 签名桌面应用重启后内核沙盒缓存变冷、首次打开受 TCC 保护的 `~/Documents` 目录触发 `sandboxd → tccd` 审批并永久挂起于 `__open`）或慢速网络挂载盘场景下，前端周期轮询 `/api/channel/{id}/metadata` 与 `/api/channel/{id}/snapshot` 会把全部工作线程挂死在 `__open`，并占死 SQLAlchemy `QueuePool` 的全部 15 条连接（`size=5 + overflow=10`），最终拖垮全站所有 API（含不访问工作区磁盘的接口），全部等待 30s 后报 `HTTP 500 (QueuePool limit reached)`。
  3. **`GitRepositoryResolver` 缺少磁盘系统调用超时隔离与并发去重**：虽然 `git` CLI 回退分支已配置 2s 超时，但 Python 直接文件探测（`is_dir`/`resolve`/`exists`/`read_text`）及缓存命中后的 `os.stat()` 校验均直接在请求工作线程同步执行，无超时、无 Singleflight 去重、无阻塞熔断冷却，导致重复轮询不断堆积阻塞线程，直至耗尽 AnyIO 线程池。
- **预期目标**：
  1. 彻底清除应用层在数据库读写事务内执行工作区磁盘 Git 探测的边界泄漏；
  2. 为 `GitRepositoryResolver` 建立严格的磁盘 I/O 超时隔离、并发去重（Singleflight）、饱和快失败与冷却自愈机制，确保单个或多个工作区目录阻塞时绝不拖死 HTTP 线程池、DB 连接池或进程退出；
  3. 为 `LanAccessListener` 增加后台网卡 IP 漂移自动巡检与热重载，实现虚拟网卡/DHCP 换 IP 后自动无缝重绑，避免被迫重启桌面应用。
- **核心约束**：
  - 保持现有 HTTP API 响应结构与 `repositoryKey: str | None` 契约不变，不引入数据库 Schema 变更或迁移；
  - 严禁尝试绕过 macOS TCC 或任何操作系统访问控制；当目录访问确实受限时，安全降级返回 `stale` 缓存值或 `None` 并记录清晰告警日志；
  - 后台隔离线程必须使用 `daemon=True` 且有严格并发上限，避免在进程关闭时因内核态不可中断 `__open` 阻塞退出。

## Scope / 范围

- **纳入本轮范围**：
  1. **DB 事务边界治理**：将 `build_metadata()` 还原为纯数据库读取（剥离 `repository_resolver` 参数），新增事务外元数据仓库标识补全辅助函数，并改造全仓全部 11 处 `build_metadata()` 调用点（覆盖 `rooms/queries.py`、`rooms/service.py`、`members/service.py`、`members/sessions.py`），确保离开 `scope.read()` / `scope.write()` 块后再解析 `repository_key`。
  2. **`GitRepositoryResolver` 韧性改造**：将冷探测与热缓存 `os.stat()` 校验统一隔离至受控 `daemon=True` 后台工作线程 + 严格超时等待，加入按标准化工作区路径去重的 Singleflight、并发上限快失败、超时熔断冷却与阻塞解除后自动自愈，以及降噪的结构化 `WARNING` 日志。
  3. **LAN 网卡漂移自动巡检与热重载**：新增轻量后台 `LanInterfaceWatcher`，在 `lan_enabled=True` 时定期检查活跃网卡 IP 变化并调用 `RemoteAccessService.reconcile_lan_listener()`，接入 `DesktopRemoteAccessRuntime` 启停生命周期，同步刷新桌面桥接网卡缓存。
  4. **单测、跨层韧性回归测试与全量门禁验证**：覆盖上述全部改动并运行 `make check` 与 `make test`。
- **明确不纳入本轮范围**：
  - 不拆改 `RequestTransactionMiddleware` 的请求级写事务架构（写接口在 `T01 + T02` 组合下已受有界超时保护，不会长时间占用 PostgreSQL 写锁）；
  - 不改造 macOS 应用代码签名 / 公证发布流水线（Developer ID 签名与本机「完全磁盘访问权限」配置作为独立运维事项处理）；
  - 不修改 `ws_transport.py` 可选 `python-socks` 代理回退逻辑及启动期 `plugin_sync` 超时策略。

## Acceptance criteria / 验收标准

- **A01（事务边界零磁盘探测）**：`build_metadata()` 不再接受或调用 `repository_resolver`；`RoomReader.metadata()`、`RoomReader.snapshot()`、`RoomService.clear_room()`、`MemberService` 及 `MemberSessionCoordinator` 全部在释放 `scope.read()` / `scope.write()` 之后再调用 `repository_resolver.resolve()`；单测直接断言在 `repository_resolver.resolve()` 执行期间当前 `scope` 会话已关闭/不在事务块内。
- **A02（慢/阻塞磁盘有界返回与线程隔离）**：当工作区目录的 `os.stat()`、`open()` 或 `git` 子进程永久阻塞（模拟 macOS TCC 卡死或慢挂载盘）时，`GitRepositoryResolver.resolve()` 在可配置超时（默认 `<= 0.5s`）内稳定返回（有旧正缓存则返回 stale 值，否则返回 `None`）；针对同一阻塞路径的并发/连续调用通过 Singleflight 去重且触发冷却熔断（`0ms` 快返），后台在途线程数严格受限于 `max_workers` 上限且全部为 `daemon=True`（不阻碍进程退出）。
- **A03（阻塞解除自愈与既有语义兼容）**：当此前阻塞的后台探测最终完成时，缓存自动刷新并解除冷却，后续调用返回真实 `repository_key` 无需重启；在正常快速磁盘下，`tracked_files` 的 `mtime/size` 变更检测、Linked Worktree 解析、负缓存 TTL 与既有全部单测 100% 保持通过。
- **A04（LAN/虚拟网卡 IP 漂移自动热重载）**：启用 LAN 访问后，当选定网卡（如 `utun0` 或 `en0`）的 IPv4 地址发生变化、短暂断开后恢复或先前绑定失败后恢复可用时，后台 `LanInterfaceWatcher` 自动调用 `reconcile_lan_listener()` 切换到新监听地址并触发 UI 状态通知；当网卡 IP 集合未变化时完全短路，不重启监听器、不断开既有连接；`close()` / `close_async()` 在毫秒级优雅停止巡检线程。
- **A05（跨层韧性回归与全量门禁全绿）**：新增 HTTP 跨层回归测试证明在模拟 `repository_resolver` 永久阻塞的条件下，并发调用 `GET /api/room`、`GET /api/channel/{id}/metadata`、`GET /api/channel/{id}/snapshot` 均在有界时间内返回 `HTTP 200` 且数据库连接池零耗尽；全仓 `make check`、`make test` 与 `git diff --check` 全部通过。

## Workload and decomposition / 工作量与拆分

- 本变更横跨 **应用层持久化边界**、**Git 基础设施层并发与超时控制**、**远程访问 LAN 监听运行时生命周期** 三个低耦合模块，各模块可写文件边界完全独立，拆分为 4 个清晰子任务：
  - `T01`：剥离 `build_metadata` 事务内磁盘 Git 探测（无前置依赖）
  - `T02`：`GitRepositoryResolver` 超时隔离、Singleflight 与阻塞熔断（无前置依赖，可与 `T01`/`T03` 并行）
  - `T03`：LAN/虚拟网卡 IP 漂移后台自动巡检与监听热重载（无前置依赖，可与 `T01`/`T02` 并行）
  - `T04`：跨层韧性回归测试、全量门禁与验证收口（依赖 `T01`、`T02`、`T03`）

## Questions and decisions / 未决问题与决定

- **D01（`GitRepositoryResolver` 后台隔离机制选择）**：决定采用有界 `daemon=True` 线程 + `threading.Event` / 结果槽（自管并发上限 `max_workers=4`），而不使用 `concurrent.futures.ThreadPoolExecutor`。原因：`ThreadPoolExecutor` 在 Python 退出时通过 `atexit` 强制 `join` 所有工作线程，若存在卡在 macOS 内核态 `__open` 的线程会导致应用退出挂死。
- **D02（默认超时与冷却参数）**：单次 FS 探测默认超时 `fs_timeout_seconds = 0.5`（上限不超过 `timeout_seconds`）、阻塞冷却默认 `blocked_cooldown_seconds = 30.0`、后台最大并发 `max_workers = 4`。理由：正常本地 SSD 读 `.git/config` 耗时 < 5ms，0.5s 对慢盘足够宽容；即使 5 个房间同时遭遇冷 TCC 阻塞，首轮总耗时也可控，且随后 30s 内 0ms 降级返回，绝不拖垮连接池和前端轮询。
- **D03（LAN 网卡巡检默认周期）**：默认巡检间隔 `15.0s`（可配置、可单测注入），仅在 `lan_enabled=True` 时执行；网卡集合无变化时直接短路，避免不必要的套接字重启与连接中断。
- **D04（`RequestTransactionMiddleware` 处置）**：本轮不拆改请求级写事务中间件，先通过 `T01` 彻底净化只读事务与 `scope.write()` 块边界，并由 `T02` 的有界超时兜底保护写请求在响应发送前的元数据补全不会长时间持有 PG 写锁。

## Risks and review / 风险与审查记录

- **剩余风险**：
  - 若单个工作区在进程整个生命周期内永久阻塞在内核态 `__open`（例如 macOS 一直锁屏不点 TCC），会长期占用 1 条 `daemon=True` 后台线程直到用户解锁授权或进程退出；通过 Singleflight 与 `max_workers=4` 上限，内存与线程影响被严格封顶且不阻碍进程退出。
  - macOS `adhoc` 签名桌面包在每次重新打包替换后，若未授予「完全磁盘访问权限」，首次解锁桌面访问 `~/Documents` 仍会由系统弹出常规 TCC 授权框；本方案保证即便处于锁屏无人值守状态，应用也不会再因此卡死或打爆数据库连接池。
- **来源与授权**：频道 `0SKTTH6F808VH` 消息 `seq: 124`（立项与拆分）、`seq: 126`（用户确认接受意图与计划并授权实施）。
