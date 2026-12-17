# Task / 任务：T02-android-camera-qr-scanner-and-hub-integration

最后修改时间: 2026-12-17 16:58:00

## Task status / 任务状态

In Progress（待验收）

## Links / 关联文档

- Plan: [20261217-qr-pairing-and-scanner.md](../../plan/20261217-qr-pairing-and-scanner.md)
- Intent: [20261217-qr-pairing-and-scanner.md](../../intent/20261217-qr-pairing-and-scanner.md)

## Goal / 目标

在 Android 原生壳与 Local Hub 中补齐相机权限、原生 Camera2 + ZXing core 离线扫码页、基于 `GateUrlPolicy` 的严格载荷校验与「一扫即连/自动进入探测与配对」闭环，确保拒绝权限与非法二维码优雅降级不崩溃。

## Scope and boundaries / 范围与边界

- **仅允许创建/修改以下文件**：
  - `mobile/android/app/build.gradle`（新增 `com.google.zxing:core:3.5.3`）
  - `mobile/android/app/src/main/AndroidManifest.xml`
  - `mobile/android/app/src/main/java/cn/preflite/conflua/QrPayloadParser.java`（新增）
  - `mobile/android/app/src/main/java/cn/preflite/conflua/QrScannerActivity.java`（新增）
  - `mobile/android/app/src/main/java/cn/preflite/conflua/LocalHubPage.java`
  - `mobile/android/app/src/main/java/cn/preflite/conflua/LocalHubCoordinator.java`
  - `mobile/android/app/src/main/java/cn/preflite/conflua/MainActivity.java`
  - `mobile/android/app/src/main/res/values/strings.xml`
  - `mobile/android/app/src/main/res/values-en/strings.xml`
  - `mobile/android/app/src/test/java/cn/preflite/conflua/QrPayloadParserTest.java`（新增）
  - `mobile/android/app/src/test/java/cn/preflite/conflua/LocalHubPageTest.java`（按需扩展）
  - `mobile/hub/template.html`、`mobile/hub/src/*`、`mobile/hub/styles/*`、`mobile/www/index.html`（通过 `pnpm --dir mobile build:hub` 生成）
  - 本任务单（回填交付证据）
- **禁止修改**：`web/`、`src/`、`help/`；禁止运行 `git commit` / `git push`。

## Implementation details / 实施要求

1. **依赖与权限**：
   - `mobile/android/app/build.gradle` 增加 `implementation "com.google.zxing:core:3.5.3"`；
   - `AndroidManifest.xml` 声明 `CAMERA` 权限、`<uses-feature android:name="android.hardware.camera.any" android:required="false" />` 并注册 `QrScannerActivity`（`exported="false"`、`@style/AppTheme.NoActionBar`）。
2. **`QrPayloadParser.java`**：
   - 实现 `parseScannedPayload(String rawPayload)`：长度/控制字符守卫 + 严格复用 `GateUrlPolicy.parseDeviceAddress` 与 `isPureHttpsOrigin`，仅接受合法 LAN 或带合法 `?device=` 的 GATE 地址并输出规范化 URL；拒绝 `javascript:`/`file:`/`intent:`/含凭据 URL/纯 HTTPS origin/空值等；
   - 实现 `decodeLuminanceQr(byte[] yPlane, int width, int height)` 与 `decodeRgbQr(int[] pixels, int width, int height)`（使用 ZXing `QRCodeReader` + `HybridBinarizer`，限定 `BarcodeFormat.QR_CODE`）。
3. **`QrScannerActivity.java`**：
   - 使用标准 Android `Camera2` + `TextureView` + `ImageReader(ImageFormat.YUV_420_888)` + 后台 `HandlerThread` 实现稳定取景与 ~150ms 节流解码（正确处理 `rowStride`）；
   - 提供关闭按钮、取景框提示与可选闪光灯开关；
   - 扫到非 Conflua 二维码时页内提示并继续扫码（2s 冷却不退出）；扫到合法 Conflua 地址返回 `RESULT_OK` + `EXTRA_SCANNED_ADDRESS`；相机不可用/异常返回 `RESULT_CANCELED` + `EXTRA_SCAN_ERROR` 且正确释放所有相机与线程资源。
4. **Local Hub + `LocalHubCoordinator` + `MainActivity`**：
   - `mobile/hub/` 在「添加设备」弹窗与连接页底栏提供克制的「扫一扫 / Scan QR」入口（触发 `sendAction("/scan-qr")`），新增 `window.applyScannedDeviceAddress(address)`（填充地址、刷新预览并自动 `submitAdd` 走既有 `DeviceAddCoordinator` 探测与配对）与 `window.showQrScanError(code, message)`（打开/保留添加设备弹窗展示错误并保留手输输入）；执行 `pnpm --dir mobile build:hub` 同步产物 `mobile/www/index.html`。
   - `MainActivity` 动态检查并请求 `CAMERA` 权限，拒绝时通知 `LocalHubCoordinator.showQrScanError(...)` 绝不崩溃；收到扫码结果后再经 `QrPayloadParser.parseScannedPayload` 二次校验并交由 `LocalHubCoordinator.applyScannedAddress(...)`。
5. **单元测试（`QrPayloadParserTest.java`）**：
   - 覆盖合法 LAN、合法 GATE（`/` 与 `/remote/pair`）、纯 HTTPS 缺 `device`、非法协议/XSS/控制字符/含凭据 URL/截断/超长字符串，以及使用 ZXing `QRCodeWriter` 生成真实二维码位图再经 `decodeRgbQr` + `decodeLuminanceQr` + `parseScannedPayload` 端到端闭环解码断言！

## Acceptance criteria / 验收标准

- `pnpm --dir mobile typecheck:hub` 与 `pnpm --dir mobile build:hub` 通过。
- `uv run --locked --no-sync python scripts/android_run.py test --profile dev` 全部 JUnit 单测（含新增 `QrPayloadParserTest`）编译并运行通过。
- `git diff --check` 通过。

## Delivery log / 交付记录

- **已完成实现（2026-12-17）**：
  - `mobile/android/app/build.gradle`：新增轻量纯 Java 解码依赖 `com.google.zxing:core:3.5.3`。
  - `mobile/android/app/src/main/AndroidManifest.xml`：声明 `android.permission.CAMERA` 与 `<uses-feature android:name="android.hardware.camera.any" android:required="false" />`，注册 `QrScannerActivity`（`exported="false"`、`portrait`、`@style/AppTheme.NoActionBar`）。
  - `mobile/android/app/src/main/java/cn/preflite/conflua/QrPayloadParser.java`：实现 `parseScannedPayload`（长度/控制字符守卫 + 严格复用 `GateUrlPolicy.parseDeviceAddress` 与 `isPureHttpsOrigin` 校验并规范化 LAN/GATE 地址）及 `decodeLuminanceQr` / `decodeRgbQr`（ZXing `QRCodeReader` + `HybridBinarizer`，限定 `BarcodeFormat.QR_CODE` 与 `UTF-8`）。
  - `mobile/android/app/src/main/java/cn/preflite/conflua/QrScannerActivity.java`：基于 Android `Camera2` + `TextureView` + `ImageReader(YUV_420_888)` + 后台 `HandlerThread` 实现取景与 ~150ms 节流解码（按 `rowStride`/`pixelStride` 提取 Y 平面），支持关闭按钮、取景框遮罩、手电筒开关；非 Conflua 二维码页内提示（2s 冷却）并继续扫码，合法地址通过 `RESULT_OK` + `EXTRA_SCANNED_ADDRESS` 返回并立即释放相机资源，权限缺失/相机不可用通过 `RESULT_CANCELED` + `EXTRA_SCAN_ERROR` 安全回退。
  - `mobile/hub/`（`template.html`、`src/actions.ts`、`src/i18n.ts`、`src/types.ts`、`src/renderModals.ts`、`src/main.ts`、`styles/layout.css`、`styles/modals.css`）及产物 `mobile/www/index.html`：在连接页底栏与「添加设备」弹窗增加「扫一扫 / Scan QR」入口触发 `sendAction("/scan-qr")`，新增 `window.applyScannedDeviceAddress` 与 `window.showQrScanError` 优雅回退手输。
  - `LocalHubPage.java`、`LocalHubCoordinator.java`、`MainActivity.java`、`values/strings.xml`、`values-en/strings.xml`：接通 `/scan-qr`、`CAMERA` 动态权限申请及拒权回退提示、扫码回传经 `QrPayloadParser.parseScannedPayload` 二次纵深校验后触发既有探测与配对流程。
  - 单测：`QrPayloadParserTest.java`（6 用例，含 `QRCodeWriter` → RGB/Luminance → `parseScannedPayload` 端到端闭环）与 `LocalHubPageTest.java`（新增桥接脚本测试，共 3 用例）。
- **验证结果**：
  - `pnpm --dir mobile typecheck:hub`：通过。
  - `pnpm --dir mobile build:hub`：通过，生成 `mobile/www/index.html`（125607 bytes）。
  - `uv run --locked --no-sync python scripts/android_run.py test --profile dev`：通过（`14` 个测试套件、`85` 个用例、`0` 失败、`0` 跳过）。
  - `git diff --check`：通过。
