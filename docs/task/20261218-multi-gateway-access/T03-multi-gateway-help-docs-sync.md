# Task / 子任务 T03：multi-gateway-help-docs-sync

最后修改时间: 2026-12-18 14:00:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- **总意图与权威总计划**：
  - 意图：[20261218-multi-gateway-access.md](../../intent/20261218-multi-gateway-access.md)
  - 总计划：[20261218-multi-gateway-access.md](../../plan/20261218-multi-gateway-access.md)（`T03`、`rev-1`）
- **交付与验收**：
  - 同步中英文帮助文档，准确反映多网关并发启停交互、本机连接地址多网关展示以及复用统一设备标识/凭据的安全说明。
- **工作范围与直接依赖**：
  - 直接前置任务：`T01`、`T02`（均须 `accepted`，确保文档与最终接口/UI 行为一致）。
  - 可写文件范围（独占 `help/content/`）：
    - `help/content/multi-device/multi-pc.md`
    - `help/content/en/multi-device/multi-pc.md`
    - `help/content/multi-device/networking-security.md`
    - `help/content/en/multi-device/networking-security.md`
    - `help/content/reference/settings-updates.md`
    - `help/content/en/reference/settings-updates.md`
- **技术方案与检查**：
  1. 更新「公网网关（GATE）」说明：从“单选切换 + 菜单停用”改为“按网关独立开关，支持同时启用多个网关（如默认公网网关 + 自建网关）”。
  2. 同步说明窄屏/触屏下的菜单查看二维码与复制地址入口，以及「本机连接地址」弹窗多网关列表。
  3. 在联网与安全文档中补充说明：同一台主机连接多个网关时共用本机设备标识与凭据，仅应添加受信任的自建或官方网关。
  4. 检查入口：复核中英文对应章节、链接与术语一致性，运行 `git diff --check`。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `rev-1`、分配编号 `A3`、执行者 `Lead / 用户 (0SJJ7ERYG01F4)`（小范围文档同步直接执行）、频道任务 `T3`（`0SJJ7XGTW02E1`）、前置 `T01` 与 `T02` 已独立验证通过
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`，基线 `4a6d80b7`（`develop`）+ `T01`/`T02` 已验收工作区
- 回报位置与渠道：已完成并回填本文件及总计划
- 接收记录：2026-12-18 Lead 验收 `T01`、`T02` 后直接完成 6 篇中英文帮助文档同步

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全部 6 篇中英文帮助文档同步，无阻塞。
- 交付：
  - `help/content/multi-device/multi-pc.md`、`help/content/en/multi-device/multi-pc.md`：更新「公网网关（GATE）」说明，改为按行独立开关支持多网关并发、宽屏悬停 QR / 复制与窄屏触屏 `...` 菜单「查看二维码 / 复制地址」，并补充「连接地址」弹窗列出全部已启用网关。
  - `help/content/multi-device/networking-security.md`、`help/content/en/multi-device/networking-security.md`：新增「多公网网关并发接入与凭据边界 / Concurrent Multi-Gateway Access & Credential Scope」小节，说明按网关独立隧道、故障隔离、来源网关回包路由以及复用 `~/.conflua/device.json` 统一设备标识与凭据的安全边界（仅添加受信任的官方或自建网关）；同步更新「连接地址」弹窗与「设置 → 连接」扫码/复制说明。
  - `help/content/reference/settings-updates.md`、`help/content/en/reference/settings-updates.md`：同步「设置 → 连接」公网网关功能摘要（多网关并发独立开关、逐行报错、宽屏/窄屏入口与统一设备凭据）。
- 版本和证据：工作区基于 `4a6d80b7`（未提交），零破坏既有内容。
- 检查和验收：`git diff --check` 通过（无空白/格式错误），中英文术语与对应章节一致。
- 风险与未完成项：无。
