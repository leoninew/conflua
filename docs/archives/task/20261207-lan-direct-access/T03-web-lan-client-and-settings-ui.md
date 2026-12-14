# Task / 子任务 T03：web-lan-client-and-settings-ui

最后修改时间: 2026-12-07 10:31:27

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261207-lan-direct-access.md`、`docs/plan/20261207-lan-direct-access.md`（T03，方案修订 `r1`）
- 交付与验收：实现前端 `local` / `gate` / `lan` 接入模式识别与配对/撤销流程、明文 HTTP 非安全上下文剪贴板降级、设置页「局域网访问」开关/端口/IP 切换/二维码与 `LAN` / `Gate` 来源标签（对应 `A02`、`A03`、`A05`）。
- 工作范围与直接依赖：
  - **直接前置**：无（`/lan/*` 与 Bridge Snapshot 契约已在总计划锁定，与 T01/T02 文件严格互斥，可并行开发）。
  - **可写范围**：
    - `web/src/services/remoteContext.ts`、`web/src/services/pairingApi.ts`、`web/src/services/api.ts`、`web/src/services/roomEvents.ts`、`web/src/services/remoteAccessBridge.ts`
    - `web/src/domains/remote/remoteNavigation.ts`、`web/src/domains/remote/PairingView.vue`、`web/src/router/index.ts`
    - `web/src/domains/settings/RemoteAccessCard.vue`
    - 剪贴板工具或相关组件（如复制链接/复制消息处降级）
    - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
    - 对应 Vitest 单元测试（`web/tests/**`）
  - **禁止修改**：`src/**`、`mobile/**`、`gate/**`。
- 技术方案与检查：
  1. **接入模式状态机**：`remoteContext.ts` 增加 `accessMode: "local" | "gate" | "lan"`；`lan` 模式下不需要 URL 携带 `?instance=`，Axios 不附加 `X-Conflua-Instance`，`resolveRemoteApiUrl` / `appendRemoteInstanceQuery` 在 `lan` 模式下不改写 URL；保留 `onRemoteRevoked`（HTTP `401` / WS `4401` 退回 `/remote/pair`）。
  2. **自动探测与配对复用**：`pairingApi.ts` 支持 `/lan/access` 与 `/lan/pairing*`；`ensureRemoteModeDetected()` 在非桌面原生模式下支持探测 `/lan/access` 与 `/gate/access`；`PairingView.vue` 在 `lan` 模式下自动锁定当前主机展示配对申请与 6 位确认码（无需用户输入 `instanceId`、隐藏“切换其他 Gate 实例”按钮）。
  3. **设置页局域网管理**：`remoteAccessBridge.ts` 解析总计划锁定的 `lan` 与 `accessMode` 字段并暴露 `saveLanConfig` / `setLanEnabled`；`RemoteAccessCard.vue` 新增「局域网访问」分区（启用开关、端口、网卡 IP 选择下拉、直连链接复制与二维码、防火墙提示），在待审批与已授权设备表标注 `LAN` / `Gate` 徽章。
  4. **HTTP 非安全上下文兼容**：在 `navigator.clipboard` 不可用（`http://192.168.x.x`）时优雅回退 `textarea + execCommand("copy")`，避免复制按钮报错。
  5. 运行 `web/` 下 `format`、`lint`、`typecheck`、`test`、`build`。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `r1`｜分配编号 `C-S1-T03-01`｜执行者：`前端开发（0SEZCBCGW01D5）`｜频道任务 `#5`｜授权依据：频道 `0SEYT29PW0113` `#9`
- 工作区、基线和前置版本：`D:\SourceCodes\mywork\conflua`，基线 `develop@16cedcc`
- 回报位置与渠道：更新本文件「进展与交付」并在频道 `0SEYT29PW0113` 向 `@架构` 汇报
- 2026-12-07 09:23 前端开发接收频道 `#11` 分配 `C-S1-T03-01`，已核对 `develop@16cedcc` 与 `r1` 接口契约，任务 `#5` 已进入 `in_progress`。

## Progress and submission / 进展与交付

- 2026-12-07，`C-S1-T03-01` 在 `develop@16cedcc` 工作区交付前端改动。桌面壳保持本机模式，浏览器自动识别 LAN 或 Gate。LAN 配对页锁定当前主机，保留六位确认码的前导零，业务请求和资源使用同源 URL。HTTP `401 grant_missing/grant_revoked` 与 WS `4401` 复用撤销处理并退回配对页。
- 设置页分区展示局域网和公网网关。局域网面板支持开关、端口校验、网卡选择、直连链接与二维码、监听错误和防火墙提示。两类设备共享审批与撤销列表，并展示来源。旧快照保留 Gate 功能，缺少来源的记录按 Gate 展示。
- 复制链接、消息和会话 ID 共用剪贴板降级。消息发布还使用 `crypto.getRandomValues()` 为明文 HTTP 下缺失的 `randomUUID()` 生成 UUID v4。PWA 原有安全上下文守卫已由现有用例覆盖。
- `web/` 下 `corepack.cmd pnpm run format`、`lint`、`typecheck`、`test`、`build` 及 `git diff --check -- web` 全部通过。Vitest 共 73 个文件、590 项用例通过。Vite 构建报告主 JS 块约 1,835 kB（gzip 568 kB）的体积提示。
- 生产构建经无头 Chrome 和模拟 HTTP 接口验证。LAN 页面显示固定主机与确认码 `012345`。设置页拒绝端口 `80`、切换第二张网卡后更新链接并显示二维码，关闭监听后收起链接。
- T04 独立验收仍需使用真实双端口与浏览器，验证审批后 Cookie 的持久性、服务端撤销踢断及实际网卡和防火墙的连通性。

### 审查修复（频道 #23、#26）

- 首次路由确认本机模式后才初始化远程访问管理桥接，桌面原生壳可直接初始化。Axios 只用请求发出时记录的远程会话判定撤销，探测前发出的请求即使晚到 `401` 也不会撤销 LAN 会话。
- `/lan/access` 和 `/gate/access` 并行探测。有效 LAN 响应立即生效并取消尚未结束的 Gate 探测，LAN 未命中时采纳 Gate 结果。保留接入模式切换的竞态守卫。
- `RemoteAccessCard.vue` 和 `PairingView.vue` 新增 6 项组件渲染与交互测试，覆盖 LAN 开关、非法端口、网卡切换后的链接和二维码、来源徽章、旧快照、LAN 主机锁定和确认码 `012345`。复用现有 Vue 组件编译插件和 Vue 渲染器，测试不增加依赖。
- 明文 HTTP 剪贴板降级显式选中整段文本，单测断言传入 `setSelectionRange(0, text.length)`。移动端 WebKit 真机复制仍待验证。
- `web/` 下 `format`、`lint`、`typecheck`、`test`、`build` 及 `git diff --check -- web` 均通过。Vitest 75 个文件、599 项用例通过。无头 Chrome 使用生产构建与模拟接口验证，未配对 LAN 首屏 `/api/app` 请求数为 0，本机模式在探测结束后成功加载连接设置。Vite 构建仍有主 JS 块体积提示。
