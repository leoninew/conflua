# Task / 子任务 T01：backend-lan-identity-and-safe-probe

最后修改时间: 2026-12-14 17:32:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- **总意图与权威总计划**：
  - 意图：`docs/intent/20261214-lan-peer-ip-drift.md`
  - 总计划：`docs/plan/20261214-lan-peer-ip-drift.md`（方案修订 `r1`，任务 ID `T01`）
- **交付与验收**：覆盖 `A01`（LAN 探测防凭据泄露）、`A02`（添加 LAN 先识身份再按 `server_device_id` 归并）、`A03`（新设备授权入库后清理含 Gate 旧设备的失效 LAN 端点，保留纯 LAN 旧设备）、`A04`（冲突 `WARNING` 日志不含凭据）、`A06`（后端门禁与回归测试全绿）。
- **工作范围与直接依赖**：
  - 直接前置任务：无（与 `T02` 目录完全隔离，可并行）
  - 可写代码范围：
    - `src/conflua/infrastructure/remote_access/peer_client.py`
    - `src/conflua/infrastructure/remote_access/peer_store.py`
    - `src/conflua/infrastructure/remote_access/store.py`
    - `src/conflua/application/remote_access/peer_service.py`
    - `tests/unit/infrastructure/remote_access/test_peer_client.py`
    - `tests/unit/infrastructure/remote_access/test_store.py`
    - `tests/unit/application/remote_access/test_peer_service.py`
    - `tests/unit/interfaces/http/test_local_remote_peers.py`
  - 禁止触碰：`web/`、`docs/intent/`、`docs/plan/`、`migrations/`（无 schema 变更），未获授权不执行 `git commit`。
- **技术方案与检查**：
  1. `peer_client.py`：`probe_access` 在 `mode == "lan"` 且持有 `grant_token` 且有 `target.server_device_id` 时，先以 `access=False` 探测 `GET /lan/access`，核对 `_server_device_id`；若不一致记不含 token 的 `WARNING` 日志并抛 `PeerError(409, "peer_device_changed")`（绝不发 Bearer token）；匹配后再发 `access=True` 验证授权。
  2. `peer_service.py`：`prepare_target` 在 `mode == "lan"` 时先匿名探测拿到实时 `probed_server_device_id` 与 `remote_label`；若请求显式带 `server_device_id` 且不一致则记日志并抛 `409 peer_device_changed`；随后按 `(mode='lan', server_device_id=probed_server_device_id)` 匹配本地已有记录（若有 `grant_token` 则以新 `base_url` 再次 `probe_access` 校验，未授权则继续尝试 `authenticate_device` 或建草稿）。
  3. `peer_store.py` / `store.py`：
     - `upsert_peer` 在 `mode == "lan"` 且有 `effective_server_device_id` 时优先按 `(mode='lan', server_device_id)` 匹配并更新 `base_url`，保留 `target_id` 与有效自定义 `label`；
     - 新增 `reclaim_stale_lan_base_url(base_url, owner_server_device_id)`：在 `prepare_target` 授权入库或 `claim_pairing` 成功入库后，找出同 `(mode='lan', base_url)` 的其他设备记录——有其他端点（如 Gate）者删除该失效 LAN 记录并返回 `target_id` 供 `peer_service` 清理内存态；纯 LAN 设备（无其他端点）保留记录不删除。
  4. 检查入口：
     - `uv run --locked --no-sync mypy src tests`
     - `uv run --locked --no-sync ruff check .`
     - `uv run --locked --no-sync ruff format --check .`
     - `uv run --locked --no-sync pytest tests/unit/infrastructure/remote_access tests/unit/application/remote_access tests/unit/interfaces/http/test_local_remote_peers.py`
     - `uv run --locked --no-sync pytest tests/unit`

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `r1` 已登记，分配编号 `A01-T01`，执行者 `后端`（`0SHAVSRR801CK`，`antigravity/gemini-4-hydrogen`），授权依据为原频道 `0SH9GB6PG007J` `seq: 41~42`（已授权实施与运行检查，未授权 `git commit`）。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`，Git HEAD `3f0b47c`，无前置依赖。注意工作区存在未暂存文件 `web/src/domains/room/member-session.css` 与新增 `docs/` 文档，请勿回滚或修改。
- 回报位置与渠道：本文件 `Progress and submission` 章节 + 新频道 `0SHAVM3JM03TK`（`1214 局域网IP漂移治理`）回报 `用户`（`0SHAVM3KR01R2`）及同伴 `前端`（`0SHAVT0ZW02A2`）。
- 接收记录：已于 `2026-12-14 17:19:00` 由 `后端`（`0SHAVSRR801CK`）核对总计划 `r1`（`A01-T01`）、频道 `0SHAVM3JM03TK`（`seq: 1`）授权及工作区基线 `3f0b47c`（存在无关未暂存文件 `web/src/domains/room/member-session.css` 与新增 `docs/`），确认无前置依赖与范围冲突，开始实施 `T01`。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成 `T01` 全部编码、审查问题修复（`seq: 5`）、回归单元测试补充与全量后端检查，无阻塞。
- 交付：
  - `src/conflua/infrastructure/remote_access/peer_client.py`：
    - `probe_access` 在 `mode == "lan"` 且持有 `grant_token` 与 `server_device_id` 时改为两步安全探测：先匿名请求 `GET /lan/access`（`access=False`，不带 `Authorization` 头）核对 `serverDeviceId`，不匹配则立即抛 `409 peer_device_changed` 并阻断 token 发送；匹配后再发 `access=True` 校验授权；Gate 与未授权探测保持单步请求；`_server_device_id` 校验失败时记录不含任何凭据的 `WARNING` 日志（含 `target_id`、`base_url`、`expected_server_device_id`、`actual_server_device_id`）。
  - `src/conflua/infrastructure/remote_access/peer_store.py` & `src/conflua/infrastructure/remote_access/store.py`：
    - `SqlitePeerStore.upsert_peer` 在 `mode == "lan"` 且存在有效 `server_device_id` 时优先按 `(mode='lan', server_device_id)` 匹配并原地更新漂移后的 `base_url`（保留 `target_id` 与自定义名称，仅当 `label == base_url` 且无继承/远端主机名时同步更新默认 URL 标签；无绑定 `server_device_id` 的旧记录才按 `base_url` 回退匹配）。
    - 新增 `reclaim_stale_lan_base_url(base_url, owner_server_device_id)` 并经 `SqliteRemoteAccessStore` 暴露：在授权入库后清理占用同 `(mode='lan', base_url)` 的其他设备失效 LAN 端点（仅当该旧设备仍有 Gate 等其他端点时删除；纯 LAN 旧设备保留不动）。
  - `src/conflua/application/remote_access/peer_service.py`：
    - `prepare_target` 在 `mode == "lan"` 时先匿名探测拿到实时 `serverDeviceId` 与 `label`（避免被旧 IP 占位触发 `409` 死锁），校验显式传入的 `server_device_id`（不一致记 `WARNING` 并抛 `409 peer_device_changed`），再按 `(mode='lan', server_device_id)` 匹配既有记录；
    - 仅在 `existing.base_url == request.base_url`（同地址重连）时复用 `existing.grant_token` 探测；当 `existing.base_url != request.base_url`（新 IP 迁移）时不发送旧 `grant_token`，改用 `blank_target` 走 ECDSA 挑战认证（`authenticate_device`）无感签发新 grant；
    - 新 IP 认证失败或未授权时禁止在配对完成前原地覆盖/清空 `existing`，改为 `_store_draft` 返回草稿；仅在 `prepare_target` 授权/免配对入库或 `claim_pairing`（草稿与既有目标两个分支）成功入库后才更新 `base_url` 并调用 `_reclaim_stale_lan_endpoint` 清理失效 LAN 端点及 `self._client.clear(cleared_id)`。
  - 单元测试补充与更新：
    - `tests/unit/infrastructure/remote_access/test_peer_client.py`：新增 `test_lan_probe_access_verifies_device_identity_before_sending_grant_token`（覆盖 A01、A04）。
    - `tests/unit/infrastructure/remote_access/test_store.py`：新增 `test_upsert_peer_merges_lan_by_server_device_id_and_reclaims_stale_endpoints`（覆盖 A02、A03）。
    - `tests/unit/application/remote_access/test_peer_service.py`：更新 `test_prepare_draft_pairing_dedup_rename_and_scope_delete` 中新 LAN URL 草稿与配对后归并断言，补充 `test_lan_ip_drift_and_swap_merges_by_device_id_and_reclaims_gate_peers`（验证新 IP 走挑战认证且绝不发旧 token），并新增 `test_lan_new_ip_never_sends_old_token_and_preserves_existing_until_claimed`（覆盖未完成配对返回草稿且不损坏原记录）。
    - `tests/unit/interfaces/http/test_local_remote_peers.py`：新增 `test_http_lan_ip_drift_reprepares_without_409_deadlock_and_returns_409_on_stale_access`（覆盖 HTTP 端到端契约及新 IP 挑战迁移、不泄露旧 token）。
- 版本和证据：
  - 工作区基线：`3f0b47c`（未执行 `git commit`，保留工作区已有未暂存 `web/src/domains/room/member-session.css` 与 `T02` 改动未触碰）。
  - Diff 摘要（相对 `3f0b47c`，8 个后端与测试文件合计 `8 files changed, 945 insertions(+), 76 deletions(-)`）：`peer_service.py`（166 行变更）、`peer_client.py`（151 行变更）、`peer_store.py`（79 行变更）、`store.py`（+7）、`test_peer_service.py`（313 行变更）、`test_peer_client.py`（+73）、`test_store.py`（+60）、`test_local_remote_peers.py`（+172）。
- 检查和验收：
  - `uv run --locked --no-sync ruff format --check .`：通过（`1028 files already formatted`）。
  - `uv run --locked --no-sync ruff check .`：通过（`All checks passed!`）。
  - `uv run --locked --no-sync mypy src tests`：通过（`Success: no issues found in 448 source files`）。
  - `git diff --check src/ tests/`：通过（无空白/冲突标记问题）。
  - `uv run --locked --no-sync pytest tests/unit/infrastructure/remote_access tests/unit/application/remote_access tests/unit/interfaces/http/test_local_remote_peers.py`：通过（`143 passed in 5.69s`）。
  - `uv run --locked --no-sync pytest tests/unit`：通过（`1082 passed in 14.03s`）。
- 风险与未完成项：
  - 既定方案风险：已授权 LAN 端点探活改为两步探测会多 1 次本地 `GET /lan/access` RTT（局域网通常 < 5ms）；纯 LAN 旧设备被其他设备顶替 IP 后保留记录，用户在重连前误点旧记录会触发 `409 peer_device_changed`（已由 `T02` 提供明确前端提示）。
  - 尚未执行 `git commit` 与整体验证汇总（`docs/verification/` 待主责验收后补齐）。
