# Task / 任务：T03-qr-pairing-help-docs-sync

最后修改时间: 2026-12-17 16:58:00

## Task status / 任务状态

Todo

## Links / 关联文档

- Plan: [20261217-qr-pairing-and-scanner.md](../../plan/20261217-qr-pairing-and-scanner.md)
- Intent: [20261217-qr-pairing-and-scanner.md](../../intent/20261217-qr-pairing-and-scanner.md)

## Goal / 目标

同步更新中英文帮助文档，清晰介绍 PC 端「本机连接地址」二维码展示与 Android 端「扫一扫」连接方式、相机权限与拒权回退手输路径，以及二维码仅携带连接地址、首次设备仍需本机审批的安全模型。

## Scope and boundaries / 范围与边界

- **仅允许修改以下文件**：
  - `help/content/multi-device/mobile.md`
  - `help/content/en/multi-device/mobile.md`
  - `help/content/multi-device/networking-security.md`
  - `help/content/en/multi-device/networking-security.md`
  - 本任务单（回填交付证据）
- **禁止修改**：`web/`、`mobile/`、`src/`；禁止运行 `git commit`/`git push`。

## Acceptance criteria / 验收标准

- 4 篇中英文文档与 Plan `rev1` 及实际文案/安全边界（D01）完全一致，结构简洁清晰。
- `git diff --check` 通过。

## Delivery log / 交付记录

- **接收与状态**：已于 `2026-12-17 16:57` 由 `前端开发-3`（`0SJ8Y234802Z9`，分配编号 `UX4-D03`）依据频道 `0SJ7226KM03SQ` 消息 `#65` 接收，频道任务 `0SJ9M6QK802J4` 已置为并保持 `in_progress` 待验收。
- **交付范围（严格限定在 T03 边界内）**：
  - `help/content/multi-device/mobile.md` & `help/content/en/multi-device/mobile.md`：在「添加电脑的步骤 / Adding a PC on Android」中补充 PC 端「本机连接地址 / Local connection addresses」弹窗查看与切换 LAN / GATE 二维码、Android 端「连接管理 / 添加设备」点击「扫一扫 / Scan QR」动态申请相机权限扫码直连、拒权/无相机时回退手动粘贴地址，以及二维码仅携带标准连接地址、首次连接仍需 PC 端 6 位确认码批准的说明。
  - `help/content/multi-device/networking-security.md` & `help/content/en/multi-device/networking-security.md`：在「6 位确认码配对与跨通道免重配 / 6-Digit Pairing & Seamless Switching」补充扫码配对路径与 D01 二维码安全边界（离线生成、仅编码标准 LAN/GATE 连接地址、绝不携带长期凭据/私钥/免审批令牌，Android 端沿用统一 URL 安全校验，首次设备仍需本机人工批准）。
- **校验结果**：
  - `git diff --check -- help/content/multi-device/mobile.md help/content/en/multi-device/mobile.md help/content/multi-device/networking-security.md help/content/en/multi-device/networking-security.md docs/task/20261217-qr-pairing-and-scanner/T03-qr-pairing-help-docs-sync.md`：通过（0 issues）；未改动 `web/`、`mobile/`、`src/`。
