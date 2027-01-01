# Verification / 验证：gate-version-overview

最后修改时间: 2027-01-01 13:41:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 与 [docs/intent/20270101-gate-version-overview.md](../intent/20270101-gate-version-overview.md) 及 [docs/plan/20270101-gate-version-overview.md](../plan/20270101-gate-version-overview.md) 完全对齐，无范围外扩张、无新增外部依赖（`Cargo.lock` 零变更）。
- 实际变更文件范围：
  - 协议与 PC 上报：`crates/conflua-protocol/src/frames.rs`、`crates/conflua-protocol/src/lib.rs`、`crates/conflua-remote/src/protocol.rs`、`crates/conflua-remote/src/tunnel.rs`、`crates/conflua-remote/tests/remote_access_core.rs`
  - Gate 配置/存储/注册表/CLI：`crates/conflua-gate/src/config.rs`、`crates/conflua-gate/src/instances.rs`、`crates/conflua-gate/src/registry/mod.rs`、`crates/conflua-gate/src/registry/session.rs`、`crates/conflua-gate/src/main.rs`、`crates/conflua-gate/src/lib.rs`、`crates/conflua-gate/src/server.rs`
  - 隐藏只读管理模块与页面：`crates/conflua-gate/src/admin/mod.rs`、`crates/conflua-gate/src/admin/page.html`、`crates/conflua-gate/tests/admin_overview.rs`（以及 5 个既有测试文件的 `AuthHelloPayload` 结构字面量同步）
  - 文档：`help/content/multi-device/self-host-gate.md`、`help/content/en/multi-device/self-host-gate.md` 及本组 Flow 文档。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `admin_overview::admin_config_validation_fail_fast_and_redacted_debug` 与 `admin_disabled_exposes_no_admin_endpoints` 通过：未配置时关闭且不暴露管理路由；半配置、13 种非法/保留前缀路径及短口令（<16 字符）均 Fail-Fast 拒绝且错误信息与 `Debug` 输出不泄露口令原文。 |
| A02 | 通过 | `conflua-protocol::frames::tests::auth_hello_omits_optional_metadata_when_unset_and_roundtrips_when_set`、`conflua-remote::remote_access_core::outbound_tunnel_connects_over_real_ws_and_dispatches_to_axum`（断言 `appVersion`/`platform`/`arch` 上报）及 `admin_overview::admin_auth_security_headers_rate_limit_and_overview_aggregation`（旧版裸 `AuthHello` 归类为 `unknown`）全部通过。 |
| A03 | 通过 | `admin_overview` 验证旧格式 `instances.json` 无缝加载、上下线后持久化 `lastAppVersion`/`lastPlatform`/`lastArch`/`lastConnectedAt`/`lastDisconnectedAt` 并重载一致；`conflua-gate` 单测 `cli_instance_add_list_rotate_revoke` 通过。 |
| A04 | 通过 | `admin_overview` 验证 `<admin_path>` 与 `<admin_path>/` 返回 `noindex, nofollow`、`no-store`、`X-Frame-Options: DENY`、严格 `script-src 'sha256-...'` CSP 且零实例/口令泄露；未认证 `GET /api/overview` 返回 `401` + `WWW-Authenticate: Bearer`；跨源登录返回 `403`；10 次错误口令后触发 `429` + `Retry-After: 60`；非法方法返回 `405` + `Allow`。 |
| A05 | 通过 | `admin_overview` 验证同源口令登录签发 `HttpOnly; SameSite=Strict; Path=<admin_path>` Cookie，Cookie 与 `Authorization: Bearer` 均可读取准确聚合总览（且响应体零 `secretHash`/`secretDigestHint`/`deviceSecret`），登出后 Cookie 立即失效回退 `401`。 |
| A06 | 通过 | 真实 Chrome DevTools MCP 端到端实测通过：初始未登录页零控制台报错与警告；错误口令触发无障碍 `role="alert"`；正确口令登录后 `document.cookie` 不可读（HttpOnly 生效）；中英切换、点击版本分桶 `0.280.1` 筛选（`1 / 4` + 清除标签）与退出流程均正常且全程零控制台消息；`390×844` 窄屏自动触发 `@container (width < 720px)` 堆叠卡片（`thead display: none`，水平溢出 `0px`）。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `make check`（`mypy` / `ruff` / `vue-tsc` / `eslint` / `prettier` / `cargo fmt --check` / `cargo clippy --workspace --all-targets -- -D warnings`） | 通过（exit 0，零告警） |
| `make test`（`test-python` / `test-web` / `test-rust`） | 通过（Python `217 passed`，Web `210` 文件 / `1,434 passed`，Rust `509 passed, 0 failed`） |
| `cargo clippy --workspace --all-targets -- -D warnings && cargo test -p conflua-gate --locked`（UI 细节微调后复验） | 通过（`conflua-gate` 全部 48 用例通过，零编译/clippy 警告） |
| 真实 Chrome DevTools MCP 实测（桌面 + `390×844` 移动端） | 通过（登录/筛选/双语/登出全流程 `0` 控制台消息，`0px` 溢出） |

## Risks and conclusion / 风险与结论

- **覆盖边界**：仅统计接入该 Gate 的远端实例；纯本地不开启远程访问的桌面端不在 Gate 观测范围内。
- **结论**：全部验收标准（`A01`–`A06`）已满足并实测通过，当前改动保留在本地 `develop` 工作区未提交/未推送，等待用户确认提交与推送节奏。
