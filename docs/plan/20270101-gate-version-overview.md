# Plan / 计划：gate-version-overview

最后修改时间: 2027-01-01 13:27:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：[docs/intent/20270101-gate-version-overview.md](../intent/20270101-gate-version-overview.md)
- 覆盖验收标准：`A01` ~ `A06`

## Technical decisions / 技术设计与决策

### 1. 协议与客户端上报（向后兼容）
- `crates/conflua-protocol/src/frames.rs`：
  - `AuthHelloPayload` 新增可选字段 `app_version: Option<String>`、`platform: Option<String>`、`arch: Option<String>`（`#[serde(default, skip_serializing_if = "Option::is_none")]`）。
  - 保留原有 `build_auth_hello(server_device_id, device_secret)` 签名不变，新增 `build_auth_hello_with_metadata(...)` 并在 `conflua-protocol` 与 `conflua-remote` 导出。
- `crates/conflua-remote/src/tunnel.rs`：
  - `run_session` 发送 `build_auth_hello_with_metadata(&config.server_device_id, &config.device_secret, Some(conflua_domain::VERSION), Some(std::env::consts::OS), Some(std::env::consts::ARCH))`。
- Gate 侧接收后做清洗：去首尾空白、过滤控制字符、长度截断（`appVersion <= 64`、`platform/arch <= 32`），空值归一为 `None`。

### 2. 配置模型与启动期 Fail-Fast
- `crates/conflua-gate/src/config.rs`：
  - 新增 `AdminConfig { path: String, token: String }`（手写 `Debug` 隐藏 `token` 原文）并挂到 `GateConfig.admin`。
  - `apply_env_with` 支持 `CONFLUA_GATE_ADMIN_PATH`、`CONFLUA_GATE_ADMIN_TOKEN`。
  - `validate()` 强校验：
    - 两者皆空 → 关闭（`admin_enabled() == false`）；
    - 仅配置其一 → Fail-Fast 报错；
    - 路径规范化去尾斜杠后必须以 `/` 开头、长度 `4..=128`、仅含 `[a-zA-Z0-9/_-]`、不含 `//` / `..`、不与 `/api` `/gate` `/tunnel` `/portal` `/docs` `/assets` `/remote` `/static` `/robots.txt` `/sitemap.xml` `/manifest.webmanifest` `/en` 冲突；
    - 口令去空白后长度须 `>= 16`（错误信息不打印口令原文）。
- `crates/conflua-gate/src/main.rs`：
  - `ServeArgs` 新增 `--admin-path`（不提供 CLI `--admin-token`，避免口令暴露在进程参数列表中）。

### 3. 实例元数据持久化与在线快照
- `crates/conflua-gate/src/instances.rs`：
  - `InstanceRecord` 与 `InstanceSummary` 新增可选字段 `last_connected_at`、`last_disconnected_at`、`last_app_version`、`last_platform`、`last_arch`（`#[serde(default, skip_serializing_if = "Option::is_none")]`）。
  - 新增 `record_tunnel_connected(...)`、`record_tunnel_disconnected(...)` 与只读 `list_records()` 供管理总览聚合使用。
- `crates/conflua-gate/src/registry/`：
  - `TunnelSession` 保存 `TunnelClientMetadata`、`connected_at`、`remote_addr`，暴露 `active_stream_count()` 与快照结构 `ActiveTunnelSnapshot`。
  - `InstanceVerifier` 增加默认空实现的 `record_tunnel_connected` / `record_tunnel_disconnected`，由 `InstanceStore` 实现。
  - `Registry` 新增 `active_snapshots()`，并在 `tunnel connected` 日志中记录 `appVersion`、`platform`、`arch`。

### 4. 隐蔽只读管理模块与内嵌页面
- 新增 `crates/conflua-gate/src/admin/mod.rs` 与 `crates/conflua-gate/src/admin/page.html`（通过 `include_str!("page.html")` 编译进二进制，零外部依赖）：
  - 仅在 `cfg.admin_enabled()` 为 true 时初始化 `AdminHandler` 并在 `GateServer::dispatch` 中拦截 `<admin_path>`、`<admin_path>/` 与 `<admin_path>/*`。
  - 路由契约（统一响应头 `Cache-Control: no-store`、`X-Robots-Tag: noindex, nofollow`、`X-Frame-Options: DENY`、`X-Content-Type-Options: nosniff`、`Referrer-Policy: no-referrer`）：
    - `GET/HEAD <admin_path>` 及 `<admin_path>/`：返回内嵌登录+总览静态页及精确 SHA-256 CSP；非 GET/HEAD 返回 `405` + `Allow: GET, HEAD`。
    - `POST <admin_path>/api/login`：同源校验（失败 `403`）、按 IP 失败限流（60s 内 10 次失败后 `429` + `Retry-After: 60`）、SHA-256 常量时间比对口令（失败 `401`），成功生成 256-bit 随机 session 写入 `HttpOnly; SameSite=Strict; Path=<admin_path>; Max-Age=43200` Cookie（HTTPS 加 `Secure`）。
    - `POST <admin_path>/api/logout`：同源校验、删除内存会话并下发 `Max-Age=0` 清理 Cookie。
    - `GET <admin_path>/api/overview`：接受有效会话 Cookie 或 `Authorization: Bearer <token>`（常量时间校验）；未认证返回 `401` + `WWW-Authenticate: Bearer`；已认证返回聚合 JSON（`generatedAt`、`gateVersion`、`summary`、`versions`、`platforms`、`instances`，绝不返回 `secretHash` / `deviceSecret`）。
    - 其余 `<admin_path>/*` 子路径返回 `404` JSON 错误信封。
  - 前端页面遵循 Modern Web Guidance：`<meta name="color-scheme" content="light dark">` + `prefers-color-scheme` / `light-dark()` 深浅色自适应；语义化 `<form>` + `autocomplete="current-password"` + 显示/隐藏切换；`role="region"` `tabindex="0"` + 吸顶表头 + `@container` 移动端卡片折叠表格；全部 DOM 文本通过 `textContent` 写入杜绝 XSS；中英双语自动识别与切换。

### 5. 回退策略
- 管理功能默认关闭；如运行期需停用，只需清空 `CONFLUA_GATE_ADMIN_PATH` 与 `CONFLUA_GATE_ADMIN_TOKEN` 并重启 Gate 即可。`AuthHelloPayload` 与 `instances.json` 新字段均为可选向后兼容字段，可安全回退旧版二进制。

## Implementation steps / 实施步骤

1. 更新 [crates/conflua-protocol/src/frames.rs](../../crates/conflua-protocol/src/frames.rs)、[crates/conflua-protocol/src/lib.rs](../../crates/conflua-protocol/src/lib.rs)、[crates/conflua-remote/src/protocol.rs](../../crates/conflua-remote/src/protocol.rs)、[crates/conflua-remote/src/tunnel.rs](../../crates/conflua-remote/src/tunnel.rs)，完成隧道元数据协议扩展与 PC 上报。
2. 更新 [crates/conflua-gate/src/config.rs](../../crates/conflua-gate/src/config.rs)、[crates/conflua-gate/src/instances.rs](../../crates/conflua-gate/src/instances.rs)、[crates/conflua-gate/src/registry/mod.rs](../../crates/conflua-gate/src/registry/mod.rs)、[crates/conflua-gate/src/registry/session.rs](../../crates/conflua-gate/src/registry/session.rs)、[crates/conflua-gate/src/main.rs](../../crates/conflua-gate/src/main.rs)，完成配置校验、元数据持久化、在线快照与 CLI 展示。
3. 新增 [crates/conflua-gate/src/admin/mod.rs](../../crates/conflua-gate/src/admin/mod.rs) 与 [crates/conflua-gate/src/admin/page.html](../../crates/conflua-gate/src/admin/page.html)，接入 [crates/conflua-gate/src/lib.rs](../../crates/conflua-gate/src/lib.rs) 与 [crates/conflua-gate/src/server.rs](../../crates/conflua-gate/src/server.rs)。
4. 补齐 Rust 单元与集成测试（协议兼容、配置 Fail-Fast、安全头/鉴权/限流/同源/登出/聚合口径/不泄露密钥），并更新中英文自建 Gate 帮助文档 [help/content/multi-device/self-host-gate.md](../../help/content/multi-device/self-host-gate.md) 与 [help/content/en/multi-device/self-host-gate.md](../../help/content/en/multi-device/self-host-gate.md)。
5. 运行 `make check`、`make test` 及真实浏览器（Chrome DevTools MCP）桌面/移动端实测验证，完成 [docs/verification/20270101-gate-version-overview.md](../verification/20270101-gate-version-overview.md)。

## Checks and review / 检查与审查记录

- 已完成 `make check`（Python `mypy`/`ruff`、Web `vue-tsc`/`eslint`/`prettier`、Rust `fmt`/`clippy -D warnings`）与 `make test`（Python 217 passed、Web 210 文件 / 1,434 passed、Rust 509 passed），并在真实 Chrome DevTools MCP 环境下完成了桌面端与 390×844 移动端全流程零控制台报错验收；详见 [docs/verification/20270101-gate-version-overview.md](../verification/20270101-gate-version-overview.md)。
