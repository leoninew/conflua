# Plan / 计划：public-gate

最后修改时间: 2026-12-02 12:46:03

## Review status / 审查状态

Draft

## Intent basis / 意图依据

- [公网 Gate 意图](../intent/20261202-public-gate.md)，覆盖 G01–G04。此计划维护三端共用的 v1 契约。[移动网页计划](20261202-mobile-web-control.md) · [桌面端计划](20261202-desktop-device-grants.md)

## Technical decisions / 技术设计与决策

- 单域名、单 Go 服务，`gate/` 为独立 Go module。公网入口托管受信任的移动构建和 HTTPS/WSS。实例传输选 `rancher/remotedialer`，桌面 Go 连接器与 Gate 固定同一依赖版本。每个实例有独立 transport、连接池和连接代次。接入目标仅限连接器登记的当前 Conflua 服务。
- 实例身份采用 Gate 管理员预置的 `(instanceID, 实例凭据摘要)`，持久登记在服务端受保护配置中。PC 的控制连接和数据隧道均以独立于浏览器的实例凭据认证，并绑定同一接入代次。只接受当前代次的配对决定、核验回包与数据流。重连替换时先终止旧代次。
- 浏览器访问 `/i/{instanceID}/`。`POST pairing` 生成短确认码、请求 ID 和短期 HttpOnly 领取 Cookie。`GET pairing/{requestID}` 查询进度，`POST pairing/{requestID}/claim` 仅供原浏览器领取，经 PC 批准后设置长期 `Secure; HttpOnly; SameSite=Strict` Cookie，Path 限当前实例，配置持久期限。上述路径均相对于实例根。待领取明文在内存中限时保存，过期或重启丢弃。领取超时重新发起申请。已有长期凭据随 `GET access` 实时核验，已批准授权可跨 Gate 重启恢复。拒绝、超时、已撤销与离线给出可区分的结果。
- 控制消息包含版本、实例、连接代次、请求关联 ID。`pair.request` 绑定原申请浏览器、设备标签与摘要、短确认码和到期时间。`pair.decision` 对应该申请。每个业务 HTTP 请求与 WebSocket 握手先经 `grant.verify` 向 PC 实时校验，成功回包携带 `grantID`。Gate 随后通过该实例的专用隧道拨到实际回环端口，`LocalApiServer` 收到普通业务请求。
- Gate 独占按设备终止转发的职责。按 `(instanceID, generation, grantID)` 同步登记请求和流的取消句柄。收到 `grant.revoked` 时，在同一临界区标记该授权在本代次失效、取出已登记句柄，关闭上下游两端后回执。迟到的核验成功回包在登记时遇失效标记即丢弃。该标记保留至代次退出。PC 收不到回执时终止本代次，Gate 清理该代全部请求和流。已经执行的操作保留原结果。凭据、Cookie、批准结果明文及消息内容排除在日志与持久存储之外。

以下映射以 `/i/{instanceID}/api` 为外部前缀，对应原服务 `/api`。`C` 表示 `/channel/{channelID}`。Gate 校验规范化后的路径、方法与升级类型，默认拒绝。来自浏览器的写请求及升级必须通过同源检查。转发前剥离 Gate Cookie、认证头和客户端自报的内部身份头；PC 响应的 Cookie 仅可由 Gate 配对逻辑设置。

| 用途 | 允许的方法与路径或网页处理 |
| --- | --- |
| 启动、选择和未读 | GET `/app`、`/room`、`/room/{roomID}/channel`、`/channel/message-heads`；`GET C` 供频道深链接打开和刷新。全局偏好改用网页本地配置。 |
| 工作台读取 | GET `C/snapshot`、`C/metadata`、`C/activity`、`C/member/tree`、`C/queue`、`C/message`、`C/message/{messageID}`、`C/message/by-seq/{seq}`；POST `C/message/updates` 按现有只读批查询处理。 |
| 派发、图片与中断 | POST `C/message`、`C/image`、`C/member/{memberID}/interrupt`；GET `C/publication/{publicationID}`、`C/image/{imageID}`。图片响应限制为认可的图片格式并启用 nosniff。 |
| 事件恢复 | GET `C/event` 补拉，WebSocket `C/event/stream`。仅此路径允许业务升级。 |
| 能力标签与管理 | 已有消息显示随消息返回的标签。移动编辑器首期隐藏能力目录选择；跳过 skills、MCP 目录预载。会话、终端、诊断、偏好和实例本地管理由默认拒绝覆盖。 |
| 恢复成员与删除排队消息 | 默认拒绝 `POST C/member/{memberID}/resume`、`DELETE C/queue/{messageID}`。网页隐藏相应操作，队列只读。 |

## Implementation steps / 实施步骤

1. 定义版本化协议、配对用例和失败响应，提供双实例测试夹具，供三端消费同一组样本。
2. 实现白名单代理与撤销索引。用同端口的两个模拟 PC 验证路由、两台模拟手机下载各自实例图片、重启恢复和单设备断流。

## Tasks and coordination / 子任务与协调

修订 R2，依据频道 #29。协调根为频道工作目录 `D:/SourceCodes/mywork/conflua`，主责为架构。#26 授权 Plan，#24 为意图评审。Gate T01 交付并冻结 `gate/go.mod`、`gate/go.sum`、`gate/protocol/`。Gate T02 仅写 `gate/cmd/gate/`、`gate/internal/server/` 及其中测试。桌面 T02 在该 module 中仅写 `gate/cmd/conflua-connector/`、`gate/internal/connector/`。共享依赖或契约变更由架构协调串行更新，两个 T02 按同一已验收版本联调。

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01 | [协议与配对](../task/20261202-public-gate/T01-protocol-and-pairing.md) | 无 | v1 契约、Gate 身份和配对，G01、G04 |
| T02 | [代理与撤销](../task/20261202-public-gate/T02-proxy-and-revocation.md) | T01 的 v1 契约、夹具和实例接入 | 实例代理、实时核验与断流，G02–G04 |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | unassigned | 无 | 无 | d858e6f | R2 评审通过，待实施授权 |
| T02 | unassigned | 无 | 无 | d858e6f | 待 T01 交付 |

- 架构负责最终联调。Gate T01 交付协议后，Gate T02、桌面 T01、网页 T01 可并行。桌面与网页各自按 T01 → T02 串行。三端 T02 到齐后，在同一 Gate 上执行双 PC、双浏览器验收。

## Checks and review / 检查与审查记录

- 频道 #31 独立复核通过本计划 R2 及 T01、T02。#29 提出的路由矩阵、断流职责和共享文件归属已闭环。

- 计划检查入口为 `go test -race ./...`（`gate/`）。覆盖超时与迟到批准、同 ID 重连、跨实例拒绝、路径白名单、撤销和断线。发布验证使用真实移动静态构建和桌面包。回滚时先停止 Gate 入口、关闭活动流，恢复先前协议兼容版本与实例登记配置。
