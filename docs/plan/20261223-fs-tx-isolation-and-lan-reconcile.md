# Plan / 计划：fs-tx-isolation-and-lan-reconcile

最后修改时间: 2026-12-23 13:04:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：[20261223-fs-tx-isolation-and-lan-reconcile.md](../intent/20261223-fs-tx-isolation-and-lan-reconcile.md)（`Accepted`）
- 覆盖验收标准：`A01`、`A02`、`A03`、`A04`、`A05`

## Technical decisions / 技术设计与决策

1. **剥离 `build_metadata` 事务内磁盘 Git 探测（`T01`，对应 `A01`）**：
   - **现状调查**：全仓 `application/` 层中 `channels/service.py` 与 `capabilities/service.py` 均已将外部 Git/驱动调用放在 `scope.read()` / `scope.write()` 之外；唯有 `application/persistence.py:191-199` 的 `build_metadata()` 在事务内同步调用 `attach_repository_key(state.room, repository_resolver)`，并被 11 处读写路径在 `with self.scope.read()` / `with self.scope.write()` 内直接调用。
   - **方案选择**：
     - `build_metadata(repos, room_id, channel_id=None)` 移除 `repository_resolver` 参数，严格保持纯 DB 读取；
     - 在 `application/persistence.py` 新增 `attach_metadata_repository_key(metadata: RoomMetadata, repository_resolver: RepositoryKeyResolver | None = None) -> RoomMetadata`；
     - 将 `rooms/queries.py`（`metadata`、`snapshot`）、`rooms/service.py`（`clear_room`）、`members/service.py`（`update_member` 两处、`_migrate_member`、`delete_member`、`_create_member`、`_bind`、`unbind`）、`members/sessions.py`（`resume_member_session`、`close_member_session`）全部改造为在离开 `with self.scope.*()` 后再补全 `repository_key`；
     - 注意 `MemberService.update_member()` 在 `rename_session` 失败抛出 `MemberUpdatePartialError(changed, exc)` 时，先确保 `changed.metadata` 已在第一次离开事务后补全；`MemberSessionCoordinator.resume_member_session()` 的 `try/except` 边界仅包裹 DB 落库阶段，避免磁盘探测被误判为 `observation_save` 失败。
   - **回退策略**：改动完全局限在应用层函数签名与事务块收口位置，无 Schema 或 HTTP DTO 变更，可直接单任务回滚。

2. **`GitRepositoryResolver` 磁盘 I/O 超时隔离、Singleflight 与阻塞熔断（`T02`，对应 `A02`、`A03`）**：
   - **现状调查**：`infrastructure/git/repository.py` 仅对 `subprocess.run(["git", ...])` 配了 `timeout=2.0s`，而冷探测（`is_dir`/`resolve`/`exists`/`read_text`）及命中正缓存后的 `os.stat()` 校验均在调用线程同步执行。macOS 锁屏 TCC 阻塞或慢挂载盘会让 `__open`/`stat` 无限挂起并耗尽 AnyIO 默认线程池。
   - **方案选择**：
     - 采用有界 **`threading.Thread(..., daemon=True)`** + 内部 `_InflightProbe`（`done: threading.Event` + 结果槽）隔离所有磁盘探测与 `os.stat()` 校验；刻意不使用 `ThreadPoolExecutor`，避免 Python 退出期 `atexit` `join` 挂死在内核态 `__open` 的工作线程；
     - 新增安全默认参数：`fs_timeout_seconds = 0.5`（不超过 `timeout_seconds`）、`blocked_cooldown_seconds = 30.0`、`max_workers = 4`；
     - 按标准化 `cache_key` 执行 **Singleflight 去重**：同一路径仅允许 1 个在途探测；并发调用复用同一 `done.wait(timeout)`；一旦探测超时，记录 `_blocked_until[cache_key]` 冷却截止时间，后续请求在冷却期内或原探测仍在途超时态时 `0ms` 直接降级返回旧正缓存（stale）或 `None`；
     - 在途探测总数达 `max_workers` 上限时直接快失败返回 stale / `None`；记录去重后的 `WARNING` 结构化日志；
     - 当挂起的后台探测最终恢复完成（如用户解锁屏幕点掉 TCC 弹窗），自动更新 `_cache[cache_key]` 并清除冷却与在途标记，下一次请求立即恢复真实 `repository_key`，无需重启；
     - 正常快速磁盘下每次命中正缓存仍在后台探测内实时执行 `os.stat()` 检查，100% 保留 `mtime/size` 实时刷新语义与既有全部单测行为。
   - **回退策略**：保持 `RepositoryKeyResolver` Protocol 与 `create_git_repository_resolver()` 默认签名不变，局部可独立回滚。

3. **LAN/虚拟网卡 IP 漂移后台自动巡检与热重载（`T03`，对应 `A04`）**：
   - **现状调查**：`RemoteAccessService.reconcile_lan_listener()` 与 `LanAccessListener.apply_config()` 已具备完整的差量对比与无变化短路逻辑，但全仓仅桌面手动点击刷新（`remote_access_refresh_state()`）时触发，无人值守期间虚拟网卡（如 EasyTier `utun0`）或 DHCP 换 IP 后永远无法自动重绑。
   - **方案选择**：
     - 新增 `infrastructure/remote_access/lan_watcher.py`（`LanInterfaceWatcher`），使用 `threading.Event.wait(interval_seconds)`（默认 `15.0s`）驱动单一 `daemon=True` 后台巡检线程；
     - 巡检前先判断 `lan_enabled`，关闭状态直接跳过；开启状态枚举 `active_lan_interfaces()`，调用 `service.reconcile_lan_listener(interfaces)` 并同步更新 `DesktopRemoteAccessBridge` 网卡缓存；
     - 当监听主机集合与状态未变时完全短路（零重启、不断开既有 TCP 连接、零日志噪音）；实际发生热切或恢复时输出清晰的 `INFO` 日志并通过既有 `notify_state_changed()` 刷新 UI；单轮异常捕获记录 `WARNING` 不中断线程；
     - 接入 `DesktopRemoteAccessRuntime.start()`、`close_async()`、`close()` 生命周期，确保退出时毫秒级停止。
   - **回退策略**：新增独立巡检组件并挂接运行时启停，不修改 `LanAccessListener` 核心套接字契约与配对协议，可独立关闭或回滚。

4. **跨层韧性回归测试与全量门禁验收（`T04`，对应 `A01`–`A05`）**：
   - 补充 HTTP 跨层回归测试：构造低上限连接池与模拟永久阻塞磁盘的 `GitRepositoryResolver`，并发发起多轮 `GET /api/room`、`GET /api/channel/{id}/metadata`、`GET /api/channel/{id}/snapshot`，断言全部在有界时间内返回 `HTTP 200`、零 `QueuePool` 超时、`repositoryKey` 安全降级为 `None`，且阻塞解除后恢复真实 `repositoryKey`；
   - 运行全仓质量门禁：`make check`、`make test` 与 `git diff --check`，落盘 `docs/verification/20261223-fs-tx-isolation-and-lan-reconcile.md`。

## Implementation steps / 实施步骤

1. **T01**（无前置依赖，与 `T02`、`T03` 并行）：剥离 `build_metadata()` 事务内磁盘 Git 探测，改造全部 11 处调用点并补充事务边界单测。
2. **T02**（无前置依赖，与 `T01`、`T03` 并行）：改造 `GitRepositoryResolver` 实现有界 `daemon=True` 超时隔离、Singleflight、饱和快失败、冷却熔断与自愈并补全单测。
3. **T03**（无前置依赖，与 `T01`、`T02` 并行）：新增 `LanInterfaceWatcher`、接入 `DesktopRemoteAccessRuntime` 生命周期与桥接缓存同步并补全单测。
4. **T04**（依赖 `T01`、`T02`、`T03` 全部完成并审查通过）：补全跨层 HTTP 韧性回归测试，运行全仓 `make check`、`make test` 与 `git diff --check`，撰写验证报告并完成收口。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：`rev-1`、目标仓库 `D:/SourceCodes/mywork/conflua`（基线 `develop@1baca124`）、用户授权记录与拆分消息：频道 `0SKTTH6F808VH` `seq: 124`；父任务 `T2`（`0SM5R5Z2G0BZB`）。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | `T3` (`0SM5R7NQG08CG`) | `docs/task/20261223-fs-tx-isolation-and-lan-reconcile/T01-db-metadata-tx-boundary.md` | 无 | 纯 DB `build_metadata`、`attach_metadata_repository_key`、11 处调用点事务外改造与事务边界单测（`A01`） |
| T02 | `T4` (`0SM5R7RG40A44`) | `docs/task/20261223-fs-tx-isolation-and-lan-reconcile/T02-git-resolver-timeout-and-singleflight.md` | 无 | `GitRepositoryResolver` 有界 daemon 线程超时隔离、Singleflight、饱和快失败、冷却自愈与单测（`A02`、`A03`） |
| T03 | `T5` (`0SM5R7VB00B2K`) | `docs/task/20261223-fs-tx-isolation-and-lan-reconcile/T03-lan-interface-drift-watcher.md` | 无 | `LanInterfaceWatcher`、运行时启停与桥接网卡缓存同步及单测（`A04`） |
| T04 | `T6` (`0SM5RFE580BFM`) | `docs/task/20261223-fs-tx-isolation-and-lan-reconcile/T04-integration-and-verification.md` | `T01`、`T02`、`T03` | 跨层 HTTP 韧性回归测试、全仓 `make check` / `make test` 验收与验证文档收口（`A01`–`A05`） |

- **集成顺序与责任**：
  - 依赖 DAG：`T01`、`T02`、`T03` 可写文件边界零重叠，支持完全并行开发（或按顺序单人推进）；三项全部审查接受后进入 `T04` 联合回归与全量门禁验收。
  - 动态负责人、执行状态（`todo` / `in_progress` / `blocked` / `done`）统一维护在 Conflua 频道 `0SKTTH6F808VH`「流程」页签任务 `T2`–`T6` 中，不在计划文档中重复维护双份动态状态。

## Checks and review / 检查与审查记录

- **必跑质量门禁入口**（`D:/SourceCodes/mywork/conflua`）：
  - `make check`（`mypy src tests`、`mypy migrations`、`mypy scripts/...`、`ruff check .`、`ruff format --check .`、Web typecheck/lint/format）
  - `make test`（`pytest tests/unit scripts/test_agent.py`、Web unit tests）
  - `git diff --check`
- **当前状态**：`Accepted`（频道 `0SKTTH6F808VH` `seq: 126` 授权实施），`T01`–`T04` 已全部实施并通过全仓门禁验收（后端 `1613 passed`、前端 `178 files / 1157 passed`、`mypy`/`ruff`/`eslint`/`prettier`/`git diff --check` 全绿），完整证据见 [验证文档](../verification/20261223-fs-tx-isolation-and-lan-reconcile.md)。
