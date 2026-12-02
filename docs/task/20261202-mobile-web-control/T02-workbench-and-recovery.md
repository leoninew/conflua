# Task / 子任务 T02：workbench-and-recovery

最后修改时间: 2026-12-02 12:40:00

## Review status / 审查状态

Draft

## Parent and scope / 父任务与范围

- [网页计划 R2](../../plan/20261202-mobile-web-control.md) T02，消费 T01 的实例上下文、路由与构建，覆盖 W02–W05。
- 用同一能力表驱动 `RoomPage.vue`、`MemberPanel.vue`、`MessageDetails.vue`、`MessageQueue.vue`、频道栏及其事件处理器。隐藏房间和频道增删改、归档与清空、群组增删改、成员配置与恢复、删除队列消息、终端、全局设置及能力目录刷新。保留成员中断、只读队列和已有标签展示。对照 Gate 矩阵记录启动、深链接、菜单、快捷键与触屏交互的实际请求，验证禁用操作产生零业务请求。
- 网页私有文案归移动模块。桌面设置组件归桌面 T02，共享 `web/src/i18n/` 注册改动由架构登记并串行合并。
- 调整 `web/src/services/`、`stores/`、`domains/channel/` 及 `domains/room/` 中工作台启动、请求、图片引用、事件和缓存键。增加相册选图入口，沿用已有上传与消息发布逻辑。消息内容使用可在桌面读取的规范图片路径。
- 通过同一房间、频道和图片 ID 的 A、B 夹具复核实例切换，覆盖旧请求迟到、断网后前台恢复、响应丢失后重试、撤销后重新配对。检查移动页面实际发出的请求符合 Gate 白名单。

## Handoff and reception / 交接与接收

执行登记见父计划。接收时登记 T01 移动入口产物及实例上下文版本。

## Progress and submission / 进展与交付

待实施。交付时登记两种浏览器的操作结果、断线重试证据和桌面工作台回归结果。
