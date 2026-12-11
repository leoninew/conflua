# Plan / 计划：unified-device-connections

最后修改时间: 2026-12-11 17:07:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261211-unified-device-connections.md`（状态 `Accepted`）
- 覆盖验收标准：`A01`–`A08`
- 授权来源：频道 `0SG9BE9AC00K9` 消息 `#40`（用户拍板方案 B 并授权 SpecFlow 记录与 Lead 统筹验收）

## Technical decisions / 技术设计与决策

### 1. 统一领域模型（方案 B：设备一等公民 + 按 `instanceId` 聚合多通道）

- **Device（设备）**：代表一台物理 PC 实例，以非空 `instanceId` 作为全局合并键；离线添加且尚未探明 `instanceId` 的 LAN 设备先以独立临时条目留存，首次探测获知 `instanceId` 后自动归并到同 `instanceId` 设备。
- **Endpoint（连接通道）**：归属于设备的具体接入路径，包含：
  - `mode`: `"lan" | "gate"`
  - `origin`: 规范化 Origin（LAN 允许私网/回环/`.local` 的 `http://` 及可选 `https://`；Gate 仅允许 `https://`）
  - `instanceId`: Gate 必填；LAN 连通探测 `/lan/access` 后自动回填
  - `authState` / `status`: 通道独立的授权态（`authorized` / `unpaired` / `revoked` / `unknown`），因为 LAN 与 Gate 的 Grant Cookie/Token 各自独立。
- **统一地址解析规则**（PC / Web / Android 三端一致）：
  - `http://<private-lan-host>[:port][/static[/]]`（无 query/fragment）→ `mode: "lan"`, `origin: "http://<host>[:port]"`
  - `https://<host>[:port][/(remote/pair[/])]?instance=<valid-id>` → `mode: "gate"`, `origin: "https://<host>[:port]"`, `instanceId`
  - 仅含 `https://<host>[:port][/]` 且无 `instance` 参数 → 返回专属错误 `missing_instance_id`（提示用户粘贴目标电脑「设置 → 连接」复制的完整访问地址，不再提示“网关地址”）。
- **智能选路优先级**（点击设备卡片连接时）：
  1. `mode === "lan"` 且可达且 `authorized`
  2. `mode === "gate"` 且可达且 `authorized`
  3. `mode === "lan"` 且可达（`unpaired` / `revoked` / `unknown`）
  4. `mode === "gate"` 且可达（`unpaired` / `revoked` / `unknown`；注意 Gate `/gate/access` 返回 `state === "offline"` 表示目标电脑隧道离线，不视为可达）
  5. 全部不可达 → 提示设备离线。
  - **不打断原则**：仅在用户主动点击连接/切换、冷启动或离线重试时执行选路；聊天室对话中绝不后台自动切源重载。用户也可在设备操作菜单中显式点击某条通道（如「通过局域网连接」/「通过公网连接」）强制走该通道或单独完成配对。

### 2. 锁定跨端契约

#### 2.1 PC 后端契约（`/local/remote-peers`，`T01` 与 `T03` 共享）

- 底层继续复用 `remote_peer_targets` 表（每行一条通道，保留独立 `target_id` / `grant_id` / `grant_token` / `status`，零破坏 `/local/remote-proxy/{target_id}` 与既有 SQLite 数据）。
- `POST /local/remote-peers`（保持状态码 `201`，请求/响应 DTO 字段完全向后兼容 `RemotePeerTargetView`）：
  - 若 `mode == "lan"` 且请求 `instanceId == ""`：先以短超时（`2.5s`）非阻塞探测 `GET <base_url>/lan/access`；可达时拿到 `instance_id` 与主机名 `remote_label`，不可达时不报错、继续以 `instance_id=""` 保存（兑现“添加了就有设备”）。
  - **幂等去重**：LAN 按 `(mode="lan", base_url)`、Gate 按 `(mode="gate", base_url, instance_id)` 命中既有通道时不重复插入；若新获知 `instance_id` 则回填；若请求显式传入非空 `label` 则同步更新设备名。
  - **同 `instance_id` 名称同步**：新建或首次探测得知 `instance_id` 时，若表中已有同 `instance_id` 记录：
    - 显式传入自定义 `label` → 同步更新同 `instance_id` 下全部通道的 `label`；
    - 未传自定义 `label` → 继承既有设备名（无既有同设备时，LAN 优先取探测到的主机名 `remote_label`，否则回退 `base_url`）。
- `PATCH /local/remote-peers/{target_id}`：若该通道有非空 `instance_id`，原子同步更新同 `instance_id` 下所有通道的 `label`。
- `DELETE /local/remote-peers/{target_id}`：新增可选查询参数 `scope: Literal["endpoint", "device"] = "endpoint"`：
  - `scope="endpoint"`（默认，兼容旧调用）：仅删除该条通道并清理对应 client 会话；
  - `scope="device"`：若该通道有非空 `instance_id`，原子删除同 `instance_id` 下全部通道并清理对应 client 会话；若 `instance_id == ""`，等价删除该条通道。
- `GET /local/remote-peers/{target_id}/access`：LAN 探测使用较短超时（`3.0s`，Gate `8.0s`），首次获知 `instance_id` 时同步归并既有设备名（当本通道仍为默认 `base_url` 名称时）。

#### 2.2 Android 原生壳 V4 桥接契约（`window.__confluaAndroidShell`，`T02` 与 `T03` 共享）

- `getShellInfo()` 返回 `apiVersion: 4` JSON：
  - 新增字段：
    - `defaultBootstrapOrigin: string`（`"https://conflua.preflite.cn"`）
    - `activeDeviceId: string | null`
    - `activeEndpointId: string | null`
    - `devices: AndroidShellDeviceItem[]`，每项含 `{ id, instanceId, label, labelCustomized, lastUsedAt, endpoints: AndroidShellEndpointItem[] }`
    - `AndroidShellEndpointItem` 含 `{ id, mode: "lan" | "gate", origin, instanceId, lastUsedAt, authState: "unknown" | "authorized" | "unpaired" | "revoked" }`
    - `deviceCount: number`
  - 保留已有 `clientPreferences` 及 V3 兼容字段（`defaultGatewayOrigin`、`activeGateway`、`gateways`、`gatewayCount`），防止线上旧 Web 包报错。
- 新增桥接方法（统一返回 JSON 字符串）：
  - `addDeviceAddress(rawAddress: string, label: string, connectNow: boolean)`：
    - 地址非法返回 `{ ok: false, error: "invalid_device_address" | "missing_instance_id" }`。
    - 合法 LAN 地址：先返回 `{ ok: true, pending: true, requestId, shellInfo }`，后台探测 `/lan/access`（`2.5s` 超时，支持 Android 37 本地网络权限）；**无论可达与否均持久化/按 `instanceId` 归并**；若 `connectNow && reachable` 则激活（跨源 `recreate()` 直达，同源派发 `sameOrigin: true`）；否则派发 `conflua-device-action-result`（`ok: true, reachable: false, device, endpoint, shellInfo`）。
    - 合法 Gate 地址：立即同步持久化/按 `instanceId` 归并；若 `!connectNow` 直接返回 `{ ok: true, device, endpoint, shellInfo }`；若 `connectNow` 且同源直接激活并返回 `{ ok: true, sameOrigin: true, device, endpoint, shellInfo }`；若 `connectNow` 且跨源返回 `{ ok: true, pending: true, requestId, device, endpoint, shellInfo }`，后台探测 Gate 可达后 `recreate()` 直达 `origin + "/?instance=" + instanceId`（不可达则派发 `ok: true, reachable: false, error, message, device, endpoint, shellInfo`，设备已留存）。
  - `connectDevice(deviceId: string)`：
    - 单通道同源直接返回 `{ ok: true, sameOrigin: true, device, endpoint, shellInfo }`；
    - 多通道或跨源返回 `{ ok: true, pending: true, requestId, device, shellInfo }`，后台并行探测所有通道（LAN `GET /lan/access` `2.5s`、Gate `GET /gate/access` 带 `X-Conflua-Instance` `4.0s`），按锁定优先级选出最佳可达通道：同源派发 `conflua-device-action-result`（`ok: true, sameOrigin: true, device, endpoint, shellInfo`），跨源激活并 `recreate()` 直达该通道 `entryUrl`；全不可达派发 `{ ok: false, error: "device_offline", message, device, shellInfo }`。
  - `connectDeviceEndpoint(deviceId: string, endpointId: string)`：显式连接指定通道（逻辑同上，不跨通道回退）。
  - `renameDevice(deviceId: string, label: string)` → `{ ok: true, device, shellInfo }` / `{ ok: false, error }`。
  - `removeDevice(deviceId: string)` → `{ ok: true, shellInfo }` / `{ ok: false, error: "not_found" | "cannot_remove_active" }`。
  - `removeDeviceEndpoint(deviceId: string, endpointId: string)` → `{ ok: true, device?, shellInfo }` / `{ ok: false, error: "not_found" | "cannot_remove_active" }`（删最后一条非活跃通道时同步删除设备）。
  - `syncDeviceEndpointState(mode: string, origin: string, instanceId: string, label: string, authState: string)` → 供 Web 回填探测到的 `instanceId`/主机名/`authState` 及一次性迁移老 `knownInstances`，内部触发按 `instanceId` 自动归并，返回 `{ ok: true, shellInfo }`。
  - `reloadActiveDevice()`：刷新当前设备（保留 `reloadGateway()` 兼容）。
- 异步事件名：`conflua-device-action-result`，`event.detail` 结构：
  `{ requestId?, action: "add" | "connect", ok: boolean, reachable?: boolean, sameOrigin?: boolean, error?: string, message?: string, device?: AndroidShellDeviceItem | null, endpoint?: AndroidShellEndpointItem | null, shellInfo?: AndroidShellInfo | null }`。
- 启动与切源路由：
  - `ServerProfiles.activeEntryUrl()`：无设备时为 `DEFAULT_ORIGIN + "/connections"`；LAN 通道为 `origin`；Gate 通道为 `origin + "/?instance=" + instanceId`。
  - `MainActivity.startServer()` 使用 `webView.start(gateOrigin, profiles.activeEntryUrl())`。
  - `WebViewProfile`（`uuidOf(activeOrigin())`）与 `WebViewEgress` 安全边界保持不变。

#### 2.3 Web 前端职责与收口（`T03`）

- `ConnectionsPage.vue`：移除 `<RemoteGatewaysCard>`，仅渲染统一设备列表。
- `RemoteHostsSettingsCard.vue`：统一 PC / Android / H5 设备列表卡片与单输入框「+ 添加设备」弹窗；PC 移除 `filterLocalPeersByGateway`；Android 消费 V4 `devices` 与桥接方法；H5 添加同源 Gate 链接立即 `rememberInstance` 留存。
- `DesktopPeerDialog.vue`：去除 LAN/Gate 手动选择下拉框，单输入框自动识别，移除离线前置拦截，提交后立刻保存。
- `DesktopPeerSwitcher.vue`：按 `instanceId` 聚合展示设备，点击走智能选路，`manageHosts` 统一跳转 `{ name: "connections" }`。
- `SettingsPage.vue` & `RemoteGatewaysCard.vue`：PC「设置 → 连接」聚焦「局域网访问 + 公网中继 + 已授权设备审批」，移除重复的 `RemoteHostsSettingsCard`；`RemoteGatewaysCard.vue` 清理废弃的 Android/H5 分支并调整标题文案为「公网中继」（保留兼容 key 或合理更新）。
- `App.vue` / `router/index.ts` / `remoteNavigation.ts`：Android V4 启动时自动同步/迁移老 `knownInstances` 并在 access/pairing 状态变化时调用 `syncAndroidDeviceEndpointState`；零设备冷启动落至 `/connections`。

## Implementation steps / 实施步骤

1. **并行阶段（Batch 1 — 零文件重叠）**：
   - `T01`（`后端开发`）：改造 `src/conflua/` 下 peer DTO/Store/Client/Service/HTTP 与 `tests/` 单测。
   - `T02`（`打杂`）：改造 `mobile/` 下 `GateUrlPolicy`、`GatewayReachabilityProbe`、`ServerProfiles`、`MainActivity`、`GateOfflinePage`、`mobile/www/index.html`（同步拷贝至 `assets/public/index.html`）及 JUnit 单测。
   - `T03`（`前端开发`）：改造 `web/` 下领域纯函数、`capacitorShell.ts`、`remotePeersApi.ts`、`ConnectionsPage.vue`、`RemoteHostsSettingsCard.vue`、`DesktopPeerDialog.vue`、`DesktopPeerSwitcher.vue`、`SettingsPage.vue`、`RemoteGatewaysCard.vue`、`App.vue`、`router/index.ts`、i18n 及 Vitest 单测。
2. **集成与验证阶段（Batch 2 — 主责 `T04`）**：
   - 逐项审查 `T01`、`T02`、`T03` 真实 `git diff`，核对三端锁定契约一致性（字段名、错误码、事件名、选路优先级、资源文件一致性）。
   - 现场修平跨端小胶水或格式毛刺；更新 `mobile/README.md` 与 `help/content/guide/remote-access.md`。
   - 独立运行全量质量门禁（Python `pytest`/`mypy`/`ruff`、Android `gradlew testDebugUnitTest`、Web `vitest`/`vue-tsc`/`eslint`/`prettier`、`git diff --check`），生成 `docs/verification/20261211-unified-device-connections.md` 并向用户验收交付。

## Tasks and coordination / 子任务与协调

- **方案修订、权威协调根与主责**：`rev1`，工作区与权威协调根 `D:\SourceCodes\mywork\conflua`（分支 `develop`，基线 `827d705`），主责 `产品（0SG9BHGN401ES）`。
- **阶段授权**：频道 `0SG9BE9AC00K9` 消息 `#40` 覆盖 Intent → Plan → Implementation → Verification 全流程；Git commit/push 须待验收后由用户单独确认。

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01 | `docs/task/20261211-unified-device-connections/T01-backend-device-aggregation.md` | 无（基线 `827d705`） | PC 后端 peer 探测/去重/同 `instanceId` 同步/`scope=device` 删除与单测（A03、A04、A05、A08） |
| T02 | `docs/task/20261211-unified-device-connections/T02-android-unified-devices.md` | 无（基线 `827d705`） | Android 原生 V4 统一设备模型、智能选路、直达启动、离线页升级与单测（A01–A05、A07、A08） |
| T03 | `docs/task/20261211-unified-device-connections/T03-web-unified-connections.md` | 无（基线 `827d705`；按本计划锁定契约实施） | Web 统一连接管理、单输入框添加、设备多通道聚合、PC 设置收口、Android V4 桥接与单测（A01–A08） |
| T04 | 总计划与 `docs/verification/20261211-unified-device-connections.md` | `T01`、`T02`、`T03`（`rev1`） | 真实 Diff 审查、跨端联调对齐、文档更新、全量复测与验收报告（A01–A08） |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 后端开发（0SGAMJSPM02DP） | A02-T01-r1 | `develop` @ `827d705`（已交付 `src/conflua/` 5 文件 + `tests/unit/` 3 文件） | 真实 diff 已审查接受，pytest 1007 passed / mypy+ruff+format 全绿 |
| T02 | accepted | 打杂（0SGA2912803P3）；深度复审：后端开发 + 前端开发 | A02-T02-r1 / A02-T02-R1 / A02-T02-R2 | `develop` @ `827d705`（`mobile/` Java 源码、离线页与 JUnit 单测） | 经主责首轮修复 8 项 + 后端 `T11/T02-R1` 深度审查修复 6 项 + 前端 `T12/T02-R2` 离线页与契约审查修复后接受；Gradle 9 suites / 58 tests 全绿，离线页双文件哈希一致 |
| T03 | accepted | 前端开发（0SGAMC05801GT） | A02-T03-r1 / A02-T02-R2 | `develop` @ `827d705`（`web/` 24 修改 + 4 新增文件，含 T02-R2 契约加固） | 真实 diff 已审查接受，vitest 106 文件 / 783 passed / vue-tsc+eslint+prettier 全绿 |
| T04 | accepted | 产品（0SG9BHGN401ES） | A02-T04-r1 | 全量三端集成修平、`mobile/README.md`、`help/content/guide/remote-access.md` 与 `docs/verification/20261211-unified-device-connections.md` | 全部质量门禁复测通过，详见验证文档 |

- **集成顺序与责任**：`T01`、`T02`、`T03` 写入目录完全隔离（`src/conflua/`+`tests/`、`mobile/`、`web/`），并行实施；`T02` 交付后追加无冲突并行深度审查 `T11/T02-R1`（`后端开发` 负责 Java 源码与单测）与 `T12/T02-R2`（`前端开发` 负责离线页与 Web↔Android V4 契约），最终由主责 `产品` 统一合流、更新文档并跑全量检查。
- **分配历史**：
  - `2026-12-11 16:20`：`T01`（`A02-T01-r1` → `后端开发`）、`T02`（`A02-T02-r1` → `打杂`）、`T03`（`A02-T03-r1` → `前端开发`）、`T04`（`A02-T04-r1` → `产品`），依据频道 `0SG9BE9AC00K9` 消息 `#40`。
  - `2026-12-11 16:53`：依据消息 `#48` 追加独立深度审查 `T11/T02-R1`（`A02-T02-R1` → `后端开发`）与 `T12/T02-R2`（`A02-T02-R2` → `前端开发`）。

## Checks and review / 检查与审查记录

- **必跑质量门禁（2026-12-11 最终修改后全量实测通过）**：
  - 后端：`.\.venv\Scripts\pytest.exe tests/unit`（`1007 passed`）、`.\.venv\Scripts\mypy.exe src tests`（`402 source files` 0 错）、`.\.venv\Scripts\ruff.exe check .`（通过）、`.\.venv\Scripts\ruff.exe format --check .`（`910 files already formatted`）
  - Android：`.\gradlew.bat testDebugUnitTest --rerun-tasks`（`9 suites / 58 tests / 0 failures`）；`mobile/www/index.html` 与 `mobile/android/app/src/main/assets/public/index.html` SHA-256 均为 `4D66634A597E3E706733F16F40E46DAFA4FD77C7652E6D7D04124138F06131FC`，内联 JS 语法校验通过
  - 前端：`.\node_modules\.bin\vitest.cmd run`（`106 files / 783 passed`）、`.\node_modules\.bin\vue-tsc.cmd --noEmit`（0 错）、`.\node_modules\.bin\eslint.cmd .`（0 错 0 警告）、`.\node_modules\.bin\prettier.cmd --check .`（全通过）
  - 仓库：`git diff --check` 通过
- **完整验收记录**：见 `docs/verification/20261211-unified-device-connections.md`。
