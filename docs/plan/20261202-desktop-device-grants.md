# Plan / 计划：desktop-device-grants

最后修改时间: 2026-12-02 12:46:03

## Review status / 审查状态

Draft

## Intent basis / 意图依据

- [桌面意图](../intent/20261202-desktop-device-grants.md) D01–D04，协议及用例由[公网 Gate 计划](20261202-public-gate.md)维护。

## Technical decisions / 技术设计与决策

- 本机授权库保存 `grantID`、实例、唯一申请 ID、设备标签、凭据摘要、签发和撤销时间。批准提交后即在设备列表显示「已批准，尚未使用」，覆盖未领取、领取回包丢失和已领取未使用。第一次 `grant.verify` 成功后记录首次使用时间。两种状态均可撤销，迟到领取的 Cookie 也会在核验时失效。
- 实例身份和认证材料归本机用户。桌面按持久授权记录处理每次 `grant.verify`。撤销先提交本地失效，随后拒绝该设备新的核验，并将 `grant.revoked` 发给当前代次 Gate。Gate 按授权关闭上下游请求和流并回执，超时由连接器终止本代次。断线期间的撤销持续有效。
- 桌面包随附同版本 Go 连接器，父子进程使用专用管道处理控制消息。数据隧道只拨到当前 `LocalApiServer` 实际回环地址。按设备登记和关闭连接由 Gate 执行。连接器从桌面资源路径加载，握手失败显示原因并退避重试。
- 可信桌面窗口调用原生桥，展示 Gate、实例 ID、连接状态、同一申请短码和设备列表。批准和撤销方法只在本机桥提供。开启远程访问时注入实际监听地址与凭据，关闭时停止连接器并释放活动流，保留授权供后续开启使用。

## Implementation steps / 实施步骤

1. 在临时用户目录用两个浏览器和故障注入覆盖持久身份、审批、核验、撤销及重启。
2. 接入原生桥、子进程及平台打包链，使用模拟 Gate 验证重连到动态端口，再交由架构与真实 Gate 联调。

## Tasks and coordination / 子任务与协调

修订 R2，依据频道 #29。架构维护频道工作目录 `D:/SourceCodes/mywork/conflua` 中的计划。#26 授权 Plan。

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01 | [身份与设备授权](../task/20261202-desktop-device-grants/T01-identity-and-grants.md) | public-gate/T01 已验收的 v1 协议与夹具 | 本地授权存储、颁发和失效，D01–D04 |
| T02 | [连接器与本机审批](../task/20261202-desktop-device-grants/T02-connector-and-approval.md) | T01 的授权服务及 v1 协议 | 桥接、打包、流取消与重连，D01–D04 |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | unassigned | 无 | 无 | d858e6f | 待协议交付 |
| T02 | unassigned | 无 | 无 | d858e6f | 待授权服务交付 |

- 桌面 T02 独占 `web/src/domains/settings/SettingsPage.vue`、新增桌面授权卡片及其同目录文案、`Makefile` 的 `desktop`/`binary` 构建链和 `packaging/conflua.spec`。移动端文案在移动模块内维护。双方需要改动 `web/src/i18n/` 公共注册文件时，交由架构收齐变更后串行合并。连接器输入位置、构建失败条件见桌面 T02。

## Checks and review / 检查与审查记录

- 频道 #31 独立复核通过本计划 R2 及 T01、T02。#29 提出的撤销通知、待使用授权和跨平台构建边界已闭环。

- `uv run pytest tests/unit`，对新授权存储和桥接测试先定向执行。Windows、macOS 构建实际桌面包核对连接器可执行、关闭后可回收、批准只能经可信窗口操作。回滚时关闭远程访问，保留本地授权记录及撤销状态。
