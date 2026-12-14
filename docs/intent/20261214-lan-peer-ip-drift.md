# Intent / 意图：lan-peer-ip-drift

最后修改时间: 2026-12-14 17:16:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景与问题**：同一局域网（含 DHCP 轮换、虚拟网卡、VPN 如 `10.126.126.x`）内多台设备上下线时，IP 地址容易互相替换。此前 LAN 模式在 `RemotePeerService.prepare_target` 与 `RemotePeerStore.upsert_peer` 中以易变的 `(mode='lan', base_url)` 作为设备匹配键，导致：
  1. 添加当前运行在旧 IP 上的另一台设备时，因命中旧记录并携带旧 `server_device_id` 探测，直接返回 `409 peer_device_changed` 死锁，无法完成添加；
  2. 两台设备互换 IP 时，双方均卡死在 `409`，必须手动删除旧记录；
  3. 探测 `GET /lan/access`（`RemotePeerClient.probe_access`）在未校验对端 `serverDeviceId` 前就携带 `Authorization: Bearer <grant_token>`，存在 IP 被第三方接管时泄露旧 `grant_token` 的安全隐患；
  4. 日志中对 `peer_device_changed` 未记录不含凭据的诊断信息，前端切换旧 LAN 端点时也将 `409 peer_device_changed` 吞掉为泛化的“无法连接设备”。
- **目标**：
  1. 彻底以稳定的 `server_device_id` 作为设备实体标识，将 LAN `base_url` 视为可更新、可失效的访问端点；
  2. 在不引入 mDNS / Gate 依赖的前提下，优雅处理纯 LAN 设备与混合（LAN + Gate）设备的 IP 漂移和互换，消除添加死锁与设备意外丢失；
  3. 加固 LAN 探测流程，确保绝不向错误设备发送旧 `grant_token`；
  4. 补齐不含凭据的后端冲突日志与前端明确错误提示。

## Scope / 范围

- **纳入本轮范围（阶段 1 最小闭环 + 安全加固）**：
  - 后端 LAN 匿名探测（先核对 `serverDeviceId` 再发送 `grant_token`）；
  - 后端 `prepare_target` / `upsert_peer` / `claim_pairing` 按 `(mode='lan', server_device_id)` 归并并原地更新漂移后的 `base_url`；
  - 新设备完成认证/配对入库时，对原占用同 `(mode='lan', base_url)` 的旧设备按“有 Gate 则移除失效 LAN 端点，纯 LAN 则保留设备记录”策略处理；
  - 后端 `peer_device_changed` 冲突打不含 token 的结构化 `WARNING` 日志；
  - 前端 `peer_device_changed` 中英文提示文案优化，以及切换旧 LAN 端点时准确展示该错误而非泛化离线提示；
  - 对应后端 pytest 与前端 Vitest 单元测试。
- **明确排除（不做）**：
  - 不做 mDNS / `.local` 自动发现与后台广播（跨子网/VPN/Windows 多网卡不可靠，引入外部依赖成本高）；
  - 不做经 Gate 交换 LAN 候选地址（纯局域网设备不一定有 Gate 连接）；
  - 不修改 `remote_access.db` 表结构（现有 `remote_peer_targets` 表主键为 `target_id`，本就无 `(mode, base_url)` 唯一约束）。

## Acceptance criteria / 验收标准

- **A01（LAN 探测防凭据泄露）**：对已保存的 LAN 目标执行 `probe_access` / `check_access` 时，先匿名请求 `GET /lan/access`（不带 `Authorization` 头）获取 `serverDeviceId`；若与已保存 `server_device_id` 不一致，立即抛出 `409 peer_device_changed` 且全程不发送旧 `grant_token`；仅当一致且本地持有 `grant_token` 时再发起带 Bearer token 的授权校验。
- **A02（添加 LAN 地址先识身份再归并，消除 409 死锁）**：调用 `POST /local/remote-peers/prepare` 添加局域网地址（未显式指定 `serverDeviceId`）时，先匿名探测获取实时 `serverDeviceId` 与 `label`，再按 `(mode='lan', server_device_id)` 匹配本地记录：
  - 若同设备换了新 IP：认证/验证通过后原地更新该记录的 `base_url`（保留 `target_id` 与自定义名称），不产生重复 LAN 记录；
  - 若该设备已有 Gate 记录、首次添加 LAN：新建 LAN 端点并复用已有设备信任（密钥免配对或常规配对）归并到同一设备组；
  - 若请求显式传入了 `serverDeviceId` 且与实时探测不一致，仍返回 `409 peer_device_changed`。
- **A03（旧 IP 占用冲突的安全清理与纯 LAN 保留）**：仅当新设备通过密钥认证或 `claim_pairing` 完成授权入库时处理原占用同 `(mode='lan', base_url)` 的其他设备记录（配对未完成或失败时不破坏旧记录）：
  - 若旧设备同时存在其他端点（如 Gate 端点）：自动删除该已失效的旧 LAN 端点并清理对应内存态，保留旧设备的 Gate 端点与信任；
  - 若旧设备为纯 LAN（无其他端点）：保留该旧设备记录（避免设备从列表凭空消失）；后续用户以该旧设备的新 IP 重新添加时，按 `server_device_id` 命中并原地更新 `base_url`。
- **A04（冲突日志可观测性）**：触发 `peer_device_changed` 时，后端记录一条 `WARNING` 日志，包含 `target_id`（若有）、`base_url`、`expected_server_device_id` 与 `actual_server_device_id`，且不包含任何 `grant_token` 或密钥信息。
- **A05（前端明确提示与 Gate 通道可用）**：用户在设备切换器（`DesktopPeerSwitcher.vue`）或连接管理（`useLocalPeerDevices.ts`）中点击一个发生 IP 漂移的旧 LAN 端点时，展示清晰的 `errors.peer_device_changed` 提示（说明地址对应设备已变化、可输入新地址重新添加或改用其他可用连接），不再吞掉为泛化的“无法连接设备”；若同设备有 Gate 端点，仍可正常通过 Gate 连接。
- **A06（回归与质量门禁）**：后端 `mypy`、`ruff`、`pytest tests/unit` 与前端 `format`、`lint`、`typecheck`、`vitest` 全部通过，现有 Gate 行为与非冲突 LAN 行为零回归。

## Workload and decomposition / 工作量与拆分

- 本变更横跨后端 Python（`src/conflua/` + `tests/`）与前端 Vue/TypeScript（`web/`），两者共享已稳定的 HTTP 错误码 `409 peer_device_changed`，**无任何代码文件重叠、无硬代码阻塞依赖**。
- 拆分为 2 个可并行实施的子任务：
  - `T01`（后端）：LAN 匿名探测防凭据泄露、按 `server_device_id` 归并/迁移与旧 IP 冲突清理、冲突日志及单测（对应 A01–A04、A06）。
  - `T02`（前端）：`peer_device_changed` 文案优化、切换器与连接管理错误透传及单测（对应 A05、A06）。

## Questions and decisions / 未决问题与决定

- **D01（放弃 mDNS 与 Gate 同步 LAN 候选）**：已在频道 `0SH9GB6PG007J`（`seq: 35~38`）与用户达成一致——mDNS 在 VPN/虚拟网卡/Windows 多网卡下不可靠，且纯局域网设备不一定有 Gate 连接，收敛为阶段 1 最小闭环。
- **D02（纯 LAN 旧设备不静默删除）**：已在频道 `0SH9GB6PG007J`（`seq: 36, 38`）确认——当旧 IP 被新设备接管时，含 Gate 的旧设备清理其失效 LAN 端点，纯 LAN 旧设备保留记录待新 IP 重连归并。
- 当前无阻塞范围或验收的未决问题。

## Risks and review / 风险与审查记录

- **风险 1**：LAN 匿名探测改为两步（先无凭据确认 `serverDeviceId`，匹配后再带 token 验权）在正常已授权 LAN 探活时会多 1 次本地局域网 RTT（通常 < 5ms）；可接受，且换来彻底消除向第三方泄露 `grant_token` 的安全收益。
- **风险 2**：若纯 LAN 旧设备保留记录期间，用户误点旧记录会触发 `409 peer_device_changed`，由 `T02` 提供清晰提示引导用户用新 IP 重新添加（归并更新 `base_url`）或移除旧记录。
- **授权记录**：频道 `0SH9GB6PG007J` `seq: 39` 授权记录与拆分；`seq: 41~42` 授权新开频道 `0SHAVM3JM03TK`（`1214 局域网IP漂移治理`）拉起 2 名 `antigravity + gemini-4-hydrogen` 成员并提供 Handoff 提示词推进实施。
