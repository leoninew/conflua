# Plan / 计划：lan-peer-ip-drift

最后修改时间: 2026-12-14 17:36:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261214-lan-peer-ip-drift.md`（审查状态：`Accepted`）
- 覆盖验收标准：`A01`、`A02`、`A03`、`A04`、`A05`、`A06`

## Technical decisions / 技术设计与决策

1. **LAN 两步安全探测（对应 A01、A04）**：
   - 在 `src/conflua/infrastructure/remote_access/peer_client.py` 的 `RemotePeerClient.probe_access` 中：
     - `mode == "gate"` 保持单次请求逻辑不变（Gate 由 `X-Conflua-Device` 路由且域名固定）。
     - `mode == "lan"`：
       1. 若目标同时存在 `grant_token` 且有 `expected = target.server_device_id`（或 `probe_access` 处于已保存端点探测），**第一步**先发 `access=False` 的 `GET /lan/access`，解析 `probed_id = _server_device_id(body, target.server_device_id, ...)`；若不匹配，记录不含凭据的 `WARNING` 日志后直接抛出 `PeerError(409, "peer_device_changed")`，绝不发出 `Authorization: Bearer`。
       2. 若 `target.grant_token` 存在且第一步 `serverDeviceId` 校验通过，**第二步**再发 `access=True` 的 `GET /lan/access`（携带 `Authorization: Bearer <grant_token>`）并再次核对 `_server_device_id`，获取真实的 `authorized` / `unpaired` 状态与 `remote_label`。
       3. 若 `target.grant_token` 为空（例如匿名探测新地址或尚未授权端点），只需一步 `access=False` 请求即可得到 `(state, serverDeviceId, label)`。
   - 在 `_server_device_id`（或 `probe_access` / `prepare_target` 统一辅助）检测到 `expected and value != expected` 时记录结构化 `WARNING` 日志：`target_id`、`base_url`、`expected_server_device_id`、`actual_server_device_id`（严禁输出 token / header）。

2. **添加/重连 LAN 地址按 `server_device_id` 归并（对应 A02）**：
   - 在 `src/conflua/application/remote_access/peer_service.py` 的 `RemotePeerService.prepare_target` 中：
     - `mode == "gate"` 沿用既有 `(mode, base_url, server_device_id)` 匹配逻辑。
     - `mode == "lan"`：
       1. 先构造不带 `grant_token`、不带旧记录 `server_device_id` 的临时探测目标（仅在请求显式传入 `request.server_device_id` 时用于最终一致性校验），调用 `probe_access` 匿名探测拿到实时 `probed_server_device_id` 与 `remote_label`。
       2. 若 `request.server_device_id` 非空且与 `probed_server_device_id` 不一致，记 `WARNING` 日志并抛出 `PeerError(409, "peer_device_changed")`。
       3. 按 `(mode='lan', server_device_id=probed_server_device_id)` 查找本地已有 LAN 记录 `existing`：
          - 若命中且 `existing.base_url == request.base_url`（同地址重连）且 `existing.grant_token` 非空：复用 `existing` 再次 `probe_access` 验证该 token 是否依然 `authorized`（若返回 `unpaired` 则转为 `revoked` 并继续尝试 `authenticate_device` 免配对恢复）。
          - 若命中但 `existing.base_url != request.base_url`（新 IP 迁移）：**绝不向未验证的新 IP 发送旧 `grant_token`**，直接用匿名目标尝试 `authenticate_device`（ECDSA 挑战认证）无感签发新 grant 并迁移 `base_url`；若未授权/认证失败，不原地覆写或清空 `existing`，而是创建草稿进入配对流程，待 `claim_pairing` 校验通过后再原子迁移 `base_url` 与新 grant。
          - 若未命中（含该设备仅有 Gate 记录的情况）：走 `authenticate_device` 免配对认证，失败则创建草稿进入配对流程。
   - 在 `src/conflua/infrastructure/remote_access/peer_store.py` 的 `RemotePeerStore.upsert_peer` 中：
     - `mode == "lan"` 时：若 `effective_server_device_id` 非空，**优先按 `mode='lan' AND server_device_id=?`** 查找已有记录；命中时更新其 `base_url = request.base_url`（以及符合既有规则的 `label` / `updated_at`），保持 `target_id` 不变；仅当 `effective_server_device_id` 为空时才回退按 `mode='lan' AND base_url=?` 匹配。

3. **旧 IP 冲突端点清理策略（对应 A03）**：
   - 新增存储层方法（例如 `reclaim_stale_lan_base_url(base_url: str, *, owner_server_device_id: str) -> list[str]`，由 `RemotePeerStore` 封装并经 `RemoteAccessStore` 暴露），**仅在 `prepare_target` 授权入库成功或 `claim_pairing` 成功入库之后调用**（配对草稿阶段、失败或取消时绝不触发）：
     - 查找所有 `mode='lan' AND base_url=? AND server_device_id != ?` 的旧记录；
     - 对每条旧记录检查同 `server_device_id` 是否还存在其他端点（如 `mode='gate'` 记录）：
       - **存在其他端点**：删除该已失效的旧 LAN 记录，返回被删 `target_id` 列表供 `RemotePeerService` 清理 `self._client.clear(cleared_id)`；
       - **纯 LAN（无其他端点）**：保留该旧记录不动，防止设备从列表凭空消失。
   - 无需数据库 schema 迁移（`REMOTE_ACCESS_SCHEMA_VERSION` 保持 `2`）。

4. **前端 `peer_device_changed` 错误透传与文案（对应 A05）**：
   - 更新 `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts` 中的 `errors.peer_device_changed` 文案，明确表达“该地址对应的设备已变化（如局域网 IP 变化），请使用新地址重新添加或改用其他可用连接”。
   - 在 `web/src/domains/remote/connectionsError.ts` 抽取小辅助函数（如 `describePeerAccessError(caught, deviceLabel)`）：
     - 若为 `ApiClientError` 且 `code === "peer_device_changed"`，返回 `{ key: "errors.peer_device_changed" }`（或 `describeApiError(caught, ...)`）；
     - 其余网络/超时/离线异常仍沿用 `buildUnreachableToastMessage(deviceLabel)`。
   - 在 `web/src/domains/remote/DesktopPeerSwitcher.vue`（`connect`）与 `web/src/domains/settings/useLocalPeerDevices.ts`（`switchDevice`）的 `catch (caught)` 中接入该辅助函数，确保用户点击失效 LAN 端点时看到明确原因而非泛化“无法连接设备”。

## Implementation steps / 实施步骤

1. **执行 `T01`（后端，可与 `T02` 并行）**：
   - 修改 `src/conflua/infrastructure/remote_access/peer_client.py`、`peer_store.py`、`store.py` 与 `src/conflua/application/remote_access/peer_service.py`；
   - 补充/更新 `tests/unit/infrastructure/remote_access/test_peer_client.py`、`test_store.py`、`tests/unit/application/remote_access/test_peer_service.py` 与 `tests/unit/interfaces/http/test_local_remote_peers.py`；
   - 运行后端 `mypy`、`ruff`、`pytest`。
2. **执行 `T02`（前端，可与 `T01` 并行）**：
   - 修改 `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`、`web/src/domains/remote/connectionsError.ts`、`web/src/domains/remote/DesktopPeerSwitcher.vue`、`web/src/domains/settings/useLocalPeerDevices.ts`；
   - 补充/更新 `web/tests/domains/remote/connectionsError.test.ts`、`web/tests/domains/settings/useLocalPeerDevices.test.ts`（及必要时的 switcher 测试）；
   - 运行前端 `format`、`lint`、`typecheck`、`vitest`、`build`。
3. **主责集成与整体验证**：
   - 审查 `T01` 与 `T02` 真实 diff，确认零越界、无重复逻辑且满足 `A01`–`A06`；
   - 运行全量前后端检查与测试，创建并完善 `docs/verification/20261214-lan-peer-ip-drift.md`。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：`r1` ｜ 协调根 `D:/SourceCodes/mywork/conflua` ｜ 规划主责 `产品`（`0SH9J7YK002RN`，原频道 `0SH9GB6PG007J`），实施频道 `0SHAVM3JM03TK`（`1214 局域网IP漂移治理`，用户 `0SHAVM3KR01R2`）
- 阶段授权：频道 `0SH9GB6PG007J` `seq: 39` 授权记录与拆分；`seq: 41~42` 授权新开频道 `0SHAVM3JM03TK` 拉起 `后端`（`0SHAVSRR801CK`）与 `前端`（`0SHAVT0ZW02A2`）实施 `T01` / `T02`（均未授权自动 `git commit`）。

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01 | `docs/task/20261214-lan-peer-ip-drift/T01-backend-lan-identity-and-safe-probe.md` | 无（基于 `3f0b47c`） | 后端 LAN 匿名探测、按设备 ID 归并迁移、旧 IP 冲突清理、冲突日志与单测（A01、A02、A03、A04、A06） |
| T02 | `docs/task/20261214-lan-peer-ip-drift/T02-web-peer-device-changed-feedback.md` | 无（基于 `3f0b47c`，复用既有错误码 `peer_device_changed`） | 前端文案优化、切换器与连接管理错误透传及单测（A05、A06） |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 后端（`0SHAVSRR801CK`，频道 `0SHAVM3JM03TK`） | `A01-T01` | `3f0b47c` + 工作区变更（`src/conflua/` & `tests/unit/`，8 文件） | 二轮终审通过（`seq: 5` 提出 2 项安全/防覆写问题，已于 `seq: 6` 修复并补测通过） |
| T02 | accepted | 前端（`0SHAVT0ZW02A2`，频道 `0SHAVM3JM03TK`） | `A01-T02` | `3f0b47c` + 工作区变更（`web/`，8 文件） | 首轮审查通过（`seq: 5`），无阻塞 |

- 集成顺序与责任：`T01`（仅改 `src/conflua/` 与 `tests/`）与 `T02`（仅改 `web/`）目录完全隔离，可并行执行；注：工作区当前存在一处与本变更无关的未暂存样式改动 `web/src/domains/room/member-session.css`，双方请勿回滚或覆盖它。交付后在新频道由用户转交/协调整体验证或返回主责验收。
- 分配历史：
  - `2026-12-14 17:16:00`：`T01` 分配给 `后端`（`0SHAVSRR801CK`，`A01-T01`），`T02` 分配给 `前端`（`0SHAVT0ZW02A2`，`A01-T02`），依据频道 `0SH9GB6PG007J` `seq: 41~42`，通过可复制 Handoff 提示词由用户在新频道 `0SHAVM3JM03TK` 触发。

## Checks and review / 检查与审查记录

- **后端检查入口**：
  - `uv run --locked --no-sync mypy src tests`
  - `uv run --locked --no-sync ruff check .`
  - `uv run --locked --no-sync ruff format --check .`
  - `uv run --locked --no-sync pytest tests/unit/infrastructure/remote_access tests/unit/application/remote_access tests/unit/interfaces/http/test_local_remote_peers.py`
  - `uv run --locked --no-sync pytest tests/unit`
- **前端检查入口**（`web/`）：
  - `corepack.cmd pnpm format`
  - `corepack.cmd pnpm lint`
  - `corepack.cmd pnpm typecheck`
  - `corepack.cmd pnpm test -- --reporter=default --silent=false --no-color`
  - `corepack.cmd pnpm build`
- **审查结论**：`T01`、`T02` 均已验收通过，整体验证记录见 `docs/verification/20261214-lan-peer-ip-drift.md`（待用户终审与授权提交）。
