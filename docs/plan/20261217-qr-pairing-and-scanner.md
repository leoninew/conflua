# Plan / 计划：qr-pairing-and-scanner

最后修改时间: 2026-12-17 16:58:00

## Review status / 审查状态

Accepted (`rev1`)

## Links / 关联文档

- Intent: [20261217-qr-pairing-and-scanner.md](../intent/20261217-qr-pairing-and-scanner.md)
- Tasks:
  - [T01-web-offline-qr-code-and-local-address-dialog.md](../task/20261217-qr-pairing-and-scanner/T01-web-offline-qr-code-and-local-address-dialog.md)
  - [T02-android-camera-qr-scanner-and-hub-integration.md](../task/20261217-qr-pairing-and-scanner/T02-android-camera-qr-scanner-and-hub-integration.md)
  - [T03-qr-pairing-help-docs-sync.md](../task/20261217-qr-pairing-and-scanner/T03-qr-pairing-help-docs-sync.md)
  - [T04-lead-review-and-cross-platform-verification.md](../task/20261217-qr-pairing-and-scanner/T04-lead-review-and-cross-platform-verification.md)

## Architecture and frozen interfaces / 架构与冻结接口

### 1. 安全边界与载荷规范（D01 红线）

- 二维码载荷**严格限定为标准连接地址 URL**：
  - 局域网（LAN）：`http://<lan-ip>:<port>`（或合法本地网络 HTTPS origin，不含查询参数与片段）
  - 公网网关（GATE）：`https://<gate-host>/remote/pair?device=<serverDeviceId>`（或 `https://<gate-host>/?device=<serverDeviceId>`）
- **严禁**在二维码中携带长期凭据、设备私钥、免审批令牌或任何绕过 PC 人工确认的字段；扫码后新设备仍须走既有配对确认与授权流程。
- Android 端扫码后必须统一经 `QrPayloadParser.parseScannedPayload(raw)` → `GateUrlPolicy.parseDeviceAddress(...)` 校验，拒绝非法协议（`javascript:`/`file:`/`intent:`/`data:`）、含控制字符/换行、含用户信息 `user:pass@`、含非预期 query/fragment 或无 `?device=` 的纯公网 HTTPS origin。

### 2. PC 端零依赖离线二维码生成与弹窗展示（`T01`）

- 新增 `web/src/utils/qrCode.ts`（零外部依赖、纯 TypeScript ISO/IEC 18004 QR Code 编码器）：
  - Byte 模式 + 纠错等级 `M`（15% 容错），完整支持 Version 1–10（最大 213 UTF-8 字节，完全覆盖 LAN / GATE URL）：
    - GF(256)（生成多项式 `0x11D`）Reed-Solomon 纠错码生成与多块交织；
    - 定位图形（7×7 Finder + 白分隔）、时序图形、暗模块 `(4*version + 9, 8)`、校正图形（V2–V10 ISO 标准位置）、版本信息（V7–V10）；
    - 全部 8 种掩码（0–7）标准惩罚分评估选优与 15-bit BCH(15,5) 格式信息（异或 `0x5412`）。
  - 冻结导出：
    - `export interface QrMatrix { readonly version: number; readonly size: number; readonly modules: readonly (readonly boolean[])[]; }`
    - `export interface QrSvgGeometry { readonly version: number; readonly size: number; readonly quietZone: number; readonly viewBox: string; readonly pathData: string; }`
    - `export function encodeQrMatrix(text: string): QrMatrix`
    - `export function renderQrSvg(text: string, options?: { quietZone?: number }): QrSvgGeometry`（默认 `quietZone = 4`，单 `<path>` 矢量绘制）
- 新增 `web/src/components/QrCodeSvg.vue`：
  - Props：`value: string`、`label: string`、`size?: number`（默认 `176`）、`quietZone?: number`（默认 `4`）。
  - 亮/暗双主题均固定白底（`#ffffff`）+ 深黑模块（`#0f172a`）+ 4 模块留白与轻边框，确保深色模式下手机相机高对比易扫。
- `web/src/components/AppIcon.vue`：新增 `qr-code`（`@lucide/vue` `QrCode`）。
- `web/src/domains/remote/LocalConnectionAddressDialog.vue`：
  - 保留既有 LAN/GATE 地址行、在线状态与复制按钮；
  - 在至少存在 1 个可用 URL（`resolved.lan.url` 或 `resolved.gate.url`）时，在地址列表下方展示克制的二维码卡片：
    - 当两个通道均有可用 URL 时，提供紧凑的 `局域网 / LAN` 与 `网关 / GATE` 切换分段控件（默认优先选中在线通道，LAN 在线优先，其次 GATE 在线，否则取首个可用 URL）；同时在各地址行提供轻量的 `qr-code` 切换按钮以便直观选中对应二维码；
    - 展示 `<QrCodeSvg>`、当前通道标签与 URL 说明文字，以及「使用手机端 Conflua 扫码连接，首次连接仍需在本机确认授权」提示。
- `web/src/i18n/zh-CN.ts` & `web/src/i18n/en.ts` 新增冻结 key：
  - `remoteAccess.qrTitle`、`remoteAccess.qrHint`、`remoteAccess.qrShowChannel`、`remoteAccess.qrAriaLabel`

### 3. Android 原生相机扫码、权限与 Local Hub 集成（`T02`）

- 依赖选型：`mobile/android/app/build.gradle` 仅新增轻量纯 Java 解码核心 `implementation "com.google.zxing:core:3.5.3"`（无 Play Services、无原生 `.so`、离线解码）。
- 权限与清单（`mobile/android/app/src/main/AndroidManifest.xml`）：
  - `<uses-permission android:name="android.permission.CAMERA" />`
  - `<uses-feature android:name="android.hardware.camera.any" android:required="false" />`
  - 注册 `<activity android:name=".QrScannerActivity" android:exported="false" android:screenOrientation="portrait" android:theme="@style/AppTheme.NoActionBar" />`
- 新增 `QrPayloadParser.java`（纯 Java，无 Android 运行时强耦合）：
  - `ParseResult`（`ok`、`normalizedAddress`、`mode`、`origin`、`serverDeviceId`、`errorCode`）：调用 `GateUrlPolicy.parseDeviceAddress` 严格校验，规范化输出 `lan`（`origin`）或 `gate`（`origin + "/remote/pair?device=" + serverDeviceId`）。
  - `decodeLuminanceQr(byte[] yPlane, int width, int height)`（`PlanarYUVLuminanceSource` + `HybridBinarizer` + `QRCodeReader`，限定 `BarcodeFormat.QR_CODE` + `UTF-8`）与 `decodeRgbQr(int[] pixels, int width, int height)`（供单测与位图解码复用）。
- 新增 `QrScannerActivity.java`：
  - 基于 Android 标准 `Camera2`（`CameraManager` + `TextureView` + `ImageReader(YUV_420_888)` + 后台 `HandlerThread`），支持顶部关闭/返回按钮、取景框遮罩与引导文案、手电筒开关（若相机支持 `FLASH_INFO_AVAILABLE`）；
  - 节流解码（约 150ms），正确按 `rowStride` 提取 Y 平面；
  - 识别到非法二维码时在扫描页内展示提示（2s 冷却）不异常退出，继续等待有效码；识别到合法 Conflua 地址时通过 `RESULT_OK` + `EXTRA_SCANNED_ADDRESS` 返回并立即释放相机资源；相机不可用/打开失败时通过 `RESULT_CANCELED` + `EXTRA_SCAN_ERROR` 安全返回。
- Local Hub 与 `MainActivity` 接线：
  - `mobile/hub/`（`template.html`、`src/actions.ts`、`src/i18n.ts`、`src/main.ts`、`src/renderModals.ts`、`styles/*.css`）并重新执行 `pnpm --dir mobile build:hub` 生成 `mobile/www/index.html`：
    - 在 `#modal-add` 设备地址区域及连接管理底栏提供克制的「扫一扫 / Scan QR」按钮，触发 `sendAction("/scan-qr")`；
    - 暴露 `window.applyScannedDeviceAddress(address)`（填充 `#input-origin`、更新预览并自动走 `submitAdd` 触发既有探测与配对流程）与 `window.showQrScanError(code, message)`（优雅打开/保留添加设备弹窗并展示权限拒绝/相机不可用提示，保留手输路径）。
  - `LocalHubPage.java`、`LocalHubCoordinator.java`、`MainActivity.java`、`values/strings.xml`、`values-en/strings.xml`：
    - `LocalHubCoordinator` 处理 `"/scan-qr"` → `host.startQrScan()`；
    - `MainActivity` 动态检查/申请 `Manifest.permission.CAMERA`：授权则启动 `QrScannerActivity`，拒绝则调用 `localHubCoordinator.showQrScanError("camera_permission_denied", getString(R.string.camera_permission_required))` 不崩溃；
    - 扫码回传结果在 `MainActivity` 二次经 `QrPayloadParser.parseScannedPayload` 纵深校验后回调 `localHubCoordinator.applyScannedAddress(...)`。

### 4. 帮助文档同步（`T03`）

- 同步更新 `help/content/multi-device/mobile.md`、`help/content/en/multi-device/mobile.md`、`help/content/multi-device/networking-security.md`、`help/content/en/multi-device/networking-security.md`，说明 PC 端「本机连接地址」二维码、Android 端扫一扫连接、相机权限与拒权回退手输，以及首次配对仍需 PC 确认的安全原则。

## Parallelism and dependency waves / 并行与依赖波次

- **Wave A（三路同时并行，零文件重叠）**：
  - `UX4-T01`（`前端开发-1`）：Web 零依赖离线 QR 编码器 + `QrCodeSvg` + `LocalConnectionAddressDialog` + i18n + 单测
  - `UX4-T02`（`移动端开发`）：Android ZXing core + `QrPayloadParser` + `QrScannerActivity` + `MainActivity`/`LocalHub*` + `mobile/hub/*` 构建 + JUnit 单测
  - `UX4-T03`（`前端开发-3`）：4 篇中英文帮助文档同步
- **Wave B（Lead 独立审查验收）**：
  - `UX4-T04`（`产品`）：真实 diff 审查 + Web 全量门禁 + Mobile Hub 类型检查 + Android JUnit 与 Debug 编译全量验证 + 跨端二维码可解码性验证 + 验收报告
