# Verification / 验证：unified-connections-entropy-reduction

最后修改时间: 2026-12-11 17:37:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **意图与计划对齐结论**：按 `docs/intent/20261211-unified-connections-entropy-reduction.md` 与 `docs/plan/20261211-unified-connections-entropy-reduction.md`（`rev1`）完成全栈架构熵减（`E01` Python 后端收口、`E02` Android 纯 V4 单数据源 + `MainActivity` 拆解 + 离线页纯 V4 化、`E03` Web 单体拆解 + 去死代码与唯一地址解析源），**彻底清除全部 V3 历史兼容字段与双轨状态机**（保留启动一次性迁移旧 SharedPreferences `gateways`/`active_gateway_id` 并于持久化时清理旧键，以及 Web 首屏一次性迁移 `knownInstances`）。已同步更新 `mobile/README.md`，未触碰 `gate/`，未执行 `git commit` / `git push`。
- **子任务合流与跨端契约审计**：
  - **`T01`（`0SGC0H0FR005F` / `A03-T01-r1`，`后端开发`）**：已审查真实 diff 并接受。
    - Python：`peer_service.py` 288→193 行（-95 行），补齐 `PeerStore` / `PeerClient` Protocol 签名，零 `getattr`/`TypeError` 反射胶水，收敛单一超时常量 `LAN_CREATE_PROBE_TIMEOUT_SECONDS = 2.5`，`store.py` 收口为单写事务 `upsert_peer`。
    - Android Java：`ServerProfiles.java` 1,145→943 行（-202 行，彻底移除 `gateways`/`GatewayRecord`/`ActivationResult`/`syncLegacySelection` 双表逻辑，纯 V4 `buildShellInfoJson()` 零旧字段）；新建独立可测的 `DeviceConnectionController.java`（605 行）+ `DeviceConnectionControllerTest.java`，`MainActivity.java` 1,928→974 行（**-954 行**，彻底移除 V3 网关切换引擎与 V3 `@JavascriptInterface` 方法）；`GateOfflinePage.java`（133 行）与 `GateUrlPolicy.java`（294 行）同步纯 V4 化并删除死方法；删除废弃测试 `ConnectionsLandingStateTest.java`。
  - **`T02`（`0SGC0H4D802G5` / `A03-T02-r1`，`前端开发`）**：已审查真实 diff 并接受。
    - 离线页：`mobile/www/index.html` 1,845→1,638 行（-207 行），彻底清除 V3 网关渲染、路由与死文案，保持零 `innerHTML` 与完整 CSP，并同步至 `mobile/android/app/src/main/assets/public/index.html`。
    - Web 前端：彻底删除 6 个冗余/死亡文件（`desktopPeerAddress.ts`、`remoteHostValidation.ts`、`useAndroidGatewaySwitch.ts` 及 3 个对应单测）；`isLanHostname` 收口入 `deviceDirectory.ts`，`normalizePcGatewayUrl` 收口入 `relayOrigin.ts`（26 行）；`capacitorShell.ts` 1,085→782 行（-303 行，零 V3 网关字段/方法/事件）；`RemoteHostsSettingsCard.vue` 1,470→407 行（**-1,063 行**，拆出 `unifiedDeviceTypes.ts`、`useLocalPeerDevices.ts`、`useAndroidShellDevices.ts`、`useWebClientDevices.ts`、`DeviceRowCard.vue`、`DeviceManageDialogs.vue` 与与 `DesktopPeerDialog.vue` 复用的 `DeviceAddressDialog.vue`）；`zh-CN.ts`/`en.ts` 成对清理 54 个确认零引用死 Key。
  - **跨端纯 V4 字节级契约审计（主责实测脚本核验）**：
    - Java `@JavascriptInterface`（19 个方法）与 TS `AndroidShellBridge`（19 个方法）100% 1:1 匹配；
    - `GateOfflinePage.java` 调用的 7 个全局函数与 `mobile/www/index.html` 暴露的 7 个 `window.*` 函数完全一致；
    - `MainActivity.java` `panelAction` 处理的 9 个路径与 `mobile/www/index.html` 发送的 9 个 `sendAction` 路径完全一致；
    - 全量禁用 V3 符号扫描（`defaultGatewayOrigin`、`activeGateway`、`gatewayCount`、`consumePendingConnectionsLanding`、`conflua-gateway-switch-result`、`PendingSwitch`、`ConnectionsLandingState`、`GatewayRecord`、`renderGatewayList`、`desktopPeerAddress`、`remoteHostValidation`、`useAndroidGatewaySwitch` 等）在 Android Java、离线页与 Web 业务代码中 **Android V3 残留命中数为 0**（仅保留 PC 本机公网中继管理自身的 `RemoteGatewaysCard.vue`/`remoteAccessBridge.ts` 4 处合法调用）。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `src/conflua/application/remote_access/peer_service.py` 降至 193 行，零 `getattr`/`TypeError` 反射兜底，单一常量定义，`store.py` 单写事务 `upsert_peer`，`pytest` 1007 passed + `mypy`/`ruff` 全绿。 |
| A02 | 通过 | `ServerProfiles.java` 零 `gateways` Map/`GatewayRecord`/`ActivationResult`、`buildShellInfoJson()` 零旧字段；保留一次性 `migrateLegacyGateways()` 并在 `persist()` 清理全部 5 个旧键（`ServerProfilesTest.java` 验证）。 |
| A03 | 通过 | `MainActivity.java` 从 1,928 行压缩至 974 行（-954 行），彻底删除 V3 网关切换引擎，独立抽离 `DeviceConnectionController.java` 并通过 `DeviceConnectionControllerTest.java` 覆盖并发取消、并行选路、总超时与 Android 37 拒权回退 Gate。 |
| A04 | 通过 | `GateOfflinePage.java` 与 `mobile/www/index.html`（同步至 `assets/public/index.html`）严格对齐 7 个纯 V4 函数与 9 个动作路径，零 V3 死代码，双文件 SHA-256 均为 `FD05CC0128F91D7CCAACF4573FEBFBFBC949DCA4F548D11FBE04D72B61F42058`，内联 JS 语法校验通过。 |
| A05 | 通过 | 彻底删除 3 个冗余源码模块与 3 个废弃测试；`capacitorShell.ts` 降至 782 行（零 V3 兼容字段/方法）；`RemoteHostsSettingsCard.vue` 从 1,470 行拆解至 407 行（≤ 450 行）；成对清理 54 个死 i18n Key 且 `i18n.test.ts` 通过。 |
| A06 | 通过 | Python、Android、Web 全量自动化测试/类型/Lint/格式检查与 `git diff --check` 在合流后全部通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `.\.venv\Scripts\pytest.exe tests/unit` | 通过：`1007 passed in 54.36s` |
| `.\.venv\Scripts\mypy.exe src tests` | 通过：`Success: no issues found in 402 source files` |
| `.\.venv\Scripts\ruff.exe check .` | 通过：`All checks passed!` |
| `.\.venv\Scripts\ruff.exe format --check .` | 通过：`915 files already formatted` |
| `. D:\ProgramFiles\Android\use-android-env.ps1; Set-Location mobile\android; .\gradlew.bat testDebugUnitTest --rerun-tasks` | 通过：`BUILD SUCCESSFUL in 6s`，`9 suites / 49 tests / 0 failures / 0 errors / 0 skipped` |
| 离线页双文件 SHA-256 & 内联 JS 语法校验 | 通过：双文件均为 `FD05CC0128F91D7CCAACF4573FEBFBFBC949DCA4F548D11FBE04D72B61F42058`，内联 JS 语法 OK |
| `Set-Location web; .\node_modules\.bin\vitest.cmd run` | 通过：`104 passed (104)` / `769 passed (769)` |
| `Set-Location web; .\node_modules\.bin\vue-tsc.cmd --noEmit` | 通过：0 errors |
| `Set-Location web; .\node_modules\.bin\eslint.cmd .` | 通过：0 errors, 0 warnings |
| `Set-Location web; .\node_modules\.bin\prettier.cmd --check .` | 通过：`All matched files use Prettier code style!` |
| 跨端纯 V4 契约与禁用 V3 符号扫描 | 通过：19 桥接方法、7 离线页全局函数、9 动作路径 100% 匹配，Android V3 残留 0 命中 |
| `git diff --check` | 通过：无空白错误或冲突标记 |

## Risks and conclusion / 风险与结论

- **升级注意（已知决策结果）**：因采用纯 V4 零历史兼容字段方案，发布新版 Android APK 时需同步部署新版 Web/PC 端静态资源；旧版 APK 覆盖升级至新版 APK 时的历史 SharedPreferences LAN 网关、自定义 HTTPS 引导源与 Web `knownInstances` 均保留一次性自动迁移。
- **未在本机自动化验证的真机项**：Android 37 实机系统级 `ACCESS_LOCAL_NETWORK` 权限弹窗与真实手机 WebView 跨 Origin 重载/冷启动需在实机做冒烟确认。
- **结论**：本轮全栈架构熵减已完整达成所有减熵与零兼容目标，并通过三端全量质量门禁，准予收口；等待用户确认是否暂存并提交至本地 `develop` 分支。
