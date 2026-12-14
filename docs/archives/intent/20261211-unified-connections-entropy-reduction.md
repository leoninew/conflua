# Intent / 意图：unified-connections-entropy-reduction

最后修改时间: 2026-12-11 17:22:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **现状痛点**：统一设备连接与多通道聚合（`20261211-unified-device-connections`）已完成功能闭环，但在三端遗留了历史 V3 网关兼容层、双轨状态机、上帝文件、重叠解析器与死代码：
  1. **Android 端**：`ServerProfiles.java`（1,146 行）同时维护 `gateways` 与 `devices` 双持久化表并双向同步；`MainActivity.java`（1,929 行）同时承载 V3 异步网关切换引擎（~450 行）与 V4 设备连接引擎，职责严重过载；`mobile/www/index.html`（1,846 行）与 `GateOfflinePage.java` 同包强绑定却保留完整 V3 网关死代码。
  2. **Web 端**：`RemoteHostsSettingsCard.vue` 膨胀至 1,470 行（揉合 PC/Android V4/Android V3 降级/H5 四套逻辑与 3 个弹窗）；`capacitorShell.ts`（1,085 行）残存 13 个零业务引用的 V3 网关导出；`desktopPeerAddress.ts`、`remoteHostValidation.ts`、`useAndroidGatewaySwitch.ts` 大面积失效或重叠；i18n 残留 20+ 个历史网关死 Key。
  3. **Python 后端**：`peer_service.py` 存在 3 处 `getattr` / `TypeError` 运行时反射兜底（Protocol 签名未同步补齐）、`LAN_CREATE_PROBE_TIMEOUT_SECONDS` 重复定义，以及 `_create_or_update_target_sync` 重复分支与双写事务窗口。
- **目标**：在不改变已验证的统一设备与多通道用户行为前提下，执行全栈结构性熵减（`E01` + `E02` + `E03`），**彻底退场所有 V3 历史兼容字段与双轨代码**（仅保留 Android 首次启动读取旧 SharedPreferences `gateways`/`active_gateway_id` 的一次性数据迁移与 Web 首屏一次性 `knownInstances` 迁移），显著压缩核心文件规模、消灭双状态机与死代码、明确模块边界。

## Scope / 范围

- **E01（Python 后端）**：补齐 `PeerStore`/`PeerClient` Protocol 签名、移除 `peer_service.py` 全部 `getattr`/`TypeError` 兜底、去重超时常量、合并 `_create_or_update_target_sync` 并收进单写事务。
- **E02（Android 原生 + 离线页）**：
  - `ServerProfiles.java` 改为纯 V4 单数据源（`devices + activeDeviceId + activeEndpointId + bootstrapOrigin`），零 V3 兼容字段与方法（保留启动一次性迁移旧 SharedPreferences 并清理旧键）；
  - `MainActivity.java` 删除全套 V3 网关切换引擎与 V3 `@JavascriptInterface` 方法，将设备连接探测/选路/权限回退抽离为独立可测的 `DeviceConnectionController.java`；
  - `GateOfflinePage.java` 与 `mobile/www/index.html`（同步至 `assets/public/index.html`）纯 V4 化，彻底清除 V3 网关渲染、路由与死文案。
- **E03（Web 前端）**：
  - 删除 `desktopPeerAddress.ts`、`remoteHostValidation.ts`、`useAndroidGatewaySwitch.ts` 及对应废弃测试，将存活的 `isLanHostname` 收口至 `deviceDirectory.ts`、25 行 `normalizePcGatewayUrl` 收口至 `RemoteGatewaysCard.vue`（或精简单文件 helper）；
  - `capacitorShell.ts` 彻底清除 V3 网关字段、方法、类型与事件；
  - 将 1,470 行 `RemoteHostsSettingsCard.vue` 拆解为清晰的数据源组合函数（PC / Android / H5）+ 独立弹窗组件（与 `DesktopPeerDialog.vue` 消除表单逻辑重复）+ 薄展示卡片；
  - 精准核查并删除 `zh-CN.ts`/`en.ts` 中确认无引用的历史网关死 Key。
- **文档更新**：同步更新 `mobile/README.md` 为纯 V4 零兼容契约，落盘 `docs/verification/20261211-unified-connections-entropy-reduction.md`。
- **不在本轮范围**：不改 `gate/`、不改产品交互语义、不执行 `git commit` / `git push`。

## Acceptance criteria / 验收标准

- A01：`peer_service.py` 零 `getattr` / `TypeError` 反射兜底，超时常量唯一定义，upsert + `instance_id` 标签同步在单写事务内完成。
- A02：Android `ServerProfiles.java` 零 `gateways` 表 / 零 `GatewayRecord` / 零 V3 兼容方法与 `getShellInfo()` 旧字段（`defaultGatewayOrigin`、`activeGateway`、`gateways`、`gatewayCount`），但完整保留 V3 SharedPreferences 一次性启动迁移（含 LAN 设备、活跃 LAN 选择与自定义 HTTPS `bootstrapOrigin`）并在持久化时清理旧键。
- A03：`MainActivity.java` 彻底删除 V3 网关引擎（`PendingSwitch`、`ConnectionsLandingState`、`GatewayDispatchResult`、`runGatewaySwitch` 等）并拆出独立的 `DeviceConnectionController.java`（含单元测试覆盖），`MainActivity.java` 显著瘦身。
- A04：`GateOfflinePage.java` 与 `mobile/www/index.html`（及 `assets/public/index.html`）零 V3 网关渲染/动作/字段，双文件 SHA-256 完全一致且内联 JS 语法与 DOM ID 检查通过。
- A05：Web 端彻底移除 `desktopPeerAddress.ts`、`remoteHostValidation.ts`、`useAndroidGatewaySwitch.ts` 及 `capacitorShell.ts` 全部 V3 网关封装/字段；`RemoteHostsSettingsCard.vue` 完成结构拆解（SFC 降至约 450 行以内）；确认无引用的历史网关 i18n Key 在中英文同步清理且 `i18n.test.ts` 通过。
- A06：Python 后端（`pytest`、`mypy`、`ruff check`、`ruff format --check`）、Android（`gradlew testDebugUnitTest --rerun-tasks`）、Web（`vitest`、`vue-tsc`、`eslint`、`prettier --check`）与 `git diff --check` 全量通过。

## Workload and decomposition / 工作量与拆分

- 严格按目录与零冲突边界拆分为 2 个并行主力子任务（仅派发 `后端开发` 与 `前端开发`，均为 `agy + neon`）+ 1 个主责集成验收子任务：
  - `T01`（`后端开发`）：`E01`（`src/conflua/`、`tests/`）+ `E02-Java`（`mobile/android/app/src/main/java/`、`mobile/android/app/src/test/java/`）。
  - `T02`（`前端开发`）：`E02-离线页`（`mobile/www/index.html`、`mobile/android/app/src/main/assets/public/index.html`）+ `E03-Web`（`web/`）。
  - `T03`（`产品` 主责）：双端真实 diff 审查、契约对齐核验、`mobile/README.md` 更新、全量三端门禁复测与验证文档留痕。

## Questions and decisions / 未决问题与决定

- **Q1（V3 历史兼容边界）**：是否保留 V3 只读投影字段（选项 A）还是零历史兼容字段（选项 B）？
  - **决定**：用户明确拍板 **“E01 02 03 都要处理，零历史兼容字段”**（频道 `0SG9BE9AC00K9` 消息 `#57`）。

## Risks and review / 风险与审查记录

- **风险 1（并行修改纯 V4 契约字段漂移）**：Java 端与 Web/离线页同时清理 V3 字段并统一离线页 JS 入口名。
  - **缓解**：在总计划第 2 节锁定字节级精确的纯 V4 JSON Schema、JS 桥接方法清单及离线页双向调用协议，双端严格按锁定契约实施，并由主责在 `T03` 交叉逐项核验。
- **风险 2（i18n 动态引用误删）**：如 `t(\`peers.${status}\`)` 等动态模板拼接 Key。
  - **缓解**：删 Key 前逐项核查所有模板拼接与错误码映射，删后必跑 `vitest`（含 `i18n.test.ts`）与 `vue-tsc`。
- **授权来源**：频道 `0SG9BE9AC00K9` 消息 `#55`（发起架构师熵减审查）与 `#57`（拍板全做 E01/E02/E03 + 零历史兼容字段）。
