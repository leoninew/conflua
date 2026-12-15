# Task / 子任务 T01：backend-lan-default-adapter

最后修改时间: 2026-12-15 16:07:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：
  - 意图：`docs/intent/20261215-lan-default-and-address-modal.md`（`Accepted`）
  - 总计划：`docs/plan/20261215-lan-default-and-address-modal.md`（任务 `T01`，方案修订 `r1`）
- 交付与验收：恢复未配置状态默认开启局域网监听并自动选中最高优先级网卡、记住用户手动选卡及离线回退、尊重存量 `lanEnabled: false` 老配置，补齐单元测试（验收编号：`A01`、`A02`、`A06`）。
- 工作范围与直接依赖：
  - **直接前置任务**：无（基线 `aae3fff`，与 `T02` 目录隔离可并行）。
  - **可写文件范围**（仅限后端与后端测试，严禁修改 `web/` 及无关文件 `RELEASE.md`）：
    - `src/conflua/application/dto/preferences.py`
    - `src/conflua/infrastructure/remote_access/config_store.py`
    - `src/conflua/bootstrap/remote_access.py`
    - `src/conflua/application/remote_access/service.py`（仅在核实必要时调整）
    - `tests/unit/bootstrap/test_remote_access.py`
    - `tests/unit/bootstrap/test_preferences.py`
    - `tests/unit/infrastructure/remote_access/test_store.py`
    - `tests/unit/application/remote_access/test_service.py`
    - `tests/unit/interfaces/http/test_local_remote_access.py`
  - **共享约束**：保持 `RemoteAccessStateSnapshot` / `snapshot_to_bridge_dict` 的 JSON 结构与字段名完全向后兼容，不改动 `LanAccessListener` 的 `0.0.0.0:<lan_port>` 监听绑定方式与 `active_lan_interfaces()` 排序算法。
- 技术方案与检查：
  1. 将 `StoredRemoteAccessPreferences.lan_enabled` 改为 `bool | None = Field(default=None, alias="lanEnabled")`，区分「未配置过（`None`）」与「显式停用（`False`）」。
  2. `RemoteConfigStore.get_config()` 在读取 `stored.lan_enabled` 时对 `None` 安全回退为 `False`（保持纯 `Store` 构造默认态与既有单测稳定）。
  3. 在 `create_desktop_remote_access()` 中：
     - **先于** `store.save_config(...)` 读取 `stored_remote = resolved_prefs.get_remote_access()`，记录 `has_explicit_lan_enabled = stored_remote is not None and stored_remote.lan_enabled is not None`；
     - 删除旧的 `if existing.lan_enabled and not existing.lan_host:` 强制关闭逻辑；
     - 仅当 `not has_explicit_lan_enabled` 时调用 `store.save_lan_config(enabled=True, port=existing.lan_port, host=existing.lan_host, server_device_id=server_device_id, updated_at=datetime.now(UTC))`，使全新状态默认开启并落盘 `lanEnabled: true, lanHost: ""`（而已有 `lanEnabled: false` 的老配置原样保持关闭）。
  4. 在 `snapshot_to_bridge_dict()` 中恢复首选网卡回退：
     ```python
     selected = (
         (config.lan_host if config.lan_host in hosts else next(iter(hosts), None))
         if config.lan_enabled
         else None
     )
     ```
     确保开启时优先命中用户记住的 `lan_host`，为空或已失效时回退到 `hosts[0]`（不覆写落盘的 `lan_host`）；停用时 `selectedHost`、`pairingUrl` 均为 `None` 且所有 `preferred` 为 `False`。
  5. 补全与更新单测覆盖：
     - 全新无配置启动默认 `lan.enabled=True`、自动选中最高优先级网卡、`preferred=True`、`runtime.start()` 后进入 `listening` 且生成 `pairingUrl`；
     - 仅有 Gate 配置但缺少 `lanEnabled` 字段的 `preferences.json` 同样视为未配置而默认开启；
     - 用户手动选定次优网卡后重启保持记住该网卡；该网卡下线时自动回退至最高优先级网卡，重新上线时恢复命中原选择；
     - 用户显式停用（`host=""` 或 `set_lan_enabled(False)`）及存量老配置 `"lanEnabled": false, "lanHost": ""` 重启后保持关闭；
     - 已存 `"lanEnabled": true, "lanHost": ""` 重启后保持开启并自动选中最高优先级网卡。
  6. **检查入口**：
     - `uv run --locked --no-sync mypy src tests`
     - `uv run --locked --no-sync ruff check .`
     - `uv run --locked --no-sync ruff format --check .`
     - `uv run --locked --no-sync pytest tests/unit/bootstrap/test_remote_access.py tests/unit/bootstrap/test_preferences.py tests/unit/infrastructure/remote_access/test_store.py tests/unit/application/remote_access/test_service.py tests/unit/interfaces/http/test_local_remote_access.py`
     - `uv run --locked --no-sync pytest tests/unit`
  7. **风险提示**：
     - 核实测试里调用 `create_desktop_remote_access` 后若调用 `runtime.start()`，避免与本机默认端口 `9082` 冲突（单测中若真起监听请使用动态端口或 mock listener）；
     - 确认 `preferences.json` 反序列化中 `exclude_none=True` 不会影响显式 `lanEnabled: false` 的落盘（`False` 不是 `None`，会正常写出）。

## Handoff and reception / 交接与接收

- 分配与授权：权威总计划 `docs/plan/20261215-lan-default-and-address-modal.md`（`r1`），频道任务 `T1`（`0SHMK8VG001YZ`），分配编号 `A01-T01`，执行者 `后端开发`（`0SHMM0JYR027J`），授权依据频道 `0SHMFGQ2M01BP` `seq: 7`
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`，基线 `aae3fff`，无前置交付依赖
- 回报位置与渠道：写入本文档「进展与交付」章节，并在 Conflua 频道定向回报主责 `产品`（`0SHMFJDPG006R`）
- 接收记录：2026-12-15 16:01 由 `后端开发`（`0SHMM0JYR027J`）在基线 `aae3fff` 接收分配 `A01-T01`，确认任务边界（仅修改 `src/conflua/` 与 `tests/`，不改动 `RELEASE.md` 及 `web/`）与契约要求，已将频道任务 `T1`（`0SHMK8VG001YZ`）更新为 `in_progress` 并开始实施。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成 `T01` 全部实现与单元测试补齐，无阻塞；待主责 `产品`（`0SHMFJDPG006R`）审查 diff 与统一验收。
- 交付：
  - `src/conflua/application/dto/preferences.py`：将 `StoredRemoteAccessPreferences.lan_enabled` 改为 `bool | None = Field(default=None, alias="lanEnabled")`，区分未配置（`None`）与显式停用/启用（`False` / `True`）。
  - `src/conflua/infrastructure/remote_access/config_store.py`：`RemoteConfigStore.get_config()` 在读取 `stored.lan_enabled` 时对 `None` 安全回退为 `False`。
  - `src/conflua/bootstrap/remote_access.py`：
    - `create_desktop_remote_access()` 中先于 `store.save_config(...)` 读取 `stored_remote = resolved_prefs.get_remote_access()` 判定 `has_explicit_lan_enabled`，移除旧的 `if existing.lan_enabled and not existing.lan_host:` 强制关闭逻辑，仅在 `not has_explicit_lan_enabled` 时初始化并持久化 `lanEnabled: true` 与 `existing.lan_host`（全新状态为 `""`），尊重存量 `lanEnabled: false`。
    - `snapshot_to_bridge_dict()` 恢复回退逻辑：`selected = (config.lan_host if config.lan_host in hosts else next(iter(hosts), None)) if config.lan_enabled else None`，不修改 `RemoteAccessStateSnapshot` 既有 JSON 字段结构，不覆写持久化 `lan_host`，底层维持 `0.0.0.0:<port>` 监听。
  - `tests/unit/bootstrap/test_preferences.py`：新增 `test_stored_remote_access_preferences_distinguishes_unset_and_explicit_lan_enabled`，验证 `None` / `False` / `True` 区分以及 `exclude_none=True` 写回时不会把未配置写为 `false`、也不会丢弃显式 `false`。
  - `tests/unit/infrastructure/remote_access/test_store.py`：新增 `test_config_store_maps_unset_and_explicit_lan_enabled_safely`，验证 `RemoteConfigStore.get_config()` 对 `None` / `False` / `True` 的安全映射。
  - `tests/unit/bootstrap/test_remote_access.py`：更新既有契约与重启测试以匹配新默认态（并使用动态空闲端口避免端口冲突），新增 4 个专项测试覆盖全新无配置默认监听（含默认 9082 与真实 `LanAccessListener` 监听）、仅 Gate 配置缺 `lanEnabled` 默认开启、记住用户选卡 + 离线回退不覆写 `lanHost` + 无活跃网卡 + 上线恢复、以及存量 `lanEnabled: false` 与用户显式停用（`host=""` / `set_lan_enabled(False)`）重启保持关闭。
  - `src/conflua/application/remote_access/service.py` 经核查无需修改；未改动 `RELEASE.md` 与 `web/` 目录，未执行 `git commit`。
- 版本和证据：工作区 `D:/SourceCodes/mywork/conflua`（基线 `aae3fff`，未提交工作树变更，仅涉及上述 6 个后端文件及本文档；`git diff --check -- src tests` 退出码 0）。
- 检查和验收：
  - `uv run --locked --no-sync mypy src tests`：通过（`Success: no issues found in 449 source files`）
  - `uv run --locked --no-sync ruff check .`：通过（`All checks passed!`）
  - `uv run --locked --no-sync ruff format --check <6 个改动文件>`：通过（`6 files already formatted`）
  - `uv run --locked --no-sync ruff format --check .`：退出码 1（仅报 1 处基线已有、不在本任务范围的无关文件 `src/conflua/application/members/sessions.py:506`，按范围边界未触碰）
  - `uv run --locked --no-sync pytest tests/unit/bootstrap/test_remote_access.py tests/unit/bootstrap/test_preferences.py tests/unit/infrastructure/remote_access/test_store.py tests/unit/application/remote_access/test_service.py tests/unit/interfaces/http/test_local_remote_access.py`：通过（`80 passed in 8.07s`）
  - `uv run --locked --no-sync pytest tests/unit`：通过（`1100 passed in 28.59s`）
- 风险与未完成项：
  - 全仓 `ruff format --check .` 存在基线遗留未格式化文件 `src/conflua/application/members/sessions.py:506`（不在 `T01` 可写范围，未改动，供主责整体验证时知悉）。
  - 验收项 `A01`、`A02` 与 `A06` 后端部分均已实现并自检通过，无未完成项。
