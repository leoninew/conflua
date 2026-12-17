# Task / 任务：T01-web-offline-qr-code-and-local-address-dialog

最后修改时间: 2026-12-17 17:01:00

## Task status / 任务状态

In Progress（待 `@产品` 审查验收）

## Links / 关联文档

- Plan: [20261217-qr-pairing-and-scanner.md](../../plan/20261217-qr-pairing-and-scanner.md)
- Intent: [20261217-qr-pairing-and-scanner.md](../../intent/20261217-qr-pairing-and-scanner.md)

## Goal / 目标

在 Web 前端零依赖实现符合 ISO/IEC 18004 标准的离线 QR Code 编码与 SVG 渲染组件，并在 `LocalConnectionAddressDialog.vue` 中为 LAN / GATE 连接地址展示高对比度二维码（支持通道切换与深色主题留白），严守 D01 安全红线。

## Scope and boundaries / 范围与边界

- **仅允许创建/修改以下文件**：
  - `web/src/utils/qrCode.ts`（新增）
  - `web/src/components/QrCodeSvg.vue`（新增）
  - `web/src/components/AppIcon.vue`（仅补充 `qr-code`）
  - `web/src/domains/remote/LocalConnectionAddressDialog.vue`
  - `web/src/i18n/zh-CN.ts`
  - `web/src/i18n/en.ts`
  - `web/tests/utils/qrCode.test.ts`（新增）
  - `web/tests/domains/remote/LocalConnectionAddressDialog.test.ts`（新增）
  - 本任务单（回填交付证据）
- **禁止修改**：`mobile/`、`src/`、`help/`、`web/package.json`、`web/pnpm-lock.yaml`；禁止新增 npm 依赖；禁止运行全局 `format:write` 或 `git commit`/`git push`。

## Implementation details / 实施要求

1. **`web/src/utils/qrCode.ts`**：
   - 纯 TypeScript 零依赖实现 ISO/IEC 18004 Byte 模式 + 纠错等级 `M`（Version 1–10）：
     - 完整 GF(256)（`0x11D`）Reed-Solomon 纠错、多块交织、定位图形、分隔、时序图形、暗模块 `(4*v+9, 8)`、V2–V10 校正图形、V7–V10 版本信息、8 掩码评估选优及 15-bit BCH(15,5) 格式信息（`^ 0x5412`）。
   - 导出 `QrMatrix`、`QrSvgGeometry`、`encodeQrMatrix(text)`、`renderQrSvg(text, { quietZone })`（默认 `quietZone = 4`，合并为单 `<path>` 矢量数据）。
   - 注意：编码必须 100% 严格合规，确保能被 Android ZXing `QRCodeReader` 真实解码还原出原 URL！
2. **`web/src/components/QrCodeSvg.vue`**：
   - 接收 `value: string`、`label: string`、`size?: number`、`quietZone?: number`，渲染可访问 `<svg role="img" :aria-label="label">` 并置于固定白底（`#ffffff`）+ 深色模块（`#0f172a`）容器中，确保暗黑模式下留白与高对比清晰可扫。
3. **`web/src/components/AppIcon.vue`**：引入 `@lucide/vue` 的 `QrCode` 映射为 `"qr-code"`。
4. **`web/src/domains/remote/LocalConnectionAddressDialog.vue`**：
   - 仅编码标准 `resolved.lan.url` 或 `resolved.gate.url`（绝不添加任何凭据/自动确认参数）；
   - 至少 1 个 URL 可用时显示二维码区；同时有 LAN 和 GATE 时提供分段切换（并允许点每行轻量 `qr-code` 图标按钮选中），默认优先在线通道（LAN 在线 > GATE 在线 > 首个可用 URL）；无可用 URL 时不渲染二维码区。
5. **`web/src/i18n/zh-CN.ts` & `en.ts`**：补齐 `remoteAccess.qrTitle`、`qrHint`、`qrShowChannel`、`qrAriaLabel`。

## Acceptance criteria / 验收标准

- `qrCode.test.ts` 验证版本选择、定位/时序/暗模块/校正图形、多长度 LAN/GATE URL 编码、SVG quiet zone 及非法/超长输入拒绝。
- `LocalConnectionAddressDialog.test.ts` 验证单通道、双通道默认优先在线与切换、无可用地址隐藏、以及仅编码原始 URL 无凭据泄露。
- `pnpm --dir web typecheck`、文件范围 `eslint`/`prettier --check`、`vitest`（含 `tests/i18n.test.ts`）、`git diff --check` 全通过。

## Delivery log / 交付记录

- `2026-12-17 16:57:17` `前端开发-1`（`0SJ8TW59003CJ`）接收并行任务 `UX4-T01`（`0SJ9M6KYC0364`，分配编号 `UX4-D01`），将频道任务置为 `in_progress` 并完成开发与验证。
- 交付清单（严格限于 `UX4-T01` 可写边界，未改动 `mobile/`、`src/`、`help/`、`web/package.json`、`web/pnpm-lock.yaml`，未新增 npm 依赖）：
  - `web/src/utils/qrCode.ts`（新增）：零依赖纯 TypeScript 实现 ISO/IEC 18004 Byte 模式 + 纠错等级 M（Version 1–10，上限 213 UTF-8 字节），包含 GF(256)（`0x11D`）Reed-Solomon 纠错码与多块交织、定位图形与白分隔、时序图形、暗模块 `(4*version + 9, 8)`、V2–V10 校正图形、V7–V10 18-bit BCH 版本信息、8 掩码标准惩罚分选优及 15-bit BCH(15,5) 格式信息（`^ 0x5412`）；导出 `QrMatrix`、`QrSvgGeometry`、`encodeQrMatrix` 与 `renderQrSvg(text, { quietZone = 4 })`（单 `<path>` 行合并矢量输出）。
  - `web/src/components/QrCodeSvg.vue`（新增）：接收 `value`、`label`、`size = 176`、`quietZone = 4`，固定白底（`#ffffff`）+ 深黑模块（`#0f172a`）+ 4 模块留白与轻边框，`role="img"` + `:aria-label="label"`。
  - `web/src/components/AppIcon.vue`：引入 `@lucide/vue` `QrCode` 映射为 `"qr-code"`。
  - `web/src/domains/remote/LocalConnectionAddressDialog.vue`：保留既有 LAN/GATE 地址行与状态，仅在 `resolved.lan.url` 或 `resolved.gate.url` 可用时展示二维码卡片（严格仅编码原始 URL，绝不附加凭据/令牌参数）；双通道可用时展示紧凑分段切换与行内 `qr-code` 切换钮，默认优先在线通道（LAN 在线 > GATE 在线 > 首个可用 URL），无可用地址时不渲染二维码卡片。
  - `web/src/i18n/zh-CN.ts` & `web/src/i18n/en.ts`：补齐 `remoteAccess.qrTitle`、`qrHint`、`qrShowChannel`、`qrAriaLabel`。
  - 单测：`web/tests/utils/qrCode.test.ts`（新增，3 条用例验证 V1–V10 容量边界、查找/时序/暗模块/校正/BCH 格式与版本校验、SVG 静区及非法/超长拒绝）、`web/tests/domains/remote/LocalConnectionAddressDialog.test.ts`（新增，4 条用例验证无可用地址隐藏、单通道无凭据泄露、双通道默认在线优先级及交互切换与重开重置）。
- 验证结果：
  - `pnpm --dir web exec vitest run tests/utils/qrCode.test.ts tests/domains/remote/LocalConnectionAddressDialog.test.ts tests/domains/remote/localConnectionAddresses.test.ts tests/i18n.test.ts`：**4 个测试文件、15 条用例全部通过**
  - `pnpm --dir web typecheck`（`vue-tsc --build`）：**通过（0 错误）**
  - `pnpm --dir web exec eslint src/utils/qrCode.ts src/components/QrCodeSvg.vue src/components/AppIcon.vue src/domains/remote/LocalConnectionAddressDialog.vue src/i18n/zh-CN.ts src/i18n/en.ts tests/utils/qrCode.test.ts tests/domains/remote/LocalConnectionAddressDialog.test.ts`：**通过（0 警告/错误）**
  - `pnpm --dir web exec prettier --check`（上述 8 个 T01 文件）：**通过**
  - `git diff --check`：**通过**
