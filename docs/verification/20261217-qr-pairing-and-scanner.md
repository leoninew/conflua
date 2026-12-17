# Verification / 验收报告：qr-pairing-and-scanner

最后修改时间: 2026-12-17 17:07:00

## Verdict / 验收结论

**Accepted**

## Links / 关联文档

- Intent: [20261217-qr-pairing-and-scanner.md](../intent/20261217-qr-pairing-and-scanner.md)
- Plan: [20261217-qr-pairing-and-scanner.md](../plan/20261217-qr-pairing-and-scanner.md)
- Tasks: `UX4-T01`–`UX4-T04`（全部 `done`，零 Lead 直接改码）

## Acceptance criteria checklist / 验收标准逐项核对

| 编号 | 验收标准 | 结果 | 证据 |
| --- | --- | --- | --- |
| A01 | PC 端 `LocalConnectionAddressDialog.vue` 离线准确生成 LAN/GATE 二维码，支持通道切换与暗黑模式高对比可扫 | 通过 | `web/src/utils/qrCode.ts`（零依赖 ISO/IEC 18004 Byte 模式 Level M V1–V10）+ `QrCodeSvg.vue`（固定 `#ffffff` 白底 + `#0f172a` 深黑模块 + `quietZone=4`）+ `LocalConnectionAddressDialog.vue` 优先在线默认选中与双通道切换；且通过真实跨端 ZXing 3.5.3 解码校验 6/6 全通 |
| A02 | Android 动态申请相机权限并扫码识别 Conflua LAN/GATE 地址，非法/非白名单 URL 安全拒绝并提示 | 通过 | `AndroidManifest.xml` 声明 `CAMERA` + `camera.any required=false`；`QrPayloadParser.java` 严格经 `GateUrlPolicy.parseDeviceAddress` 校验并拒绝非法协议/控制字符/含凭据 URL/缺 `?device=` 纯 HTTPS origin；`QrScannerActivity.java` 非法码页内提示（2s 冷却）继续扫码，`MainActivity.java` 回传结果二次纵深校验 |
| A03 | 扫码合法地址自动进入既有主机探测与配对流程，拒绝相机权限不崩溃并保留手输路径 | 通过 | `LocalHubCoordinator` + `LocalHubPage` + `mobile/hub/` 接通 `/scan-qr`、`window.applyScannedDeviceAddress`（自动回填预览并走 `submitAdd` → `DeviceAddCoordinator`）与 `window.showQrScanError`（拒权/无相机优雅回退手输） |
| A04 | Web 全量门禁、Mobile Hub 类型检查、Android 单元测试 + 编译及 4 篇中英文帮助文档同步通过 | 通过 | 见下方独立全量实测证据；4 篇中英文帮助文档（`multi-device/mobile.md`、`multi-device/networking-security.md` 及 `en/` 版本）同步完成 |

## Cross-platform QR round-trip verification / 跨端二维码真解码交叉验证

使用 Web 端 `web/src/utils/qrCode.ts` 生成 V2 / V4 / V6 / V8 / V10 共 6 组不同长度的 LAN 与 GATE URL 矩阵（模拟 `QrCodeSvg.vue` 实际 `#ffffff` / `#0f172a` 配色与 4 模块留白），直接送入 Android 端实际依赖 `com.google.zxing:core:3.5.3` 的 `QRCodeReader` + `HybridBinarizer` 独立解码：

- `V2 (25×25)` 17 chars LAN URL → 字节级一致解码通过
- `V2 (25×25)` 25 chars LAN URL → 字节级一致解码通过
- `V4 (33×33)` 62 chars GATE URL → 字节级一致解码通过
- `V6 (41×41)` 99 chars GATE URL → 字节级一致解码通过
- `V8 (49×49)` 133 chars GATE URL → 字节级一致解码通过
- `V10 (57×57)` 198 chars GATE URL → 字节级一致解码通过

## Independent verification commands / 独立全量门禁实测

### Web 全量门禁与生产构建
- `pnpm --dir web typecheck`（`vue-tsc --build`）：**通过（0 errors）**
- `pnpm --dir web lint`（`eslint .`）：**通过（0 errors, 0 warnings）**
- `pnpm --dir web format`（`prettier --check .`）：**All matched files use Prettier code style!**
- `pnpm --dir web test`（`vitest run`）：**163 test files / 1063 tests passed**
- `pnpm --dir web build`（`vue-tsc --build && vite build --mode prod`）：**built in 11.57s**

### Mobile Hub 与 Android 无缓存全量编译与单测
- `pnpm --dir mobile typecheck:hub`（`tsc -p hub/tsconfig.json --noEmit`）：**通过（0 errors）**
- `uv run --locked --no-sync python scripts/android_run.py test --profile dev --gradle-flags=--rerun-tasks`：**BUILD SUCCESSFUL in 1m 2s**（40/40 任务无缓存重跑，含 `:app:compileDebugJavaWithJavac` 与全部 14 套 Android JUnit 测试套件 / 85 用例通过）
- `git diff --check`：**通过（exit code 0）**
