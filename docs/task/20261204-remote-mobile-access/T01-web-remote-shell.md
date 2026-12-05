# Task / 子任务 T01：web-remote-shell

最后修改时间: 2026-12-05 09:12:30

## Review status / 审查状态

Draft

## Parent and scope / 父任务与范围

- **总意图与权威总计划**：[意图](../../intent/20261204-remote-mobile-access.md)、[总计划 R2](../../plan/20261204-remote-mobile-access.md) `T01`。
- **交付与验收**：冻结 3 份极简 v1 协议夹具，完成基于单一 `web/dist/` 的前端远程接入壳、实例路由、多实例隔离、撤销回退、相册选图与 Vite 本地模拟测试中间件；覆盖 **A02、A03、A05、A06**（前端与本地开发测试部分）。
- **工作范围与直接依赖**：
  - 直接前置任务：无（基线 `develop@ce6ae2e`）。
  - 可写范围：
    - 协议夹具：`gate/protocol/v1/fixtures/{errors,pairing,frames}.json`；
    - 前端：`web/src/services/{remoteContext,pairingApi,api,cacheKeys,roomEvents,memberTerminal}.ts`、`web/src/domains/remote/`、`web/src/domains/room/{messageMarkdown,RoomComposer,RoomPage}.vue/.ts`、`web/src/stores/`、`web/src/App.vue`、`web/src/router/index.ts`、`web/src/i18n/{zh-CN,en}.ts`、`web/vite.config.ts` 及对应 `web/tests/`。
  - 严禁修改：不裁剪现有业务功能、不拆分 `web/dist-mobile/`、不修改 `src/conflua/` 与打包配置。
- **技术方案与检查**：
  1. **冻结 v1 协议夹具**：落盘 `errors.json`（Conflua JSON 错误契约与固定错误码）、`pairing.json`（`/gate/access` 与 `/gate/pairing*` 请求/响应样本）与 `frames.json`（单连接 WSS 复用帧格式样本，供 `T02` 与 `T03` 直接消费）。
  2. **远程上下文与配对入口（`remoteContext.ts`、`pairingApi.ts`、`domains/remote/`）**：
     - 在非桌面本地环境且命中远程入口时启用远程上下文；支持已知历史实例列表、手动输入 `instanceID` 或扫码深链接（`?instance=<id>`）直达；
     - 打开或刷新页面先调 `GET /gate/access`：已授权直接进入完整 Conflua 工作台；未配对或已撤销进入配对页（发起申请、展示 6 位短确认码、轮询状态并领取 Cookie）；离线显示可重试提示。
  3. **零路径改写的路由传递**：
     - `api.ts` 请求拦截器在远程模式下自动附加 `X-Conflua-Instance: <id>`，保留全部 `/api/*` 路径不动；
     - `roomEvents.ts`、`memberTerminal.ts` 与 `messageMarkdown.ts`（图片渲染与预览）在远程模式下附带 `?instance=<id>`，发送/编辑/引用消息仍保留规范 Markdown 图片路径 `/api/channel/{id}/image/{imgId}`。
  4. **多实例隔离与撤销回退**：
     - `cacheKeys.ts` 在远程模式下为实例级缓存键注入 `conflua:i:<instanceID>:` 前缀；
     - 切换实例时更新 `<KeepAlive>` key 并显式重置关联 Pinia Store（重点消除 `navigationActivity.ts` 闭包中的静态 `initializedKey`/`initialized` 残留）；
     - `api.ts`、`roomEvents.ts`、`navigationActivity.ts` 收到 `401 grant_revoked` / `grant_missing` 立即停止 WS 重连与轮询并回到配对页，与 `instance_offline` 明确区分。
  5. **移动端相册选图与 Vite 本地模拟测试**：
     - 在编辑器增加触屏相册选图入口（复用现有图片上传与发布逻辑）；
     - 在 `web/vite.config.ts` 增加开发态 `/gate/*` 模拟中间件（支持配置多个本地虚拟实例 ID、模拟待批/批准/拒绝/超时/撤销/离线，并将 `/api/*` + WS 透明代理到本机 `127.0.0.1:9081`）。
  - **检查入口**：`cd web && pnpm typecheck && pnpm lint && pnpm format && pnpm test && pnpm build`；使用 Vite dev 直连本机 Conflua，在桌面浏览器与局域网手机浏览器验证配对、全功能操作、相册传图、双虚拟实例隔离与撤销停流，并确认本地桌面窗口零回归。

## Handoff and reception / 交接与接收

- 分配与授权：执行登记见[总计划 R2](../../plan/20261204-remote-mobile-access.md)；待用户确认 R2 并授权后派发。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`，基线 `develop@ce6ae2e`，无前置产物。
- 回报位置与渠道：回报写入本文件「进展与交付」并在频道 `0SDZVDPWM030V` 定向回报主责 `架构（0SDZVJ3KM00S2）`。
- 接收记录：待派发。

## Progress and submission / 进展与交付

- 进展与阻塞：待实施。
- 交付：待实施。
- 版本和证据：待记录提交哈希、3 份协议夹具路径与本地直连验证结果。
- 检查和验收：待记录 `pnpm typecheck/lint/format/test/build` 与双实例/撤销验证输出。
- 风险与未完成项：待核对。
