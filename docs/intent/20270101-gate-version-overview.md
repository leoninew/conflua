# Intent / 意图：gate-version-overview

最后修改时间: 2027-01-01 13:27:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- 当前纯 Rust `conflua-gate` 仅支持通过服务器本机 CLI（`conflua-gate instance list`）和 stdout 日志查看已登记的 `serverDeviceId`，既无法得知连接过来的各个 Conflua 实例正在运行哪个版本/操作系统/架构，也无法在浏览器中远程查看，每次都需登录服务器敲命令。
- 本次目标是在不增加部署复杂度、不引入新数据库、且严格向后兼容存量老客户端的前提下，为 Gate 增加**实例版本与平台元数据上报**以及**隐蔽且受口令保护的浏览器只读总览页**，让运维者无需 SSH 上服务器即可查看在线态势、版本分布、平台分布与各实例明细，同时普通用户无法轻易发现或访问该入口。

## Scope / 范围

### 纳入范围
1. **隧道握手协议扩展（向后兼容）**：在 `conflua-protocol` 的 `AuthHelloPayload` 中新增可选字段 `appVersion`、`platform`、`arch`；旧版客户端不传这些字段时仍可正常认证建连，并在 Gate 侧归类为 `unknown`（便于识别未升级的存量老版本）。
2. **PC 端隧道元数据上报**：`conflua-remote` 建连 Gate `/tunnel/v1` 发送 `AuthHello` 时上报当前 `conflua_domain::VERSION`、`std::env::consts::OS`、`std::env::consts::ARCH`。
3. **Gate 实例元数据持久与运行态快照**：
   - `InstanceRecord`（`instances.json`）向后兼容地新增可选字段 `lastConnectedAt`、`lastDisconnectedAt`、`lastAppVersion`、`lastPlatform`、`lastArch`；
   - `Registry` / `TunnelSession` 在内存中记录当前在线隧道的 `connectedAt`、`appVersion`、`platform`、`arch`、`generation`、`activeStreams`；
   - `tunnel connected` 日志输出 `appVersion`、`platform`、`arch`；`conflua-gate instance list` 同步展示已记录的版本、平台与最近上线时间（可选字段按需序列化，不破坏旧 JSON 契约）。
4. **自定义隐蔽路径 + 口令保护的只读 Web 页面与 API**：
   - 通过 `CONFLUA_GATE_ADMIN_PATH`（支持配置文件 `admin.path` / `--admin-path`）和 `CONFLUA_GATE_ADMIN_TOKEN`（支持配置文件 `admin.token`，不推荐经 CLI 参数传递）双项显式配置启用；**两项均未配置时功能完全关闭**，仅配置其一或格式/强度不合法时启动期 Fail-Fast 报错；
   - 门户、帮助文档、`sitemap.xml` 与 Web 主应用不出现任何入口链接；响应统一带 `X-Robots-Tag: noindex, nofollow` 与 `Cache-Control: no-store`；
   - 页面未登录时仅渲染静态口令登录壳（HTML 不内嵌任何业务或实例数据）；登录校验采用常量时间比对 + 同源校验 + 失败限流，签发 `HttpOnly; SameSite=Strict` 会话 Cookie（HTTPS 下附加 `Secure`），同时数据接口也支持 `Authorization: Bearer <token>`；
   - 登录后只读展示：汇总指标卡（在线/总活跃/已吊销/未上报旧版）、版本分布汇总、平台/架构分布汇总、实例明细表（设备 ID、在线态、版本、OS/架构、当前连接代数/活跃流数、本次上线/最近连接时间，支持搜索、筛选与刷新）。
5. **自建 Gate 中英文文档更新**与单元/集成测试补齐。

### 明确不纳入范围
- 不在管理页面提供吊销、轮换、新增、踢下线等写操作（严格只读）。
- 不统计纯本地未连接 Gate 的桌面端（仅覆盖接入该 Gate 的实例）。
- 不修改现有客户端配对、设备信任、`/api/*` 反向代理与 `instances.json` 既有字段语义。
- 不执行未授权的 `git push`（先在当前本地 `develop` 实现并验证）。

## Acceptance criteria / 验收标准

- A01：未配置 `CONFLUA_GATE_ADMIN_PATH` 与 `CONFLUA_GATE_ADMIN_TOKEN` 时，管理功能完全关闭，不暴露任何管理接口；仅配置其一、路径非法/与保留前缀冲突、或 token 长度不足 16 字符时，`GateConfig::validate` 在启动期 Fail-Fast 拒绝且错误信息不泄露 token 原文。
- A02：新客户端（`conflua-remote`）通过 `/tunnel/v1` 连接 Gate 时自动上报 `appVersion`、`platform`、`arch`；老客户端仅发送 `{ serverDeviceId, deviceSecret }` 时仍可正常通过握手并归类为 `unknown`。
- A03：实例连接与断开后，`instances.json` 持久化最近版本、平台、架构与上下线时间且兼容旧格式文件无缝加载；`conflua-gate instance list`（含 `--json`）保留既有字段并展示新元数据。
- A04：配置有效隐蔽路径与口令后，`GET <admin_path>` 返回带 `noindex, nofollow`、`no-store` 及严格 SHA-256 CSP 的登录页（零敏感数据）；未认证请求 `GET <admin_path>/api/overview` 返回 `401` JSON 契约错误且不含实例数据；错误口令返回 `401` 且高频失败触发 `429` + `Retry-After`；跨源 `POST` 登录返回 `403`。
- A05：使用正确口令登录获得 `HttpOnly; SameSite=Strict` 会话 Cookie（或携带 `Authorization: Bearer <token>`）后，`GET <admin_path>/api/overview` 返回正确的汇总计数、版本分布、平台分布与实例明细（且不暴露 `secretHash` / `deviceSecret`），登出后 Cookie 失效且后续请求回到 `401`。
- A06：只读管理页在桌面端与窄屏移动端均可用（符合 Modern Web Guidance 的深浅色自适应、语义化登录表单与响应式表格），通过真实浏览器端到端验证及 `make check` / `make test` 全量门禁。

## Workload and decomposition / 工作量与拆分

- 本次变更加强范围聚焦在 `conflua-protocol`、`conflua-remote`、`conflua-gate` 三个 Rust crate 及对应文档，改动高内聚且单人可端到端实施与验证，采用单一 `intent` + `plan` + `verification` 文档闭环，无需再拆分独立 `docs/task/` 子文档。

## Questions and decisions / 未决问题与决定

- **入口隐蔽与保护方式**：用户确认采用「自定义隐蔽路径 + 管理员口令」（配置 `CONFLUA_GATE_ADMIN_PATH` 和 `CONFLUA_GATE_ADMIN_TOKEN`，未配置时关闭）。
- **页面功能边界**：用户确认采用「只读：版本/平台分布汇总 + 实例明细表（设备 ID、在线态、版本、OS/架构、最近上线时间）」。
- **推进节奏**：用户确认「不先推送，直接在当前本地 `develop` 上实现此功能后一并处理」，并要求使用 Flow 记录任务。

## Risks and review / 风险与审查记录

- **风险 1**：隐藏路径配置错误可能误占 `/api`、`/gate`、`/tunnel`、`/portal`、`/docs` 等核心前缀 → 通过 `GateConfig::validate` 保留前缀白/黑名单强校验在启动期阻断。
- **风险 2**：高频隧道重连触发频繁写盘 → `instances.json` 仅在连接成功写入最新元数据（及有效活跃连接断开时记录断开时间），写盘沿用原子临时文件 + 重命名且写失败不阻断隧道建连。
- **风险 3**：内嵌管理页受 Gate 严格 CSP 约束 → 服务端自动按页计算单 `<script>` SHA-256 hash 写入 `Content-Security-Policy`，页面脚本全部使用安全 DOM API（零 `innerHTML` 拼接用户输入）。
- **授权来源**：本 CLI 会话用户明确确认（A1/A2/A3 选择 + 「使用Flow记录任务」）。
