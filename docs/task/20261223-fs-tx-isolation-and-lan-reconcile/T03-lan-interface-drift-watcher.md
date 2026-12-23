# Task / 子任务 T03：lan-interface-drift-watcher

最后修改时间: 2026-12-23 13:03:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20261223-fs-tx-isolation-and-lan-reconcile.md](../../intent/20261223-fs-tx-isolation-and-lan-reconcile.md)
  - 总计划：[20261223-fs-tx-isolation-and-lan-reconcile.md](../../plan/20261223-fs-tx-isolation-and-lan-reconcile.md)（`rev-1`）
  - 对应频道任务：`T5`（`0SM5R7VB00B2K`，父任务 `T2` / `0SM5R5Z2G0BZB`）
- **交付目标与验收**：
  - 新增后台网卡 IP 漂移巡检器 `LanInterfaceWatcher` 并接入 `DesktopRemoteAccessRuntime`，实现 EasyTier / VPN / DHCP 换 IP 后自动热重载 `LanAccessListener`、同步刷新桌面 UI 网卡缓存，并在无变更时零开销短路。
  - 覆盖意图验收标准：`A04`（及支撑 `A05`）。
- **可写范围与前置依赖**：
  - **直接前置依赖**：无（基线 `develop@1baca124`）。
  - **可写文件边界**：
    - `src/conflua/infrastructure/remote_access/lan_watcher.py`（新增）
    - `src/conflua/infrastructure/remote_access/dependencies.py`
    - `src/conflua/bootstrap/remote_access.py`
    - `tests/unit/infrastructure/remote_access/test_lan_watcher.py`（新增）
    - `tests/unit/bootstrap/test_remote_access.py`
  - **共享约束**：不得修改 `application/persistence.py`、`application/rooms/`、`application/members/` 或 `infrastructure/git/`（分属 `T01` / `T02`）；复用既有 `RemoteAccessService.reconcile_lan_listener()` 与 `LanAccessListener.apply_config()`，不破坏既有手动刷新接口与配对契约。
- **实施步骤与检查入口**：
  1. 新增 `src/conflua/infrastructure/remote_access/lan_watcher.py` 实现 `LanInterfaceWatcher`：
     - 构造参数：`reconcile_fn`（调用 `service.reconcile_lan_listener(interfaces)` 并可选刷新桥接缓存）、`is_enabled_fn`（检查当前配置 `lan_enabled`）、`interfaces_fn=active_lan_interfaces`、`interval_seconds=15.0`、`on_reconciled`（可选回调）；
     - `start()`：幂等启动单一 `daemon=True` 后台线程（`name="conflua-lan-watcher"`）；
     - 巡检循环：使用 `self._stop_event.wait(self._interval_seconds)` 等待周期；仅当 `is_enabled_fn()` 为真时枚举 `interfaces_fn()` 并触发对账；
     - 日志纪律：仅在监听主机集合或监听状态实际发生变化时记录 `INFO`（如旧监听集合 → 新监听集合），正常无变化零日志刷屏；枚举或对账异常捕获并打 `WARNING`（不终止巡检线程）；
     - `close()`：幂等置位 `_stop_event` 并限时 `join`（确保毫秒级优雅退出，不卡关闭流程）。
  2. 在 `src/conflua/infrastructure/remote_access/dependencies.py` 导出工厂函数 `create_lan_interface_watcher(...)`。
  3. 在 `src/conflua/bootstrap/remote_access.py`：
     - 为 `DesktopRemoteAccessBridge` 增加轻量方法（如 `update_cached_interfaces(interfaces)` 或在巡检刷新后令网卡缓存同步更新），避免 UI 收到 `notify_ui()` 后仍读到 TTL 内过期的旧网卡列表；
     - 在 `DesktopRemoteAccessRuntime` 中持有 `lan_watcher`，于 `start()` 中启动、`close_async()` 与 `close()` 中优雅关闭；在 `create_desktop_remote_access()` 中装配。
  4. 新增单测 `tests/unit/infrastructure/remote_access/test_lan_watcher.py` 并补充 `tests/unit/bootstrap/test_remote_access.py`：
     - 网卡 IP 从 `10.10.0.9` 漂移到 `10.10.0.23` 时自动触发 `reconcile_lan_listener` 并更新监听主机集合；
     - 网卡列表未变时触发对账但监听器零重启、无状态抖动；
     - `lan_enabled=False` 时跳过枚举与对账；
     - `interfaces_fn` 偶发异常后不崩溃，下次巡检恢复正常；
     - `DesktopRemoteAccessRuntime.start()` / `close()` / `close_async()` 正确拉起并毫秒级回收巡检线程。
  5. 必跑检查：`uv run --locked --no-sync mypy src tests`、`uv run --locked --no-sync ruff check src tests`、`uv run --locked --no-sync pytest tests/unit/infrastructure/remote_access/ tests/unit/bootstrap/test_remote_access.py tests/unit/application/remote_access/test_service.py`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua`（`develop@1baca124`）
- 实际变更与偏差：
  - 新增 `src/conflua/infrastructure/remote_access/lan_watcher.py`（`LanInterfaceWatcher`，默认周期 `15.0s`、`threading.Event` 优雅秒停、无变更静默、漂移记录 `INFO`、枚举异常捕获恢复）；
  - `src/conflua/infrastructure/remote_access/dependencies.py`：导出 `LanInterfaceWatcher`、`DEFAULT_LAN_WATCH_INTERVAL_SECONDS` 与 `create_lan_interface_watcher()`；
  - `src/conflua/bootstrap/remote_access.py`：`DesktopRemoteAccessBridge` 新增 `update_cached_interfaces()`；`DesktopRemoteAccessRuntime` 接入 `lan_watcher` 启动与关闭（先停 watcher 再停 listener，避免关闭竞态）；
  - 新增 `tests/unit/infrastructure/remote_access/test_lan_watcher.py`（3 项）并补充 `tests/unit/bootstrap/test_remote_access.py`（1 项端到端 IP 漂移与桥接缓存验证）；
  - 范围无偏差。
- 检查结果：`mypy src tests`（0 issues）、`ruff check .`（passed）、`ruff format --check .`（passed）、`pytest tests/unit/infrastructure/remote_access/ tests/unit/bootstrap/test_remote_access.py tests/unit/application/remote_access/test_service.py` 及全仓 `1613 passed`。
- 风险与阻塞：无。
