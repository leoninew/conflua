# Verification / 验证：unified-device-connections

最后修改时间: 2026-12-11 17:07:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **意图与计划对齐结论**：已按 `docs/intent/20261211-unified-device-connections.md` 与 `docs/plan/20261211-unified-device-connections.md`（`rev1`，基线 `develop` @ `827d705`）完成「统一设备与多通道聚合（方案 B）」全栈实施，覆盖 PC Python 后端（`src/conflua/`、`tests/`）、Android 原生壳与离线页（`mobile/`）、Web 前端（`web/`）以及开发/使用文档（`mobile/README.md`、`help/content/guide/remote-access.md`）。未触碰 `gate/`，保留 Android Thin-Shell 远程静态前端与按 Origin 隔离的 `WebViewProfile` / Cookie / `WebViewEgress` 安全边界，未执行 `git commit` / `git push`。
- **子任务与深度审查合流记录**：
  - **`T01`（`0SGBJ8YH402KP` / `A02-T01-r1`，`后端开发`）**：已通过真实 diff 审查并接受。实现 `POST /local/remote-peers` 非阻塞 LAN 2.5s 探测与离线留存、同通道幂等去重、同 `instance_id` 设备名同步、`DELETE ?scope=endpoint|device` 原子删除与短超时探测（LAN 3.0s / Gate 8.0s）。
  - **`T03`（`0SGBJ95F8013G` / `A02-T03-r1`，`前端开发`）**：已通过真实 diff 审查并接受。实现统一地址解析器与按 `instanceId` 设备聚合模块、`ConnectionsPage.vue` 移除网关卡片、`RemoteHostsSettingsCard.vue` / `DesktopPeerDialog.vue` / `DesktopPeerSwitcher.vue` 统一设备列表与多通道操作、`SettingsPage.vue` / `RemoteGatewaysCard.vue` 收口为纯 PC 本机公网中继、Android V4 桥接与 H5 适配。
  - **`T02`（`0SGBJ944R034P` / `A02-T02-r1`，`打杂` 初始实现）→ 经三轮深度审查修复后接受**：
    1. **主责首轮真实 diff 审查修复（8 项）**：修复多台 PC 共用同一公网 Gate Origin 导致 `endpointId` 冲突；修复 `mergeMatchingDevices` 误吞无关离线 LAN 设备；修复无 Cookie 原生探测将持久化 `authorized` 状态洗回 `unpaired`；修复合并后 `request.deviceId` 失效；修复新增未命名设备名称被清空；修复旧 LAN 迁移中途调用 `persist()` 覆盖 `active_gateway_id`；修复离线页 `<button>` 嵌套与添加后未自动连接。
    2. **`T11 / T02-R1`（`0SGBSRRR000WS`，`后端开发` 独立 Java 深度审查修复 6 项）**：修复 `GatewayReachabilityProbe` 单次 `InputStream.read()` 分块截断风险及未校验 `state`/未清洗控制字符；修复 V3 HTTPS 活跃用户升级与 `restoreDefaultGateway(true)` 被误劫持激活 LAN 设备；修复离线 LAN 归并遗留重复副本；修复 `MainActivity` 异步 `allOf` 无总超时上限、`onDestroy()` 竞态、`fromPanel` 同源快路径未关闭离线页及 Android 37 拒绝本地网络权限后未自动回退同设备 Gate 通道；修复 `GateUrlPolicy.isPureHttpsOrigin` 遗漏 `/static/`；修复 `ServerProfiles.removeGateway` 多通道活跃 LAN 保护与 `sanitizeLabel` 控制字符清洗。
    3. **`T12 / T02-R2`（`0SGBSRTJM005P`，`前端开发` 独立离线页与 V4 契约深度审查修复 11 项 + Java 侧跨端对齐 5 项）**：修复离线页删除确认先清空 `deletingEndpointId` 导致单通道删除误删整台设备的 P0 缺陷、完善弹窗文案/错误码映射/预览校验/V3 回退与窄屏热区，并同步拷贝至 `assets/public/index.html`；修复 `capacitorShell.ts` 响应式 `androidShellRevision`、`onRemoteRevoked` 即时回写 Android `authState`、`deviceDirectory.ts` 放行 `/static/?instance=` 对齐；主责顺手合流前端报出的全部 5 项剩余 Java 契约点（单通道探测保留精确错误码 `gateway_timeout`/`gateway_ssl_error`/`gateway_http_error`/`gateway_unreachable`、离线面板同步失败 `not_found` 回传 `showActionResult`、`removeDeviceEndpoint` 清理双通道残留遗留 LAN 网关、`retryGate()` / `reloadActiveGateway()` 改用 `activeEntryUrl()`、以及 `bootstrapOrigin()` 保留老用户自定义 HTTPS Gate 引导源便于首屏迁移 `knownInstances`）。
  - **`T04`（`0SGBJDMQ401EW` / `A02-T04-r1`，`产品` 主责集成验收）**：完成上述三端集成修平、`mobile/README.md` 与 `help/content/guide/remote-access.md` 文档更新及全量三端门禁复测。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `web/src/domains/remote/ConnectionsPage.vue` 已移除 `<RemoteGatewaysCard>`，三端统一呈现单层设备列表（PC 置顶「本机」）与单一「+ 添加设备」入口；`web/src/domains/remote/DesktopPeerSwitcher.vue` 管理入口统一指向 `/connections`。 |
| A02 | 通过 | `web/src/domains/remote/deviceDirectory.ts`、`mobile/android/.../GateUrlPolicy.java` 与 `mobile/www/index.html` 均支持自动识别 LAN（含 `/static/`）与 Gate（含 `?instance=<id>`，兼容 `/remote/pair` 与 `/static`），纯 HTTPS 无 `instance` 统一返回 `missing_instance_id` 并展示清晰引导文案（单测 `deviceDirectory.test.ts`、`GateUrlPolicyTest.java` 验证）。 |
| A03 | 通过 | PC 后端 `POST /local/remote-peers` 离线/异常照常 `201` 留存且同通道幂等去重（`test_peer_service.py`、`test_local_remote_peers.py`）；Web `DesktopPeerDialog.vue` 移除离线前置阻断；Android `performAddDevice` 先持久化再探测且离线仍留存设备（`ServerProfilesTest.java`、`RemoteHostsSettingsCard.vue` 验证）。 |
| A04 | 通过 | PC 端后端同 `instance_id` 名称同步与 `scope=device` / `scope=endpoint` 删除已验证，前端 `aggregatePeerDevices` 按 `instanceId` 聚合多通道卡片与徽章；Android `ServerProfiles` 支持多台 PC 同 Gate Origin 隔离、离线 LAN 首次探测自动按 `instanceId` 归并、整设备重命名、删单通道与删整台设备（`ServerProfilesTest.java`、`deviceDirectory.test.ts`、`remotePeersApi.test.ts` 验证）。 |
| A05 | 通过 | Web `resolvePreferredChannel` / `probePreferredPeerTarget` 与 Android `MainActivity.chooseEndpoint` 严格实现 `LAN(authorized) > Gate(authorized) > LAN(online) > Gate(online)` 选路（含 Android 持久化 `authState` 不被无 Cookie 探测洗掉）；设备菜单保留按单通道连接/配对与移除；聊天室运行期无后台自动切源重载。 |
| A06 | 通过 | `web/src/domains/settings/SettingsPage.vue` 与 `RemoteGatewaysCard.vue` 将 PC「设置 → 连接」收口为本机「局域网」「公网中继」「已授权设备审批」，且 `RemoteHostsSettingsCard.vue` 已彻底移除 `filterLocalPeersByGateway`（`settingsNavigation.test.ts` 验证）。 |
| A07 | 通过（静态与单测通过；真机交互待手动复测） | `ServerProfiles.java` 保留 `webViewProfile()` / `WebViewEgress` 与 `clientPreferences`；`activeEntryUrl()` 直达活跃通道或保留自定义 HTTPS Gate 引导源至 `/connections`；`remoteNavigation.ts` 首屏守卫前执行 `migrateLegacyKnownInstancesToAndroid()`；离线页双文件字节级一致且单测 58 passed / Web 783 passed。真机 Android 37 本地网络权限系统弹窗与真实 WebView 跨源重载需实体手机验证。 |
| A08 | 通过 | Python 后端、Android Gradle 与 Web 前端全量测试/类型/Lint/格式检查及 `git diff --check` 均在最终修改后一次性通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `.\.venv\Scripts\pytest.exe tests/unit` | 通过：`1007 passed in 66.01s` |
| `.\.venv\Scripts\mypy.exe src tests` | 通过：`Success: no issues found in 402 source files` |
| `.\.venv\Scripts\ruff.exe check .` | 通过：`All checks passed!` |
| `.\.venv\Scripts\ruff.exe format --check .` | 通过：`910 files already formatted` |
| `. D:\ProgramFiles\Android\use-android-env.ps1; Set-Location mobile\android; .\gradlew.bat testDebugUnitTest --rerun-tasks` | 通过：`BUILD SUCCESSFUL`，`9 suites / 58 tests / 0 failures / 0 errors / 0 skipped` |
| 离线页双文件 SHA-256 校验 & 内联 JS 语法校验 | 通过：`mobile/www/index.html` 与 `mobile/android/app/src/main/assets/public/index.html` 均为 `4D66634A597E3E706733F16F40E46DAFA4FD77C7652E6D7D04124138F06131FC`，内联 `<script>` 语法检查通过 |
| `Set-Location web; .\node_modules\.bin\vitest.cmd run` | 通过：`106 passed (106)` / `783 passed (783)` |
| `Set-Location web; .\node_modules\.bin\vue-tsc.cmd --noEmit` | 通过：0 errors |
| `Set-Location web; .\node_modules\.bin\eslint.cmd .` | 通过：0 errors, 0 warnings |
| `Set-Location web; .\node_modules\.bin\prettier.cmd --check .` | 通过：`All matched files use Prettier code style!` |
| `git diff --check` | 通过：无空白错误或冲突标记 |

## Risks and conclusion / 风险与结论

- **未在本机自动化验证的真机项目**：
  1. Android 37 实机系统级 `ACCESS_LOCAL_NETWORK` 权限弹窗、拒绝后自动回退 Gate 通道以及二次授权恢复；
  2. 真实 Android WebView 在公网 HTTPS Gate 与局域网 HTTP 设备之间跨 Origin 重载时的 Cookie 隔离、冷启动 `activeEntryUrl()` 跳转及升级自 V3 安装包后的真实 `localStorage.knownInstances` 迁移链路；
  3. 桌面 pywebview 与公网 Gate 真实联调（建议按 `mobile/README.md` 与 `help/content/guide/remote-access.md` 的双模检查清单做一轮实机冒烟）。
- **结论**：本轮「统一设备与多通道聚合（方案 B）」已完整落地并通过全部自动化单测、类型、静态检查与多轮跨角色深度代码审查，准予验收收口；等待用户确认是否暂存并提交至本地 `develop` 分支。
