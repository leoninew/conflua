# Intent / 意图：qr-pairing-and-scanner

最后修改时间: 2026-12-17 15:54:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景与痛点**：
  - 当前移动设备或新电脑连接 PC 主机时，需在 `LocalConnectionAddressDialog.vue` 复制局域网 IP / GATE 网关地址并在 Android 端 `DeviceAddCoordinator.java` 手动输入地址和配对码，操作繁琐且易输错，尤其在局域网 IP 变化后重复配置成本高。
- **目标**：
  - 在 PC 端「本机连接地址」弹窗生成清晰可扫的连接二维码，并在 Android 原生壳补齐相机权限与扫码能力，实现「一扫即连 / 一扫进入配对」的极简跨端连接闭环，同时严守既有 `GateUrlPolicy` 与本地授权确认安全边界。

## Scope / 范围

- **本轮交付范围（Web 前端 `web/` + Android 原生壳 `mobile/` + 帮助文档 `help/`）**：
  1. **PC 端连接二维码展示**：在 `web/src/domains/remote/LocalConnectionAddressDialog.vue` 为每个可用 LAN 地址与 GATE 地址提供二维码展示（轻量纯前端 SVG/Canvas 二维码生成，离线可用不请求外网服务），并兼容亮/暗主题高对比留白（Quiet Zone）。
  2. **二维码载荷规范与安全校验**：二维码仅编码标准连接 URL（LAN 地址或 GATE `https://.../?device=<serverDeviceId>`，绝不嵌入长期凭据或绕过人工确认的令牌）；Android 端复用 `GateUrlPolicy.java` 与 `EndpointRouteSelector.java` 严格校验协议、主机与设备 ID 格式。
  3. **Android 原生相机扫码接入**：在 `mobile/android/app/src/main/AndroidManifest.xml` 声明相机权限（运行期动态申请，拒绝时优雅引导或退回手输），在「添加设备」入口提供扫码按钮，扫描成功自动填充并走既有 `DeviceAddCoordinator.java` 探测与配对流程。
- **不在本轮范围**：
  - 不绕过 PC 端配对审批安全流程（扫码仅免除手敲地址与设备 ID，首次设备仍需正常完成配对确认）。

## Acceptance criteria / 验收标准

- A01：PC 端 `LocalConnectionAddressDialog.vue` 离线准确生成 LAN 与 GATE 地址二维码，支持切换地址与暗黑模式下清晰可扫。
- A02：Android 添加设备界面支持动态申请相机权限并扫码识别 Conflua LAN/GATE 地址，识别非法/非白名单 URL 时安全拒绝并提示原因。
- A03：扫码合法地址后自动进入既有主机探测、添加与配对流程，拒绝相机权限不崩溃并保留手输路径。
- A04：Web 全量门禁与 Android 单元测试 + 编译验证及中英文帮助文档同步通过。

## Workload and decomposition / 工作量与拆分

- 排在第二波次，待细化 `Plan` 时拆分为 PC 二维码编码与弹窗 UI、Android 扫码载荷解析与 `GateUrlPolicy` 单测、Android 相机扫码 UI 与 `DeviceAddCoordinator` 集成、整体验收与文档。

## Questions and decisions / 未决问题与决定

- **D01（安全红线）**：二维码不携带免审批长期密钥，仅承载标准连接入口地址，保持既有设备授权模型不变。

## Risks and review / 风险与审查记录

- **风险**：Android 扫码库（ZXing / MLKit）对 APK 体积与离线编译的影响需在 `Plan` 阶段选型核验（优先轻量离线无 Google Play Services 强依赖方案）。
- **用户授权与来源**：频道 `0SJ7226KM03SQ` 消息 `#23` → `#25` → `#26` 已接受拆分，排在第二波次推进。
