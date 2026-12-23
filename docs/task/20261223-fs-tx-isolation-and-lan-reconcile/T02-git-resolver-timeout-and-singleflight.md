# Task / 子任务 T02：git-resolver-timeout-and-singleflight

最后修改时间: 2026-12-23 13:03:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20261223-fs-tx-isolation-and-lan-reconcile.md](../../intent/20261223-fs-tx-isolation-and-lan-reconcile.md)
  - 总计划：[20261223-fs-tx-isolation-and-lan-reconcile.md](../../plan/20261223-fs-tx-isolation-and-lan-reconcile.md)（`rev-1`）
  - 对应频道任务：`T4`（`0SM5R7RG40A44`，父任务 `T2` / `0SM5R5Z2G0BZB`）
- **交付目标与验收**：
  - 改造 `GitRepositoryResolver`，彻底隔离阻塞性磁盘/TCC 系统调用，提供严格超时返回、Singleflight 并发去重、并发上限快失败、超时冷却熔断与后台自愈能力。
  - 覆盖意图验收标准：`A02`、`A03`（及支撑 `A05`）。
- **可写范围与前置依赖**：
  - **直接前置依赖**：无（基线 `develop@1baca124`）。
  - **可写文件边界**：
    - `src/conflua/infrastructure/git/repository.py`
    - `src/conflua/infrastructure/git/dependencies.py`
    - `tests/unit/infrastructure/test_git_repository_resolver.py`
  - **共享约束**：不得修改 `application/` 或 `remote_access/` 文件（分属 `T01` / `T03`）；保持 `RepositoryKeyResolver` Protocol（`resolve(workspace_path: str) -> str | None`）及 `create_git_repository_resolver()` 向后兼容。
- **实施步骤与检查入口**：
  1. 在 `src/conflua/infrastructure/git/repository.py` 新增配置常量与构造参数（全部带安全默认值）：
     - `DEFAULT_FS_PROBE_TIMEOUT_SECONDS = 0.5`（单次文件系统探测等待超时，默认 `0.5s`）
     - `DEFAULT_BLOCKED_COOLDOWN_SECONDS = 30.0`（超时/饱和后的冷却熔断时间）
     - `DEFAULT_MAX_CONCURRENT_PROBES = 4`（后台 `daemon=True` 探测线程硬上限）
  2. 设计线程安全的在途探测槽 `_InflightProbe`（`done: threading.Event`、`result: str | None`、`completed: bool`）与冷却状态表 `_blocked_until: dict[str, float]`：
     - 每次 `resolve(workspace_path)` 先在锁内检查负缓存 TTL（无需磁盘 I/O，命中直接返 `None`）；
     - 若存在活跃 `_inflight[cache_key]`：
       - 若该 `cache_key` 已被标记为处于冷却期（说明原探测已超时过），立即 `0ms` 返回 `stale` 缓存值或 `None`（绝不重复等待）；
       - 否则等待同一 `_inflight[cache_key].done.wait(timeout=fs_timeout_seconds)` 实现并发 Singleflight 去重；
     - 若无在途探测且处于 `_blocked_until` 冷却期，直接 `0ms` 返回 `stale` 值或 `None`；
     - 启动新探测前检查 `_active_probes < max_workers`：若后台并发已饱和，立即降级返回 `stale` 值或 `None` 并打降噪告警日志；
     - 否则递增 `_active_probes`、登记 `_inflight[cache_key]`，启动 **`threading.Thread(..., daemon=True, name="conflua-git-probe")`**（避免 `ThreadPoolExecutor` 的 `atexit` 退出挂死！）。
  3. 后台探测线程统一执行：
     - 若已有正缓存条目，先对 `tracked_files` 做 `os.stat()` 校验；若全部未变直接返回缓存的 `repository_key`；
     - 否则执行 `_find_dot_git()` → `_resolve_git_config_files()` → 读配置解析 → 必要时 `_resolve_via_git_cli()` 并写入 `_cache`；
     - 无论正常完成还是异常，在 `finally` 中安全递减 `_active_probes`、清除 `_inflight[cache_key]`；若成功完成则清除 `_blocked_until[cache_key]`（实现阻塞解除后的自动自愈）并设置 `done.set()`。
  4. 调用方等待 `probe.done.wait(timeout=fs_timeout_seconds)`：
     - 若超时未完成：写入 `_blocked_until[cache_key] = now + blocked_cooldown_seconds`，打印去重后的 `WARNING` 结构化日志（包含 `workspace_path`、`timeout_seconds`，提示慢磁盘或 macOS 目录权限阻塞），立刻返回旧缓存值（若有）或 `None`。
  5. 检查 `src/conflua/infrastructure/git/dependencies.py` 是否需要透传可选参数并保持既有调用方零改动兼容。
  6. 在 `tests/unit/infrastructure/test_git_repository_resolver.py` 新增全面单测：
     - 模拟 `os.stat` / `Path.read_text` 阻塞：验证在 `fs_timeout_seconds` 内返回 `None`（冷缓存）或 stale 值（热缓存后变阻塞）；
     - 并发 10 线程同时查同一阻塞路径：验证仅启动 1 条后台探测线程（Singleflight），其余全部快速降级；
     - 超过 `max_workers` 个不同阻塞路径：验证超出上限的路径立即快返且后台线程数绝不超过上限，线程全部为 `daemon=True`；
     - 冷却期内重复调用 `0ms` 短路；
     - 释放阻塞事件后后台线程自动写回真实结果并清除冷却，后续调用立即恢复最新 `repository_key`；
     - 确认原有 100% 单测（含 `mtime` 刷新、Linked Worktree、负缓存 TTL、git CLI 回退）无回退。
  7. 必跑检查：`uv run --locked --no-sync mypy src tests`、`uv run --locked --no-sync ruff check src tests`、`uv run --locked --no-sync pytest tests/unit/infrastructure/test_git_repository_resolver.py`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua`（`develop@1baca124`）
- 实际变更与偏差：
  - `src/conflua/infrastructure/git/repository.py`：引入 `_InflightProbe`、有界 `daemon=True` 探测线程（默认 `fs_timeout_seconds=0.5`、`blocked_cooldown_seconds=30.0`、`max_workers=4`）、按标准化工作区路径 Singleflight 去重、饱和快失败、`clear()` 代际隔离（`_generation`）、超时降噪告警与阻塞解除自动自愈；
  - `src/conflua/infrastructure/git/dependencies.py`：工厂函数 `create_git_repository_resolver()` 透传新参数并保持默认向后兼容；
  - `tests/unit/infrastructure/test_git_repository_resolver.py`：新增 3 组并发阻塞/Singleflight/stale 缓存/饱和快失败/解除自愈单测（共 9 项）；
  - 范围无偏差。
- 检查结果：`mypy src tests`（0 issues）、`ruff check .`（passed）、`ruff format --check .`（passed）、`pytest tests/unit/infrastructure/test_git_repository_resolver.py`（`9 passed`）及全仓 `pytest tests/unit scripts/test_agent.py`（`1613 passed`）。
- 风险与阻塞：无。
