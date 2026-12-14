# Task / 子任务 T01：backend-device-aggregation

最后修改时间: 2026-12-11 16:20:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- **总意图与权威总计划**：
  - 意图：`docs/intent/20261211-unified-device-connections.md`
  - 总计划：`docs/plan/20261211-unified-device-connections.md`（`rev1`，任务 ID `T01`）
- **交付与验收**：覆盖 `A03`、`A04`、`A05`、`A08` 中 PC 后端远端设备聚合、非阻塞添加与短超时探测能力。
- **工作范围与直接依赖**：
  - 允许修改：`src/conflua/application/dto/remote_peers.py`、`src/conflua/application/remote_access/peer_service.py`、`src/conflua/infrastructure/remote_access/store.py`、`src/conflua/infrastructure/remote_access/peer_client.py`、`src/conflua/interfaces/http/local_remote_peers.py` 及 `tests/unit/` 下对应测试文件，以及本子任务文档。
  - **禁止修改**：`web/`、`mobile/`、`gate/` 与其他无关后端模块。
  - 直接前置依赖：无（基于 `develop` @ `827d705`）。
- **技术方案与检查**：
  1. **`CreatePeerRequest`（`remote_peers.py`）**：保留字段兼容，区分“调用方是否显式提供自定义 `label`”（如 `explicit_label: bool` 或保留原始 `label` 信息），以便后续判断是否覆盖已有设备名。
  2. **`RemotePeerClient`（`peer_client.py`）**：
     - `probe_access(target, *, timeout_seconds: float | None = None)` 支持按模式/调用方指定超时：LAN 身份探测默认 `2.5s`、`check_access` 时 LAN 默认 `3.0s` / Gate 默认 `8.0s`（避免离开局域网后智能选路卡顿 15s）。
     - 保持 `check_access` 与既有异常契约兼容。
  3. **`SqliteRemoteAccessStore`（`store.py`）**：
     - 新增按通道去重查询：`find_peer_by_endpoint(mode, base_url, instance_id)`（LAN 匹配 `mode='lan' AND base_url=?`，Gate 匹配 `mode='gate' AND base_url=? AND instance_id=?`）。
     - 新增按 `instance_id` 查找与批量同步：`list_peers_by_instance(instance_id)`、`sync_instance_label(instance_id, label)`、`delete_peers_by_instance(instance_id) -> list[str]`（返回被删 `target_id` 列表供清理 client session）。
     - `rename_peer(target_id, label)`：若目标行拥有非空 `instance_id`，同一写事务内同步更新所有同 `instance_id` 行的 `label` 与 `updated_at`。
  4. **`RemotePeerService`（`peer_service.py`）与 HTTP 路由（`local_remote_peers.py`）**：
     - `create_target(request)` 改为 `async def`（路由 `create_target` 对应改为 `async def`，保持 `status_code=201` 与返回 `RemotePeerTargetView`）：
       - 当 `mode == "lan"` 且 `not request.instance_id` 时，用 `2.5s` 超时尝试探测 `GET <base_url>/lan/access`（不阻断！离线/超时/异常直接回退 `instance_id=""`, `remote_label=None`）。
       - 命中相同通道时幂等更新（补齐 `instance_id`、如显式传 label 则同步该设备名称、否则如本通道仍为默认 `base_url` 名称且有 `remote_label` 或同 `instance_id` 既有名称则回填）并返回既有记录。
       - 未命中时创建新行：若解析出非空 `instance_id` 且已存在同 `instance_id` 的其他通道，显式传 label 时同步全部通道名，未显式传 label 时继承既有设备名；若为首条 LAN 通道且未显式传 label 且探出 `remote_label`，采用主机名作为初始 `label`。
     - `check_access(target_id)`：LAN 首次获知 `instance_id` 时，如表中已有同 `instance_id` 其他通道且本通道名称仍等于 `base_url`，优先继承同 `instance_id` 既有设备名，否则再使用 `remote_label`。
     - `delete(target_id, *, scope: Literal["endpoint", "device"] = "endpoint")`：路由 `DELETE /local/remote-peers/{target_id}` 支持查询参数 `scope`（默认 `"endpoint"` 保持兼容）；`scope == "device"` 且目标有非空 `instance_id` 时删除该 `instance_id` 下全部通道并清理所有对应 `self._client.clear(tid)`。
  5. **必跑检查**：
     - `.\.venv\Scripts\pytest.exe tests/unit`
     - `.\.venv\Scripts\mypy.exe src tests`
     - `.\.venv\Scripts\ruff.exe check .`
     - `.\.venv\Scripts\ruff.exe format --check .`

## Handoff and reception / 交接与接收

- **分配与授权**：总计划 `rev1`，分配编号 `A02-T01-r1`，执行者 `后端开发（0SGAMJSPM02DP）`，授权来源频道 `0SG9BE9AC00K9` 消息 `#40`。
- **工作区、基线和前置版本**：`D:\SourceCodes\mywork\conflua`，分支 `develop`，基线 `827d705`，无前置依赖。
- **回报位置与渠道**：更新本文件「进展与交付」章节后，通过 Conflua `message_publish` 定向回报 `@产品`，并更新名下频道任务状态。
- **接收记录**：已由 `后端开发（0SGAMJSPM02DP）` 于 2026-12-11 16:21 接收任务 `T01`（`A02-T01-r1` / 频道任务 `0SGBJ8YH402KP`），基于 `develop` @ `827d705` 开工，工作范围锁定在 `src/conflua/`、`tests/` 与本任务文档。

## Progress and submission / 进展与交付

- **进展与阻塞**：已完成 `T01`（`A02-T01-r1`）全部开发与单元测试验证，无阻塞；严格仅修改 `src/conflua/`、`tests/unit/` 与本任务文档，未触碰 `web/`、`mobile/`、`gate/`，未执行 `git commit` / `git push`。
- **交付**：
  - `src/conflua/application/dto/remote_peers.py`：`CreatePeerRequest` 新增 `has_explicit_label`，在保留默认回退行为的同时区分调用方是否显式提供 `label`。
  - `src/conflua/infrastructure/remote_access/peer_client.py`：`probe_access(..., timeout_seconds=None)` 与 `_request(..., timeout_seconds=None)` 支持按模式/调用方短超时探测（默认 LAN `3.0s`、Gate `8.0s`，其余请求 `15.0s`；支持显式传入 `2.5s`）。
  - `src/conflua/infrastructure/remote_access/store.py`：`SqliteRemoteAccessStore` 新增 `find_peer_by_endpoint`（LAN 按 `(mode, base_url)`、Gate 按 `(mode, base_url, instance_id)`）、`list_peers_by_instance`、`sync_instance_label`、`delete_peers_by_instance` 与 `delete_peer_scope`，并将 `rename_peer` 升级为非空 `instance_id` 单写事务内同步更新全部同设备通道 `label` 与 `updated_at`。
  - `src/conflua/application/remote_access/peer_service.py` & `src/conflua/interfaces/http/local_remote_peers.py`：
    - `POST /local/remote-peers`（`RemotePeerService.create_target` 改为 `async def`，保持 `201` 与 `RemotePeerTargetView`）：LAN 且 `instanceId == ""` 时以 `2.5s` 短超时非阻塞探测 `/lan/access`，离线/异常不报错继续存为 `instance_id=""`、`status="unpaired"`；同通道幂等去重并回填/同步设备名；同 `instance_id` 仅在显式传 `label` 时同步覆盖所有通道，否则继承既有设备名，首条 LAN 优先取探测到的主机名 `remote_label`。
    - `PATCH /local/remote-peers/{target_id}`：同 `instance_id` 单事务同步更新全部通道名称。
    - `DELETE /local/remote-peers/{target_id}?scope=endpoint|device`（默认 `endpoint`）：`scope=device` 时原子删除同 `instance_id` 全部通道并清理所有对应 `RemotePeerClient` 会话。
    - `GET /local/remote-peers/{target_id}/access`：使用 LAN `3.0s` / Gate `8.0s` 短超时探测，首次获知 `instance_id` 时若本通道仍为默认 `base_url` 名称，优先继承同 `instance_id` 既有设备名，其次采用 `remote_label`。
  - `tests/unit/`：更新 `test_peer_client.py` 适配异步 `create_target` 并新增短超时测试，在 `test_peer_service.py` 与 `test_local_remote_peers.py` 补充覆盖离线留存、LAN 探测、幂等去重、同 `instanceId` 名称继承/同步、单通道与整设备删除及 `scope` 校验。
- **版本和证据**：工作区基线 `develop` @ `827d705`，改动仅涉及上述 5 个 `src/conflua/` 文件、3 个 `tests/unit/` 测试文件及本任务文档。
- **检查和验收**（最后一次代码修改与格式化后全量通过）：
  - `.\.venv\Scripts\pytest.exe tests/unit`：`1007 passed in 66.57s`
  - `.\.venv\Scripts\mypy.exe src tests`：`Success: no issues found in 402 source files`
  - `.\.venv\Scripts\ruff.exe check .`：`All checks passed!`
  - `.\.venv\Scripts\ruff.exe format --check .`：`909 files already formatted`
  - `git diff --check`：通过
- **风险与未完成项**：跨端集成验证、前端与 Android 对接联调及任务状态 `done` 收口待主责（`T04`）统一审查后完成。
