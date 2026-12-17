# Intent / 意图：android-notifications-and-background

最后修改时间: 2026-12-17 15:54:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景与痛点**：
  - Android 移动端（`mobile/android/`）当前未声明 `POST_NOTIFICATIONS` 权限，也无原生通知渠道与后台保活选项。
  - 用户通过手机远程查看 PC 上并行运行的 Agent 任务时，一旦切出应用或锁屏，无法及时收到 Agent 完成汇报/`@用户` 的通知提醒，且 WebView 切后台后易被系统挂起导致切回时断链重连。
- **目标**：
  - 复用 SpecFlow #1 的消息深链（`/channel/:channelId?seq=N`）与 SpecFlow #2 的统一到达提醒信号，通过 `AndroidShellBridge.java` 落地 Android 原生通知栏提醒与可选前台保活服务，提供清晰权限引导与零打扰开关。

## Scope / 范围

- **本轮交付范围（Android 原生壳 `mobile/` + 前端 `web/` 轻桥接 + 帮助文档 `help/`）**：
  1. **原生通知权限与渠道**：声明 Android 13+ `POST_NOTIFICATIONS` 并在用户开启提醒时动态申请；注册独立通知渠道（消息提醒渠道 + 低优先级前台保活渠道）。
  2. **JS→Android 通知桥接与点击直达**：扩展 `AndroidShellBridge.java` 与 `web/src/services/capacitorShell*.ts` 接收提醒载荷（设备 ID、项目名、频道 ID、消息 seq、摘要），应用处于后台时弹出系统通知，点击通知通过既有 `DeviceConnectionController.java` + `DeviceTargetRoutePolicy.java` 白名单路由直达目标设备与 `/channel/:channelId?seq=N`。
  3. **可选前台保活服务**：在 Android 客户端设置（`LocalHubPage.java` / `ClientPreferencesStore.java`）新增「后台保持连接」开关（默认关闭），开启后拉起合规 Foreground Service（声明合法 `foregroundServiceType` 并附常驻低打扰状态通知与关闭按钮），降低切后台断链概率。
- **不在本轮范围**：
  - 不接入第三方云厂商离线推送（FCM/极光等），保持 Conflua 私有自托管零外网依赖架构。

## Acceptance criteria / 验收标准

- A01：Android 13+ 开启通知提醒时正确发起运行期权限申请，拒绝后清晰提示且不影响其他功能。
- A02：App 切后台期间收到 Agent 新回复提醒后弹出原生通知，点击通知安全校验目标设备与路径并直达对应频道/消息。
- A03：可选前台保活服务可按设置启停，关闭开关或停止服务后正确释放资源、无常驻残留。
- A04：Android 单元测试（涵盖路由安全校验、桥接载荷校验、偏好持久化）、编译及 Web 门禁与帮助文档通过。

## Workload and decomposition / 工作量与拆分

- 排在第三波次（依赖 SpecFlow #1 深链与 SpecFlow #2 统一提醒事件），拆分为前端桥接与触发适配、Android 通知管理与点击直达、Android 可选前台保活服务、联调验收。

## Questions and decisions / 未决问题与决定

- **D01（隐私与电量默认策略）**：前台保活服务默认关闭、由用户显式开启，避免未经许可常驻耗电。

## Risks and review / 风险与审查记录

- **风险**：Android 14+ 对 `foregroundServiceType` 与运行期权限校验极严，需严格对齐 `targetSdk` 规范并在 `Plan` 阶段核验 `build.gradle`。
- **用户授权与来源**：频道 `0SJ7226KM03SQ` 消息 `#23` → `#25` → `#26` 已接受拆分，排在第三波次推进。
