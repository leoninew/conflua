# Plan / 计划：device-identity-and-pairing

最后修改时间: 2026-12-12 21:51:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261212-device-identity-and-pairing.md`（`Accepted`）
- 覆盖验收编号：`A01`–`A07`
- 基线分支与提交：`develop` @ `9372f22`

## Technical decisions / 技术设计与决策

### 1. 统一密码学与编码契约（Python / Go / Android 跨端对齐）

- **算法**：`ecdsa-p256`（NIST P-256 / `secp256r1` + `SHA256withECDSA`）。
- **公钥编码**：标准 X.509 `SubjectPublicKeyInfo`（SPKI）DER 字节流，使用 **无填充 base64url**（`urlsafe_b64encode(...).rstrip("=")`）。
- **私钥编码（仅 PC 本地文件）**：标准 PKCS#8 DER 字节流，无填充 base64url，仅存于 `~/.conflua/device.json`（POSIX `0600`），严禁写入日志、API 响应或 `preferences.json`。Android 端私钥存于 Android Keystore（不可导出），JVM 单测可注入内存/文件测试 Provider。
- **签名编码**：标准 ASN.1 DER 编码的 ECDSA 签名，使用无填充 base64url（Java `Signature.getInstance("SHA256withECDSA")` 与 Python `ec.ECDSA(hashes.SHA256())` 原生一致）。
- **设备指纹（`fingerprint`）**：`SHA-256(spki_der_bytes).hexdigest()[:16]`（有设备公钥时优先使用公钥指纹，稳定可核验）。
- **发起方 `clientDeviceId` 格式**：满足正则 `^[a-zA-Z0-9_-]{4,64}$`（PC 端复用自身 `deviceId`；Android 端生成 `and-<16位随机字符>` 持久化于设备存储，不随 Origin 变化）。
- **全仓设备术语统一（方案 B）**：全仓四端将 `instanceId`/`instance_id` → `serverDeviceId`/`server_device_id`、`?instance=` → `?device=`、`X-Conflua-Instance` → `X-Conflua-Device`、`instanceSecret`/`hasInstanceSecret` → `deviceSecret`/`hasDeviceSecret`，错误码统一为 `device_not_found`、`device_offline`、`invalid_device_routing`、`missing_server_device_id`、`peer_device_changed`。

### 2. 域分离规范签名串（防跨场景重放）

- **配对公钥所有权证明（`clientProof`）**：
  ```text
  conflua-device-pair-v1\n{serverDeviceId}\n{accessMode}\n{clientDeviceId}\n{issuedAt}
  ```
  - `serverDeviceId`：目标 PC 的 `serverDeviceId`（即其 `deviceId`；LAN 首次未知目标时允许传空字符串 `""`，仅要求 `accessMode == "lan"`；已探知时必须传实际值）。
  - `accessMode`：`"lan"` 或 `"gate"`。
  - `issuedAt`：RFC3339 UTC 字符串（如 `2026-12-12T11:45:00Z`），目标 PC 校验时间偏移在 `±300s`（5 分钟）内。
- **跨通道无感换证签名（`signature`）**：
  ```text
  conflua-device-auth-v1\n{challengeId}\n{nonce}\n{serverDeviceId}\n{accessMode}\n{clientDeviceId}
  ```
  - `challengeId`：目标 PC 生成的 `chl_<urlsafe>`。
  - `nonce`：目标 PC 生成的 32 字节 base64url 随机数。
  - `serverDeviceId`：目标 PC 的 `serverDeviceId`（非空）。
  - `accessMode`：本次申请会话的目标通道（`"lan"` 或 `"gate"`）。
  - 挑战有效期 `30s`，内存中按 `challengeId` 存放，验证一次（无论成功失败）立即作废。

### 3. PC 独立设备档案 `~/.conflua/device.json`

- 路径：`user_root / "device.json"`（正式环境 `~/.conflua/device.json`，`CONFLUA_PROFILE=dev` 为 `data/device.json`）。
- 权限：POSIX `0600`，原子写入（临时文件 + `fsync` + `os.replace`）。
- 结构：
  ```json
  {
    "version": 1,
    "deviceId": "workpc-a3k9m2x7",
    "deviceSecret": "<32-byte-urlsafe>",
    "keyAlgorithm": "ecdsa-p256",
    "publicKey": "<base64url-spki-der>",
    "privateKey": "<base64url-pkcs8-der>",
    "createdAt": "2026-12-12T11:45:00Z",
    "updatedAt": "2026-12-12T11:45:00Z"
  }
  ```
- **唯一真源（不做旧配置兼容迁移）**：
  - `DeviceIdentityStore` 仅读写 `device.json`，不依赖 `FilePreferencesStore`，不做从旧 `preferences.json` 迁移；
  - `StoredRemoteAccessPreferences` 移除 `instance_id` / `instance_secret` 字段，`SqliteRemoteAccessStore` 直接以 `DeviceIdentityStore` 作为身份唯一来源；
  - `pyproject.toml` 显式增加 `"cryptography>=44"` 依赖。

### 4. 目标 PC SQLite 信任与授权模型（`remote_access.db`）

- 新增表 `remote_trusted_devices`：
  ```sql
  CREATE TABLE IF NOT EXISTS remote_trusted_devices (
      client_device_id TEXT PRIMARY KEY,
      server_device_id TEXT NOT NULL,
      device_label TEXT NOT NULL,
      key_algorithm TEXT NOT NULL DEFAULT 'ecdsa-p256',
      public_key TEXT NOT NULL,
      fingerprint TEXT NOT NULL,
      created_at TEXT NOT NULL,
      last_seen_at TEXT,
      revoked_at TEXT
  );
  ```
- `remote_device_grants` 直接在建表 Schema 中包含 `access_mode` 与可空列 `client_device_id TEXT`（不做旧库 `ALTER TABLE` 在线迁列兼容）。
- **审批与换证规则**：
  - 配对请求携带 `clientDeviceId` + `clientPublicKey` + `clientProof` + `clientProofIssuedAt` 时，目标 PC 必须先校验 `clientKeyAlgorithm == "ecdsa-p256"`、时间窗口与签名，非法证明直接拒绝注册配对。
  - 批准带有效设备身份的配对时：upsert `remote_trusted_devices`（更新公钥/名称并清除 `revoked_at`），再创建一条带 `client_device_id` 的当前通道 grant。
  - 无感换证验签通过时：仅当 `remote_trusted_devices` 中该 `client_device_id` 存在、属于当前 `server_device_id` 且 `revoked_at IS NULL` 时，生成一条新的对应 `access_mode` grant（关联同一 `client_device_id`）并更新 `last_seen_at`。
- **全通道联动撤销（单入口）**：
  - `revoke_grant(grant_id)`：若该 grant 关联了 `client_device_id`，同时将 `remote_trusted_devices.revoked_at` 置为当前时间，并撤销该 `client_device_id` 名下全部未撤销的 `lan` + `gate` grants，逐一触发 LAN WS 断开与 Gate `FrameGrantRevoked` 断流；不额外暴露未使用的冗余 RPC。
- **Snapshot 契约（`RemoteAccessSnapshot` / `snapshot_to_bridge_dict`）**：
  - `grants` 每项固定下发 `clientDeviceId: string | null`（前端严格校验，不做旧后端省略字段兼容）；
  - 前端授权列表按 `clientDeviceId`（非空时）聚合同设备的多条 `lan` / `gate` grant 为一条设备卡片展示活跃通道徽章，点击撤销调用 `revoke_grant` 触发整设备全通道撤销；纯浏览器 H5 记录（`clientDeviceId === null`）逐条展示。

### 5. HTTP 与 Gate 隧道协议扩展

- **新增错误码**（Gate `gate/protocol/v1/errors.go` + LAN `lan_gate.py` 保持一致）：
  - `401 device_not_trusted`：发起设备未在目标 PC 信任列表或已撤销。
  - `401 invalid_device_signature`：设备签名校验失败或挑战不匹配。
  - `410 auth_challenge_expired`：挑战已过期或已使用。
  - `400 invalid_device_auth`：请求体格式、字段长度或参数非法。
- **配对创建接口扩展**（`POST /lan/pairing` 与 `POST /gate/pairing`，所有新字段均为可选）：
  ```json
  {
    "deviceLabel": "Android App",
    "clientDeviceId": "and-9f8e7d6c5b4a3210",
    "clientKeyAlgorithm": "ecdsa-p256",
    "clientPublicKey": "<base64url-spki-der>",
    "clientProof": "<base64url-asn1-der-sig>",
    "clientProofIssuedAt": "2026-12-12T11:45:00Z"
  }
  ```
- **无感换证接口**（`POST /{lan|gate}/auth/challenge` 与 `POST /{lan|gate}/auth/exchange`）：
  - `POST /{lan|gate}/auth/challenge`（Gate 需带 `X-Conflua-Device`，均校验 Origin 与 IP 限流）
    - Request: `{"clientDeviceId": "..."}`
    - Response `200`: `{"challengeId": "chl_...", "nonce": "...", "serverDeviceId": "...", "expiresAt": "2026-12-12T11:45:30Z"}`
  - `POST /{lan|gate}/auth/exchange`（Gate 需带 `X-Conflua-Device`，均校验 Origin）
    - Request: `{"challengeId": "chl_...", "clientDeviceId": "...", "signature": "..."}`
    - Response `200`：
      - 浏览器/WebView 模式：写 `HttpOnly` Cookie（LAN 写 `conflua_lan_grant`，Gate 写 `conflua_grant_<serverDeviceId>`），返回 `{"status": "authorized", "serverDeviceId": "...", "grantId": "..."}`；
      - PC 客户端 LAN 模式带 `X-Conflua-Claim-Format: token`：额外返回 `"grantToken": "<raw>"`。
      - PC 客户端 Gate 模式：从 `Set-Cookie: conflua_grant_<serverDeviceId>` 提取 Token 存入 `remote_peer_targets`（与 `claim_pairing` 保持一致）。
- **Gate 隧道新增控制帧**（`gate/protocol/v1/frames.go` 与 `src/conflua/infrastructure/remote_access/protocol.py` 严格一一对应）：
  - `16`：`FrameDeviceAuthChallenge`（Gate → PC）：`{"requestId", "clientDeviceId", "accessMode"}`
  - `17`：`FrameDeviceAuthChallengeResult`（PC → Gate）：`{"requestId", "ok", "errorCode"?, "challengeId"?, "nonce"?, "serverDeviceId"?, "expiresAt"?}`
  - `18`：`FrameDeviceAuthExchange`（Gate → PC）：`{"requestId", "challengeId", "clientDeviceId", "signature", "accessMode"}`
  - `19`：`FrameDeviceAuthExchangeResult`（PC → Gate）：`{"requestId", "ok", "errorCode"?, "grantId"?, "deviceToken"?, "serverDeviceId"?}`
  - `PairRequestPayload`（帧 `10`）新增可选字段：`clientDeviceId`, `clientKeyAlgorithm`, `clientPublicKey`, `clientProof`, `clientProofIssuedAt`（全部 `omitempty`）。

### 6. Android 原生桥接扩展（`ShellActions` `apiVersion: 6`）

- 新增 `DeviceIdentityStore.java`：持久化 `clientDeviceId`（`and-<16 hex/alnum>`）与 Android Keystore ECDSA P-256 密钥对（alias `conflua_device_identity_p256`），提供可注入 `KeyProvider` 以便 JVM JUnit 测试。
- `ShellActions` 新增两个领域受限方法（绝不暴露私钥，绝不提供任意字节签名）：
  1. `getDeviceIdentity()` → 返回 JSON：`{"deviceId", "keyAlgorithm": "ecdsa-p256", "publicKey"}`
  2. `signDevicePairingProof(serverDeviceId, accessMode, issuedAt)` → 仅按 `conflua-device-pair-v1` 规范串签名，返回 JSON：`{"deviceId", "keyAlgorithm": "ecdsa-p256", "publicKey", "issuedAt", "signature"}`
  3. `signDeviceAuthChallenge(challengeId, nonce, serverDeviceId, accessMode)` → 仅按 `conflua-device-auth-v1` 规范串签名，返回 JSON：`{"deviceId", "signature"}`
- 路由守卫与配对流程：
  - `verifyRemoteAccess` 在收到 `unpaired` 或 `revoked` 且当前运行于 Android 壳时，先调用一次 `attemptSilentDeviceAuth(serverDeviceId)`（`challenge → 原生签名 → exchange`）；
  - 成功则写入 Cookie、同步 Android endpoint `authState = "authorized"` 并直接进入聊天室；
  - 返回 `401 / 404 / 405 / 网络错误` 则静默降级进入 `/remote/pair`，配对提交时自动附带 `signDevicePairingProof` 产生的设备身份字段。

## Implementation steps / 实施步骤

1. **`T2`（Lead）**：完成本文档与意图文档，锁定跨端契约（已完成）。
2. **`T3`（Python 后端）**：实现 `device_identity.py`（`~/.conflua/device.json` 存储、旧偏好迁移、ECDSA P-256 密钥/签名/验签/指纹）、`pyproject.toml` 声明 `cryptography`、接入 `SqliteRemoteAccessStore` 与 `bootstrap/remote_access.py`，补齐单测。
3. **`T4`（Python 后端，依赖 `T3`）**：实现 `remote_trusted_devices` 表、配对证明校验、设备级审批与全通道联动撤销、`LanAccessAsgiGate` 与 `RemoteAccessTunnelClient` 的无感换证端点/帧处理、`RemotePeerClient` / `RemotePeerService` PC↔PC 自动无感换证与全量单测。
4. **`T5`（Go Gate，与 `T3`/`T4` 并行）**：扩展 `gate/protocol/v1` 帧与错误码、`registry.TunnelSession` 的 `RequestDeviceAuthChallenge` / `RequestDeviceAuthExchange`、`pairing.Broker` 透传设备字段并实现 `HandleDeviceAuthChallenge` / `HandleDeviceAuthExchange`、`server.go` 路由挂载与 Go 全量单测/集成测试。
5. **`T6`（Web 前端，与 `T3`–`T5` 并行）**：更新 `capacitorShell.ts`（v6 桥接封装）、`pairingApi.ts`（配对附带设备身份 + `attemptSilentDeviceAuth`）、`remoteSession.ts` / `router/index.ts`（进入 `/remote/pair` 前无感换证）、`remoteAccessBridge.ts` 与授权管理卡片（按 `clientDeviceId` 聚合展示与全通道撤销）及 Vitest 单测。
6. **`T7`（Android 原生，与 `T3`–`T6` 并行）**：实现 `DeviceIdentityStore.java`、升级 `MainActivity.ShellActions` 至 `apiVersion = 6`、同步同设备已授权感知并在 `mobile/android` 补齐 Gradle JUnit 单测。
7. **`T8`（Lead）**：基于真实 `git diff` 审查全部子任务，修平集成毛刺，独立跑通四端全量质量门禁，更新 `help/content/guide/remote-access.md` 与 `docs/verification/20261212-device-identity-and-pairing.md`。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：`rev1` / `D:/SourceCodes/mywork/conflua` / `产品（0SGNH0R7M00FK）`
- 阶段授权：频道 `0SGDGK0RM03ZH` `messageSeq: 12`（`采纳分析，记录任务，/lead 推进实现`）

| 频道任务 | 范围 | 直接前置依赖 | 验收归属 |
| --- | --- | --- | --- |
| T2（`0SGQ9T68G0149`） | Intent & Plan 跨端契约 | 无 | A01–A07 契约基线 |
| T3（`0SGQ9V5ZM00QS`） | `pyproject.toml`、`src/conflua/infrastructure/remote_access/device_identity.py`、`store.py`、`bootstrap/remote_access.py`、`tests/unit/test_device_identity.py` 等 | T2 | A01 |
| T4（`0SGQ9W0XM02HW`） | `src/conflua/application/dto/remote_access.py`、`application/remote_access/service.py`、`peer_service.py`、`infrastructure/remote_access/{lan_gate,protocol,tunnel,peer_client,store}.py`、`interfaces/http/local_remote_access.py`、`tests/unit/` | T3 | A02, A03, A05 |
| T5（`0SGQ9X2QR03GP`） | `gate/protocol/v1/`、`gate/internal/{pairing,registry,server}/` | T2 | A02, A03, A04, A05 |
| T6（`0SGQ9XYE003TW`） | `web/src/services/{capacitorShell,pairingApi,remoteAccessBridge}.ts`、`web/src/stores/remoteSession.ts`、`web/src/router/index.ts`、`web/src/domains/settings/`、`web/src/i18n/`、`web/tests/` | T2 | A04, A06 |
| T7（`0SGQ9YPVG0267`） | `mobile/android/app/src/main/java/cn/preflite/conflua/{DeviceIdentityStore,MainActivity,ServerProfiles}.java`、`mobile/android/app/src/test/` | T2 | A04 |
| T8（`0SGQ9ZDR402V2`） | 全栈 diff 审查、集成联调、门禁验证、`help/content/guide/remote-access.md`、`docs/verification/20261212-device-identity-and-pairing.md` | T4, T5, T6, T7 | A07 |

- 共享写入边界约定：
  - Python 后端（T3/T4）仅改 `src/`、`tests/`、`pyproject.toml`；
  - Go Gate（T5）仅改 `gate/`；
  - Web 前端（T6）仅改 `web/`；
  - Android 原生（T7）仅改 `mobile/`；
  - 四条模块目录完全隔离，零文件冲突，可全并行推进。

## Checks and review / 检查与审查记录

- Python 门禁：`pytest tests/unit`、`mypy src tests`、`ruff check .`、`ruff format --check .`
- Go Gate 门禁：`go test ./...`（在 `gate/` 目录）
- Web 门禁：`pnpm --dir web typecheck`、`pnpm --dir web lint`、`pnpm --dir web format`、`pnpm --dir web test`
- Android 门禁：`.\gradlew.bat testDebugUnitTest --rerun-tasks assembleDebug`（在 `mobile/android/` 目录）
- 仓库检查：`git diff --check`
