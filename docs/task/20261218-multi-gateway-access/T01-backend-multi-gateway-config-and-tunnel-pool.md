# Task / 子任务 T01：backend-multi-gateway-config-and-tunnel-pool

最后修改时间: 2026-12-18 13:14:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- **总意图与权威总计划**：
  - 意图：[20261218-multi-gateway-access.md](../../intent/20261218-multi-gateway-access.md)
  - 总计划：[20261218-multi-gateway-access.md](../../plan/20261218-multi-gateway-access.md)（`T01`、`rev-1`）
- **交付与验收**：
  - 交付后端多网关并发配置模型、旧配置兼容迁移、多隧道管理池、按 `gateway_id` 配对审批回包路由、本地 HTTP API 与桌面桥接及对应单元测试；
  - 覆盖意图验收编号：`A01`、`A02`、`A04`（后端门禁部分）。
- **工作范围与直接依赖**：
  - 直接前置任务：无。
  - 可写文件范围（独占后端域，与 `T02`/`T03` 零重叠）：
    - `src/conflua/application/dto/preferences.py`
    - `src/conflua/application/dto/remote_access.py`
    - `src/conflua/application/remote_access/ports.py`
    - `src/conflua/application/remote_access/pairing.py`
    - `src/conflua/application/remote_access/service.py`
    - `src/conflua/infrastructure/remote_access/config_store.py`
    - `src/conflua/infrastructure/remote_access/store.py`
    - `src/conflua/infrastructure/remote_access/tunnel.py`（及同目录按需新增 `tunnel_pool.py`）
    - `src/conflua/infrastructure/remote_access/dependencies.py`
    - `src/conflua/infrastructure/remote_access/__init__.py`
    - `src/conflua/bootstrap/remote_access.py`
    - `src/conflua/bootstrap/desktop_bridge.py`
    - `src/conflua/interfaces/http/local_remote_access.py`
    - `tests/unit/application/remote_access/**`、`tests/unit/infrastructure/remote_access/**`、`tests/unit/bootstrap/test_remote_access.py`、`tests/unit/interfaces/http/test_local_remote_access.py`
  - 禁止修改：`gate/`、`web/`、`mobile/`、`help/`、`src/conflua/infrastructure/remote_access/device_identity.py`（D01 明确复用统一设备标识与凭据）。
- **技术方案与检查**：
  1. **配置模型与向后兼容**：
     - `StoredRemoteGateway` / `RemoteGateway` 增加 `enabled: bool = False`；
     - `RemoteConfigStore` 读取旧 `preferences.json`（仅有顶层 `enabled` + `gate_url`、条目无 `enabled`）时无感迁移为对应条目 `enabled = True`；
     - 写回时同步更新顶层汇总 `enabled` 与 `gate_url`，避免旧版本读取报错。
  2. **多隧道管理池（`RemoteAccessTunnelPool`）**：
     - 按 `gateway_id` 管理多个 `RemoteAccessTunnelClient` 实例，共用本机 `server_device_id` + `device_secret`（D01）；
     - `apply_config` 仅对差异网关执行增量启动/关闭/重建，确保单条网关开关或断线不影响其他在线网关；
     - 优雅关闭 `close()` / `close_async()` 并行回收全部活跃隧道；
     - 暴露 `status_by_gateway()`、`status()`（聚合状态）、`reconnect_gateway(gateway_id)` 与 `send_pair_decision(gateway_id, result)`。
  3. **按网关配对回包路由**：
     - `PendingPairing` 增加 `gateway_id: str | None = None`；
     - 每条隧道收到 `PAIR_REQUEST` 时标记自身 `gateway_id`；
     - `approve_pairing` / `reject_pairing` 按 `pending.gateway_id` 精准回发到来源隧道；
     - 关闭单条网关时仅清理该 `gateway_id` 对应的待审批请求；所有网关关闭时清理 `gate` 通道全部待审批与 challenge；
     - 已启用网关禁止删除（继续抛 `GatewayInUseError`）。
  4. **快照、本地 HTTP API 与桌面桥接（冻结契约）**：
     - `gateways[]` 每项输出 `enabled`、`connectionStatus`、`lastError`、`connectedAt`、`pairingUrl`（仅已启用且有 `serverDeviceId` 时非空）；顶层 `config.enabled`、`config.gateUrl`、`config.pairingUrl`、`connectionStatus`、`lastError`、`connectedAt` 保留为聚合兼容字段；
     - `PATCH /local/remote-access/gateways/{gateway_id}` 与 `DesktopWindowBridge.remote_access_update_gateway({ gatewayId, label?, url?, enabled? })` 支持独立更新 `enabled` / `label` / `url`；
     - `POST /local/remote-access/gateways/{gateway_id}/select` 与 `remote_access_select_gateway(gateway_id)` 升级为确保该网关启用（不关闭其他已启用网关）并强制重连该网关隧道；
     - `POST /local/remote-access/enabled` 保持兼容（`false` 关闭全部网关，`true` 启用当前或首条网关）。
  5. **检查入口**：
     - `uv run --locked --no-sync ruff check src tests`
     - `uv run --locked --no-sync mypy src`
     - `uv run --locked --no-sync pytest tests/unit/application/remote_access tests/unit/infrastructure/remote_access tests/unit/bootstrap/test_remote_access.py tests/unit/interfaces/http/test_local_remote_access.py`
  6. **主要风险**：
     - 多条隧道并发回调 `notify_state_changed()` 时的锁粒度与重入安全；
     - 优雅退出时防止遗留后台重连任务或未关闭 WebSocket 句柄。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `rev-1`、分配编号 `A1`、执行者 `后端开发`（`0SJJ7NRRM01GB`，会话 `d089aea3-048e-4949-bca4-90f7ff280716`，`antigravity/gemini-4-neon/high`）、频道任务 `T1`（`0SJJ7X92800M3`）、2026-12-18 用户授权实施
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`，基线 `4a6d80b7`（`develop`），无前置任务
- 回报位置与渠道：在 Conflua 频道 `0SJJ7ERWR001M` 通过 `message_publish` 定向 `@用户` 汇报，并将交付摘要回填至本文件「Progress and submission」章节
- 接收记录：2026-12-18 `后端开发`（`0SJJ7NRRM01GB`）已接收分配 `A1`（基线 `4a6d80b7`，频道任务 `T1` / `0SJJ7X92800M3`）并完成实施与自验

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全部后端多网关并发接入实现与单测，无阻塞。严格遵守 D01（复用统一 `server_device_id` / `device_secret`，未改动 `device_identity.py`）、D03（维持 `access_mode="gate"`，无 SQLite schema 迁移）、D04（新增网关默认 `enabled=False`，无硬性数量上限，已启用网关禁止删除）及 `T01` ↔ `T02` 冻结契约。
- 交付：
  - **DTO 与端口**：
    - `src/conflua/application/dto/preferences.py`：`StoredRemoteGateway` 新增 `enabled: bool | None = None`（用于区分旧配置条目与显式 `false`）。
    - `src/conflua/application/dto/remote_access.py`：`RemoteGateway` 新增 `enabled: bool = False`；`UpdateGatewayRequest` 新增 `enabled: bool | None = None`；`PendingPairing` 新增 `gateway_id: str | None = None`；`RemoteInstanceConfig` 新增 `enabled_gateways` / `gateway_enabled()`；新增 `aggregate_tunnel_statuses()`（优先级 `connected > connecting > auth_error > error > disconnected > disabled`）；`RemoteAccessSnapshot` 新增 `gateway_statuses` 与 `gateway_status_map()`。
    - `src/conflua/application/remote_access/ports.py`：`RemoteAccessTunnelPort` 扩展 `status_by_gateway()`、`reconnect_gateway(gateway_id)` 与带 `gateway_id` 路由的 `send_pair_decision()`。
  - **配置兼容迁移与持久化**：
    - `src/conflua/infrastructure/remote_access/config_store.py`：读取旧配置（条目无 `enabled` 且顶层 `enabled=True`）时无感迁移命中 `gate_url` 的条目为 `enabled=True`；写回时逐条目持久化 `enabled` 布尔值并同步维护顶层汇总 `enabled` 与 `gate_url`。
  - **配对路由与业务编排**：
    - `src/conflua/application/remote_access/pairing.py`：`register_pair_request` 校验 `gateway_id` 对应网关处于启用状态；新增 `clear_gateway(gateway_id)` 按网关精确清理待审批请求。
    - `src/conflua/application/remote_access/service.py`：`add_gateway` 默认关闭且不干扰其他在线网关；`update_gateway` 支持独立切换 `enabled`、单网关停用仅清理该网关待审批（全部关闭才清全部 `gate` 待审批与 challenge）；`select_gateway` 升级为确保该网关启用（不关闭其他已启用网关）并强制重连该网关隧道；`delete_gateway` 继续拦截已启用网关（`GatewayInUseError`）；`set_enabled` 兼容全关/恢复启用；`approve_pairing` / `reject_pairing` 按 `pending.gateway_id` 定向回包；`get_snapshot` 输出逐网关状态及聚合状态。
  - **多隧道管理池**：
    - `src/conflua/infrastructure/remote_access/tunnel.py`：`RemoteAccessTunnelClient` 支持 `gateway_id` 标记，收到 `PAIR_REQUEST` 时写入来源 `gateway_id`，新增 `status_by_gateway()`、`reconnect()`、`reconnect_gateway()`、`mark_closing()`。
    - `src/conflua/infrastructure/remote_access/tunnel_pool.py`（新增）：`RemoteAccessTunnelPool` 按 `gateway_id` 增量启停/重建/重连独立 `RemoteAccessTunnelClient`（共用同一 `server_device_id` 与 `device_secret`），按 `gateway_id` 定向回发 `PAIR_DECISION`，跨活跃隧道广播 `revoke_grant_streams`，并在 `close()` / `close_async()` 并行优雅回收全部活跃及退出中隧道。
    - `src/conflua/infrastructure/remote_access/dependencies.py`、`src/conflua/infrastructure/remote_access/__init__.py`：`create_remote_access_tunnel` 改为返回并挂载 `RemoteAccessTunnelPool`，补充导出 `RemoteAccessTunnelPool`。
  - **本地 HTTP API 与桌面桥接**：
    - `src/conflua/bootstrap/remote_access.py`：`snapshot_to_bridge_dict` 在 `gateways[]` 每项输出完整 8 字段 `{ id, label, url, enabled, connectionStatus, lastError, connectedAt, pairingUrl }`（未启用为 `"disabled"` / `null`），保留顶层汇总字段；`remote_access_update_gateway` 支持可选 `enabled` 布尔值校验与透传；`DesktopRemoteAccessRuntime` 适配 `RemoteAccessTunnelPool`。
    - `src/conflua/interfaces/http/local_remote_access.py`：`_UpdateGatewayBody` 与 `PATCH /local/remote-access/gateways/{gateway_id}` 支持严格布尔字段 `enabled`。
  - **单元测试**：
    - 更新 `tests/unit/infrastructure/remote_access/test_store.py`、`tests/unit/application/remote_access/test_service.py`、`tests/unit/bootstrap/test_remote_access.py`、`tests/unit/interfaces/http/test_local_remote_access.py`；
    - 新增 `tests/unit/infrastructure/remote_access/test_tunnel_pool.py`（覆盖双网关并发接入、D01 凭据复用、按网关配对回包路由、增量启停/URL 变更/单网关重连互不影响、跨网关撤销流与优雅关闭）。
- 版本和证据：基于 `develop`（`4a6d80b7`）工作区未提交改动（未执行 `git commit`），零触碰 `web/`、`gate/`、`mobile/`、`help/`、`src/conflua/__init__.py` 及 `device_identity.py`。
- 检查和验收：
  - `uv run --locked --no-sync ruff check src tests`：通过（`All checks passed!`）
  - `uv run --locked --no-sync mypy src`：通过（`Success: no issues found in 356 source files`）
  - `uv run --locked --no-sync pytest tests/unit/application/remote_access tests/unit/infrastructure/remote_access tests/unit/bootstrap/test_remote_access.py tests/unit/interfaces/http/test_local_remote_access.py`：通过（`158 passed in 15.36s`）
  - 附加回归 `uv run --locked --no-sync pytest tests/thread/test_remote_access_thread.py tests/unit/test_mock_gate.py`：通过（`9 passed in 1.14s`）
- 风险与未完成项：无未完成项；全量前后端联调与双网关实测移交后续 `T04`。
