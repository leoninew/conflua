# Plan / 计划：mobile-web-control

最后修改时间: 2026-12-02 12:46:03

## Review status / 审查状态

Draft

## Intent basis / 意图依据

- [移动网页意图](../intent/20261202-mobile-web-control.md) W01–W05。浏览器入口、配对操作与辅助接口以[Gate v1 计划](20261202-public-gate.md)为准。

## Technical decisions / 技术设计与决策

- Gate 移动构建独占 `web/dist-mobile/`，桌面包读取 `web/dist/`。Vue Router 解析 `/i/{instanceID}/` 下的房间和频道深链接，打开或刷新时先查 `access`，再用 `GET C` 解析频道所属房间。
- 配对页只从本浏览器读取已知实例标识。用 Gate 给出的短码核对申请，按申请 ID 查询状态并领取 Cookie。应用状态仅保存设备标签、已知实例等非秘密数据。撤销回到配对页，实例暂时不可达进入可重试的断线状态。
- 定义一个实例上下文，负责解析业务 HTTP、事件 WSS、图片预览及缓存键。解析前校验同源和受支持的本地资源形态。发送和编辑消息时使用原始频道图片引用。切换实例时取消请求和订阅，丢弃迟到回调，重建与实例关联的 Pinia 状态。
- 按 Gate 的接口矩阵逐个核对 `App.vue`、`roomApi.ts`、`channelApi.ts`、`roomEvents.ts` 的启动和交互调用。已配对后读取 app 信息、频道消息头和工作台数据。语言与主题在本地加载，编辑器隐藏能力目录选择，已有标签保持可读。移动入口提供允许的操作，服务端同时按矩阵限制访问。

## Implementation steps / 实施步骤

1. 用模拟 Gate 跑通访问深链接、首次配对、关页恢复、错误回退。比较桌面与移动产物的资源路径。
2. 接入工作台，贯通有图消息发送、成员中断、实例切换和弱网恢复。按实例保留 `publicationId` 与事件游标。回到前台先核验授权，再补拉和订阅。

## Tasks and coordination / 子任务与协调

修订 R2，依据频道 #29。架构维护频道工作目录 `D:/SourceCodes/mywork/conflua` 中的计划。#26 授权 Plan。

| ID | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- |
| T01 | [配对与路由](../task/20261202-mobile-web-control/T01-pairing-and-routing.md) | public-gate/T01 已验收的 v1 协议与夹具 | 网页产物、选择实例、配对和重开，W01、W02、W04、W05 |
| T02 | [工作台与恢复](../task/20261202-mobile-web-control/T02-workbench-and-recovery.md) | T01 的可运行入口及实例上下文 | 多实例工作台和弱网恢复，W02–W05 |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | unassigned | 无 | 无 | d858e6f | 待协议交付 |
| T02 | unassigned | 无 | 无 | d858e6f | 待网页入口交付 |

- 网页构建与路由先由 T01 交付，再由 T02 集成工作台。T02 依据 Gate 能力矩阵裁剪启动请求、菜单、快捷入口及事件处理器。只读队列保留，成员恢复和删除排队消息入口隐藏。移动文案由移动模块维护，`web/src/i18n/` 公共注册变更交架构串行合并。真实浏览器验收使用 Gate T02 与桌面 T02 的已验收产物。

## Checks and review / 检查与审查记录

- 频道 #31 独立复核通过本计划 R2 及 T01、T02。#29 提出的频道深链接、移动操作范围和构建目录隔离已闭环。

- 在 `web/` 执行 `pnpm test`、`pnpm typecheck`、桌面与移动两种构建。真机覆盖 iOS Safari 和 Android Chrome，用相同频道与图片 ID 验证双实例隔离、中文输入、相册上传、Wi-Fi/蜂窝切换、撤销后活动页及刷新。回滚时恢复 Gate 上一个兼容的静态包。
