# Task / 子任务 T01：pairing-and-routing

最后修改时间: 2026-12-02 12:40:00

## Review status / 审查状态

Draft

## Parent and scope / 父任务与范围

- [网页计划 R2](../../plan/20261202-mobile-web-control.md) T01，依据 public-gate/T01 验收的 v1 协议与夹具，覆盖 W01、W02、W04、W05 的网页入口。
- 移动构建输出 `web/dist-mobile/`。交替构建桌面和移动版本，检查各自入口与静态资源可加载、对方产物完整。频道深链接的模拟 Gate 先验证 `access` 再接受 `GET /api/channel/{channelID}`（经当前实例前缀）。
- 在 `web/vite.config.ts`、`web/package.json`、`web/src/router/` 和新增移动入口实现独立静态产物和实例路由。给 T02 提供当前实例、同源请求地址、退出清理等调用点。
- 通过模拟响应测试首次申请、确认码、拒绝、过期、领取和已授权深链接。重开浏览器后用 `access` 决定页面状态。切换到另一个实例时重新核验。

## Handoff and reception / 交接与接收

执行登记见父计划。接收时登记 Gate v1 版本与模拟响应路径。

## Progress and submission / 进展与交付

待实施。交付时记录测试、两种构建结果与静态包的导航回退要求。
