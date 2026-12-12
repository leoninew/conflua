# Intent / 意图：device-identity-and-pairing

最后修改时间: 2026-12-12 21:51:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景与痛点**：
  1. PC 端当前把本机设备身份（`instanceId`、`instanceSecret`）嵌在 `~/.conflua/preferences.json` 的 `remoteAccess` 字段里，与主题、语言、代理、模型等普通偏好混存；应用重置偏好、手工改坏或跨机复制偏好文件时容易冲掉本机身份，导致重装/配置迁移后所有已配对设备失效。
  2. 当前设备配对与授权按通讯通道（`lan` / `gate`）强绑定，发起方没有持久化设备密钥身份；同一台手机 App 或 PC 在局域网配对过一次后，切换到公网 Gate（或反向切换）仍需重新弹出 6 位确认码审批，且目标 PC「授权管理」里同一台设备会出现多条重复记录。
- **目标**：
  1. **设备身份独立持久化**：PC 端在 `~/.conflua/device.json`（POSIX `0600`）作为唯一真源独立保存本机设备身份与非对称密钥对，与 `preferences.json` 彻底解耦，应用重装、版本升级或重置偏好均不改变设备身份（不做旧 `preferences.json` 身份迁移兼容）。
  2. **设备级信任与跨通道无感换证**：将配对升级为“设备与设备之间的非对称信任”，PC ↔ PC 与 Android 原生 App ↔ PC 在任一通道（LAN 或 Gate）完成一次 6 位确认码配对后，切到另一通道自动完成挑战-响应无感换证，无需再次人工确认；同时保持私钥永不出本机、LAN 明文泄露不危及公网 Gate 权限的安全底线。
  3. **设备级授权管理与无历史兼容包袱**：目标 PC「授权管理」按已信任设备聚合展示，一次撤销即全通道（LAN + Gate）同时失效并实时断流；全端同步演进，不做旧版本兼容适配（仅保留纯浏览器 H5 受同源及非安全上下文限制的客观平台边界）。

## Scope / 范围

- **本轮交付**：
  - PC Python 后端（`src/conflua/`、`pyproject.toml`、`tests/`）：`~/.conflua/device.json` 独立身份存储与旧数据迁移、ECDSA P-256 密钥对与签名验签基础设施、`remote_trusted_devices` 设备信任表、LAN/Gate 挑战-响应无感换证端点与隧道控制帧处理、全通道联动撤销、`RemotePeerClient` / `RemotePeerService` PC↔PC 自动无感换证。
  - Go Gate 网关（`gate/`）：`protocol/v1` 透传可选客户端设备身份/所有权证明、新增设备认证控制帧与 `/gate/auth/challenge`、`/gate/auth/exchange` HTTP 端点（不落盘设备公钥与 Token）。
  - Web 前端（`web/`）：「设置 → 连接 → 授权管理」按设备聚合展示与一键全通道撤销、配对发起附带 Android 设备身份证明、路由守卫在进入 `/remote/pair` 前自动尝试 Android 无感换证（失败回退 6 位码配对，纯 H5 保持原逻辑）。
  - Android 原生壳（`mobile/`）：独立于 WebView Origin 的 `DeviceIdentityStore`（Android Keystore / ECDSA P-256）、`ShellActions` v6 领域隔离签名桥接与跨通道信任态联动。
  - 文档（`help/content/guide/remote-access.md`、`docs/`）。
- **明确边界（非本轮范围）**：
  - 纯浏览器 H5 / PWA 受同源安全策略硬限制，`http://<LAN>` 与 `https://<Gate>` 无法共享客户端私钥，跨通道切换仍按单通道各自确认。
  - 重装操作系统（`~/.conflua/` 被清空）的加密备份导出/导入 UI 作为后续迭代，本轮先保证 `~/.conflua/device.json` 与 `remote_access.db` 职责清晰、易于备份。
  - 不变更桌面应用卸载脚本以外的打包发布流水线，不自动 `git commit` / `git push`。

## Acceptance criteria / 验收标准

- A01：PC 启动时在 `~/.conflua/device.json`（dev 模式为 `data/device.json`，POSIX 权限 `0600`）作为唯一真源持久化 `deviceId`、`deviceSecret` 与 ECDSA P-256 密钥对；`preferences.json` 不再保存设备 ID/密钥，删除或重置 `preferences.json` 重启不改变本机身份与既有授权。
- A02：PC ↔ PC 或 Android App ↔ PC 发起配对时强制携带 `clientDeviceId`、`clientPublicKey` 与私钥所有权证明（`clientProof`）；目标 PC 验签通过并在人工批准后将发起设备记入 `remote_trusted_devices`，同时签发当前通道会话 Token；纯浏览器 H5（无客户端私钥）走单通道配对。
- A03：PC A ↔ PC B 在 LAN（或 Gate）完成一次 6 位码配对后，PC A 切换到 PC B 的另一条未配对通道（Gate 或 LAN）时，自动完成 `challenge → ECDSA P-256 签名 → exchange` 无感换证并直接进入 `authorized`，无需目标 PC 再次人工确认。
- A04：Android 原生 App ↔ PC 在 LAN（或 Gate）完成一次 6 位码配对后，切到同一 PC 的另一条通道时，自动调用原生签名桥接完成无感换证、写入目标通道 `HttpOnly` Cookie 并直达聊天室，无需再次弹 6 位确认码；原生桥接不暴露原始私钥也不提供任意字节签名接口。
- A05：LAN 与 Gate 通道会话 Token 仍严格按 `access_mode` 隔离（LAN 明文泄露无法直接复用为 Gate 凭证），挑战签名绑定一次性 `nonce`、`targetInstanceId`、`accessMode`、`clientDeviceId` 且短 TTL（30s）用后即毁；目标 PC 撤销某台已信任设备时，同时撤销该设备在 `lan` 和 `gate` 的全部会话并立即断开活跃连接，后续无感换证返回 `401 device_not_trusted` 并回退常规配对。
- A06：Web「设置 → 连接 → 授权管理」将同一已信任设备的多通道会话聚合为单条设备记录展示（含活跃通道标识与一键撤销），同时兼容旧版纯浏览器单通道授权记录。
- A07：Python（`pytest`、`mypy`、`ruff`）、Go（`go test ./...`）、Web（`vue-tsc`、`eslint`、`prettier`、`vitest`）、Android（`testDebugUnitTest assembleDebug`）全量门禁与 `git diff --check` 全部通过。

## Workload and decomposition / 工作量与拆分

- 变更横跨 Python 后端、Go Gate、Web 前端与 Android 原生壳四条栈，按协议契约先定稿后拆分并行推进：
  - `T2`（Lead）：固化跨端协议、签名规范、数据模型与桥接契约（本文档与总计划）。
  - `T3` + `T4`（Python 后端）：独立 `device.json` 与 ECDSA P-256 基础设施 → 设备级信任表、LAN/Gate 换证处理、全通道撤销与 PC↔PC 无感换证。
  - `T5`（Go Gate）：协议帧与 `/gate/auth/challenge`、`/gate/auth/exchange` 端点（按 `T2` 契约与 `T3`/`T4` 并行）。
  - `T6`（Web 前端）：授权管理设备级聚合 UI 与前端无感换证接入（按 `T2` 契约并行）。
  - `T7`（Android 原生）：`DeviceIdentityStore` 与 `ShellActions` v6 桥接（按 `T2` 契约并行）。
  - `T8`（Lead）：基于真实 diff 审查整合、全量门禁复跑与文档同步。

## Questions and decisions / 未决问题与决定

- **密钥算法选择**：采用 **ECDSA P-256（`secp256r1` / `SHA256withECDSA`）** 而非 Ed25519。原因：Android `minSdkVersion = 26`，ECDSA P-256 在 Android Keystore（API 23+）、JVM JUnit、Python `cryptography` 与 Go stdlib 均原生零新增三方依赖支持；公钥统一编码为 X.509 SPKI DER base64url，签名统一为标准 ASN.1 DER base64url，三端零格式转换。
- **不做兼容适配与全仓术语彻底统一**：用户于频道 `0SGDGK0RM03ZH`（`messageSeq: 24, 45, 47, 62`）明确要求“不做兼容适配”并彻底统一设备术语：全仓四端将 `instanceId`/`instance_id` → `serverDeviceId`/`server_device_id`、`?instance=` → `?device=`、`X-Conflua-Instance` → `X-Conflua-Device`、`instanceSecret`/`hasInstanceSecret` → `deviceSecret`/`hasDeviceSecret`、错误码 `instance_not_found`/`instance_offline`/`invalid_instance_routing`/`missing_instance_id`/`peer_instance_changed` → `device_not_found`/`device_offline`/`invalid_device_routing`/`missing_server_device_id`/`peer_device_changed`。本轮不保留旧配置迁移、旧字段兼容或旧 Android 壳版本分叉；仅保留纯浏览器 H5（无原生密钥库且 HTTP LAN 无 `crypto.subtle`）的平台能力边界。

## Risks and review / 风险与审查记录

- **授权来源**：用户于频道 `0SGDGK0RM03ZH`（`messageSeq: 12`）明确确认“采纳分析，记录任务，/lead 推进实现”。
- **主要风险**：
  1. 因不做旧 `preferences.json` 与旧 `instanceId` 字段兼容，升级后旧 `preferences.json` 中残留的 `remoteAccess.instanceId` / `instanceSecret` 需清理，各端需同步升级；
  2. 新版客户端连旧版 Gate（未支持 `/gate/auth/*`）或旧版目标 PC（未返回设备信任）时，前端与 PC 客户端必须把 `404 / 405 / 401` 优雅降级回常规 6 位确认码配对，绝不卡死在白屏或报错页；
  3. Android Keystore 在真机上的硬件密钥库行为需在 Gradle JVM 单测通过后，保留真机冒烟清单供最终核验。
