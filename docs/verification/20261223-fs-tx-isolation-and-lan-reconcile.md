# Verification / 验证：fs-tx-isolation-and-lan-reconcile

最后修改时间: 2026-12-23 13:34:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **基线与对齐结论**：基于 `D:/SourceCodes/mywork/conflua`（`develop@1baca124`），完整落实意图文档 [20261223-fs-tx-isolation-and-lan-reconcile.md](../intent/20261223-fs-tx-isolation-and-lan-reconcile.md) 与总计划 [20261223-fs-tx-isolation-and-lan-reconcile.md](../plan/20261223-fs-tx-isolation-and-lan-reconcile.md) 中的全部 4 项子任务，无范围偏差、无数据库 Schema/迁移变更、无 HTTP DTO 契约破坏。
- **子任务交付审查与集成核对**：
  - **T01（频道 `T3`，`db-metadata-tx-boundary`）**：`build_metadata()` 移除 `repository_resolver` 参数，新增 `attach_metadata_repository_key()`；全仓 11 处调用点（`rooms/{queries,service}.py`、`members/{service,sessions}.py`）全部在离开 `scope.read()` / `scope.write()` 后补全 `repository_key`；新增 `tests/unit/application/test_metadata_transaction_boundary.py`（5 项事务边界断言单测全部通过）。
  - **T02（频道 `T4`，`git-resolver-timeout-and-singleflight`）**：`GitRepositoryResolver` 引入有界 `daemon=True` 后台探测线程（默认 `fs_timeout_seconds=0.5`、`blocked_cooldown_seconds=30.0`、`max_workers=4`）、按标准化工作区路径 Singleflight 并发去重、饱和快失败、`_generation` 清理隔离、超时降噪告警与阻塞解除后自动自愈；`tests/unit/infrastructure/test_git_repository_resolver.py` 扩展至 9 项单测全部通过。
  - **T03（频道 `T5`，`lan-interface-drift-watcher`）**：新增 `src/conflua/infrastructure/remote_access/lan_watcher.py`（`LanInterfaceWatcher`，默认 `15.0s`、`threading.Event` 优雅停止）并接入 `DesktopRemoteAccessRuntime` 启停（关闭时先停 watcher 再停 listener）及 `DesktopRemoteAccessBridge.update_cached_interfaces()`；新增 `tests/unit/infrastructure/remote_access/test_lan_watcher.py`（3 项）与 `tests/unit/bootstrap/test_remote_access.py` 端到端漂移测试（共 11 项）全部通过。
  - **T04（频道 `T6`，`integration-and-verification`）**：新增跨层 HTTP 韧性回归测试 `tests/unit/interfaces/http/test_room_metadata_resilience.py`，在仅允许 2 条并发连接的 SQLAlchemy `QueuePool(pool_size=1, max_overflow=1, pool_timeout=1.0)` 与永久阻塞的磁盘探针下并发发起 12 次 `/api/room`、`/metadata`、`/snapshot`、`/message-heads` 请求，全部在有界时间内返回 `HTTP 200` 且解除阻塞后自动自愈。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `build_metadata()` 不再接受或调用 `repository_resolver`；`tests/unit/application/test_metadata_transaction_boundary.py` 5 项单测直接断言 `RoomReader`、`RoomService.clear_room`、`MemberService`（含 `MemberUpdatePartialError`）与 `MemberSessionCoordinator` 调用 `repository_resolver.resolve()` 时 `scope.active_depth == 0`。 |
| A02 | 通过 | `tests/unit/infrastructure/test_git_repository_resolver.py` 实测 8 线程并发查阻塞目录仅触发 1 次 `daemon=True` 后台探测、均在超时内降级返回；`os.stat` 阻塞时返回 stale 缓存值；冷却期内 `0ms` 短路；超过 `max_workers` 立即快失败不堆积线程。 |
| A03 | 通过 | 同一测试套件释放阻塞事件后验证后台线程自动写回真实 `repository_key` 并清除冷却，后续调用无需重启即恢复；原有 `mtime` 刷新、Linked Worktree、负缓存 TTL 与 `git` CLI 回退单测（共 9 项）全部通过。 |
| A04 | 通过 | `tests/unit/infrastructure/remote_access/test_lan_watcher.py`（3 项）与 `tests/unit/bootstrap/test_remote_access.py`（11 项）实测虚拟网卡 IP 漂移（`10.10.0.9 -> 10.10.0.23`）自动触发 `reconcile_lan_listener()` 热切监听并刷新桌面桥接网卡缓存；无变化静默短路；`lan_enabled=False` 跳过；枚举异常自愈；`close()` 毫秒级回收线程。 |
| A05 | 通过 | `tests/unit/interfaces/http/test_room_metadata_resilience.py`（1 passed in 1.49s）实测低连接池上限下 12 并发请求零 `QueuePool` 超时且解除阻塞后自愈；全仓后端与前端质量门禁及单元测试 100% 通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests` | 通过（`Success: no issues found in 511 source files`） |
| `uv run --locked --no-sync mypy migrations` | 通过（`Success: no issues found in 10 source files`） |
| `uv run --locked --no-sync mypy scripts/android_run.py scripts/desktop_build.py scripts/desktop_restart.py scripts/install_cli.py scripts/uninstall.py scripts/version_calc.py` | 通过（`Success: no issues found in 6 source files`） |
| `uv run --locked --no-sync ruff check .` | 通过（`All checks passed!`） |
| `uv run --locked --no-sync ruff format --check .` | 通过（`1252 files already formatted`） |
| `uv run --locked --no-sync pytest tests/unit scripts/test_agent.py` | 通过（`1613 passed in 50.29s`） |
| `cd web && corepack.cmd pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test` | 通过（`vue-tsc`、`eslint`、`prettier --check` 全绿，`vitest` `178 files / 1157 tests passed`） |
| `git diff --check` 与隐私脱敏扫描 | 通过（零空白错误、零私网地址/个人目录泄露） |

## Risks and conclusion / 风险与结论

- **结论**：`A01`–`A05` 全部满足，代码改动与测试证据完整闭合，可交付提交或打包验证。
- **剩余风险与运维建议**：
  - 单个永久阻塞在内核态 `__open` 的工作区目录在解除前最多占用 1 条 `daemon=True` 后台线程（全局上限 4 条且不阻碍进程退出）；
  - macOS `adhoc` 签名桌面应用在锁屏态首次访问 `~/Documents` 仍受系统 TCC 策略限制（本修复确保服务安全降级不卡死、不耗尽 DB 连接池），长期消除弹窗仍建议在 macOS「完全磁盘访问权限」授权或后续接入 Developer ID 正式签名发布。
- **待用户决策事项**：当前工作区变更尚未 `git commit` / `git push`（也未重新打包桌面端），待用户明确授权后执行提交或发布构建。
