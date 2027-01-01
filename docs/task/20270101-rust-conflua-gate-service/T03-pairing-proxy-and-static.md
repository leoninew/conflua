# Task / 子任务 T03：pairing-proxy-and-static

最后修改时间: 2027-01-01 03:05:00

## Review status / 审查状态

Accepted

## Parent plan / 所属计划

- 总计划：[20270101-rust-conflua-gate-service.md](../../plan/20270101-rust-conflua-gate-service.md)
- 意图文档：[20270101-rust-conflua-gate-service.md](../../intent/20270101-rust-conflua-gate-service.md)
- 直接前置依赖：`T02`

## Scope / 范围与可写文件

- `crates/conflua-gate/src/pairing/{mod,handlers,device_auth}.rs`
- `crates/conflua-gate/src/{proxy,static_files,tls,server}.rs`
- `crates/conflua-gate/src/{lib,main}.rs`

## Implementation requirements / 实施要点

1. 对标 `gate/internal/pairing/*.go` 实现 `Broker`：`/gate/access`（含撤销即清 Cookie）、`/gate/pairing`（6 位码、16 位 SHA-256 fingerprint、可选设备身份字段校验、IP 限流/单实例待审上限/全局 256 上限、429 + `Retry-After: 30`、`conflua_claim` Cookie）、`/gate/pairing/{id}` 状态查询（常时间比较 claim Cookie）、`/gate/pairing/{id}/claim`（一次性认领擦除内存并签发 `conflua_grant_<id>` Cookie）、`/gate/auth/challenge` 与 `/gate/auth/exchange`（独立限流、错误码映射、签发 grant Cookie）及 5s 周期 TTL 清理；
2. 对标 `gate/internal/proxy/proxy.go` 实现 HTTP 与 WebSocket 隧道反代：不安全路径拒绝、设备路由/存在/Origin/Cookie/在线检查、剥离 `device` query 与敏感/hop-by-hop 头、请求体上限（普通 256 KiB / multipart 10 MiB，超限 413）、分片请求体与流式响应体 + `StreamWindow` 补充、图片安全头与 `Cross-Origin-Resource-Policy: same-origin`、WS 双向转发与 `GrantRevoked` 4401 关闭；
3. 对标 `gate/internal/static/static.go` 实现静态/门户/`/docs/` 托管：按文件 mtime/size 缓存 HTML 内联 `<script>` SHA-256 CSP、Cloudflare Analytics beacon 精确源识别、5 项安全头、目录穿越拦截、门户首页/英文页/静态资源、`/docs/` 301 规范化与自定义 `404.html`、按路径设置 `Cache-Control` 与 `manifest+json` MIME；
4. 对标 `gate/internal/server/server.go` 实现 `GateServer` 全路由分发、优雅停服与纯 Rust `rustls` 直连 TLS 监听（零 OpenSSL）。

## Checks / 验收检查

- `cargo test -p conflua-gate --locked` 完整覆盖 `broker_test.go`、`broker_internal_test.go`、`broker_ttl_test.go`、`proxy_test.go`、`static_test.go` 全部场景。
