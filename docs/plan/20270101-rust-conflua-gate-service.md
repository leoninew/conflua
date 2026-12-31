# Plan / 计划：rust-conflua-gate-service

最后修改时间: 2027-01-01 03:05:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：[20270101-rust-conflua-gate-service.md](../intent/20270101-rust-conflua-gate-service.md)（`Accepted`）
- 所属频道与任务：`0SPX3FT540FPG` / `T8`（`0SPX3VPQR0EVG`）
- 验收标准映射：`A01`–`A04`、`D01`–`D03`
- 工作目录与基线：`conflua-rust-phase2` worktree 根目录（分支 `conflua/rust-phase2`，基线 `61ed83d8`）

## Technical decisions / 技术设计与决策

1. **新增工作区无头服务 crate `crates/conflua-gate`（`A04` / `D01` / `D02`）**：
   - 将 `"crates/conflua-gate"` 加入根 `Cargo.toml` `[workspace].members`，同步将 `"conflua-gate"` 加入 `scripts/version_calc.py` 的 `WORKSPACE_PACKAGE_NAMES`；
   - 产出 `[[bin]] name = "conflua-gate"` 与库模块 `lib.rs`（方便集成测试直接构造 `GateServer` / `Router`）；
   - 严格保持零重业务依赖与零 OpenSSL：仅使用 `conflua-protocol`、`axum`（`ws`）、`tokio`、`tokio-rustls`、`rustls`（`ring`）、`rustls-pki-types`、`hyper`、`hyper-util`、`http-body-util`、`tower-service`、`futures-util`、`bytes`、`serde`、`serde_json`、`sha2`、`hex`、`base64`、`rand`、`getrandom`、`subtle`、`chrono`、`ipnet`、`mime_guess`、`regex`、`url`、`percent-encoding`、`clap`、`tracing`、`tracing-subscriber`、`thiserror`（全部已存在于 workspace `Cargo.lock`，零 `sqlx`/`conflua-storage`/`conflua-runtimes`/`tauri`/`openssl`）；
   - PEM 证书与私钥解析使用纯 Rust `base64` + `rustls_pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs1KeyDer, PrivatePkcs8KeyDer, PrivateSec1KeyDer}`（零额外 crate 与零 OpenSSL）；直连 TLS 服务采用 `tokio_rustls::TlsAcceptor` + `hyper_util::server::conn::auto::Builder::new(TokioExecutor::new()).serve_connection_with_upgrades(...)`，同时注入 `ConnectInfo<SocketAddr>` 与 `DirectTlsMarker` 扩展，保证 `is_secure_request` 与 `origin_allowed` 与 Go `r.TLS != nil` 100% 等价；
   - 保持 `gate/` Go 源码、Dockerfile 与 `Makefile` 默认 `gate-*` 入口本轮零改动，实现 Go 与 Rust 双实现同台对拍。
2. **CLI、配置与 `instances.json` 100% 对等（`A01` / `D03`）**：
   - `serve` 子命令支持全部 13 个参数（`--config`、`--listen`、`--public-origin`、`--static-dir`、`--portal-dir`、`--docs-dir`、`--instances-file`、`--tls-cert`、`--tls-key`、`--trusted-proxy`、`--allow-insecure-http`、`--auto-register`、`--max-instances`），兼容 Go 风格 `--listen :8443`（自动归一化为 `0.0.0.0:8443`）、`--auto-register=false` 与所有 `CONFLUA_GATE_*` 环境变量覆盖；
   - JSON 配置文件兼容 Go `time.Duration` 纳秒整数与缺省值回退，`PairingTTL` 上限严格限制为 `180s`；
   - `instance <add|list|rotate|revoke>` 与 `InstanceStore` 严格复刻 Go `instances.json` 结构（`version: 1`, `instances: { ... }`, `secretHash: "sha256:<64hex>"`, `secretDigestHint` 截断前 19 字符 + `"..."`, `sec_<base64url>` 密钥、0600 原子写盘、常时间比较、TOFU 最小 16 字节密钥与 `maxInstances` 上限、吊销永不重注册），可无损直读直写 Go `gate` 生成的 `instances.json`。
3. **注册表、多代接管与 64 并发流背压复用（`A02`）**：
   - `/tunnel/v1` WebSocket 握手严格复刻 Go `registry`：`AuthHello` 超时（`HeartbeatTimeout`）、`AuthOk { serverDeviceId, generation }`、`AuthError` + Close `4401`、同设备多代接管向旧连接发 Close `4001`；
   - 控制帧（`streamId == 0`）写入通道严格抢占数据帧通道（`biased;` select）；心跳循环 `HeartbeatInterval` 发 `Ping` + `HeartbeatTimeout` 等 `Pong` 超时断开；
   - 每会话 64 并发流、每流 `defaultMaxStreamInbox = 1024`（溢出重置 `upstream_timeout`）、初始窗口 `StreamWindowBytes = 524_288` 与 `AcquireWindow`（支持 `ErrEarlyResponse` / `ErrStreamClosed` / cancel）、`GrantRevoked` 即刻中止匹配 `grantId` 的活跃流并回 `GrantRevokedAck`。
4. **配对 Broker、HTTP/WS 隧道反代与静态/门户/`/docs/` 托管（`A02`）**：
   - 全部 7 组 HTTP/WS 路由精确对齐 `gate/internal/server/server.go`：`/tunnel/v1`、`/gate/access`、`/gate/auth/challenge`、`/gate/auth/exchange`、`/gate/pairing`、`/gate/pairing/{id}`、`/gate/pairing/{id}/claim`、`/api` & `/api/*`、静态/门户/`/docs/`；
   - 配对 Broker 精确复刻 6 位确认码、SHA-256 16 位 hex fingerprint、每分钟 IP 限流（配对/挑战/交换三桶分离）、单实例待审上限（5）、全局上限（256）、`ClaimMemoryTTL = 60s` 清理与内存擦除、`HttpOnly; SameSite=Lax; Path=/` Cookie（安全态自动 `Secure`）、撤销即清 Cookie；
   - HTTP/WS 隧道代理精确复刻路径安全校验（拒绝 `%2f`/`%5c`/`%00`/`\\`/`\0`/`..`）、Origin 校验（含 `X-Forwarded-Proto: wss, https`）、请求体上限（普通 256 KiB / `multipart/` 10 MiB，超限 413）、头过滤（剥离 `cookie`/`authorization`/`x-conflua-*`/hop-by-hop，响应剥离 `set-cookie`/`content-length`/hop-by-hop，图片头补 `nosniff` + `private, max-age=0, must-revalidate`，始终设 `Cross-Origin-Resource-Policy: same-origin`）、分片流式响应与窗口补充、WS 双向转发与吊销 4401 关闭；
   - 静态托管精确复刻 HTML 内联 `<script>` SHA-256 CSP 计算与缓存、Cloudflare Analytics beacon 精确源检测、全部 5 个安全响应头、门户路由（`/` 无 `?device`、`/en` 301 重定向 `/en/`、`/portal/*`、`/robots.txt`、`/sitemap.xml`、`/manifest.webmanifest`）与 `/docs/` 目录 301 重定向与自定义 `404.html`。
5. **37 项迁移测试与双实现黑盒契约对拍（`A02` / `A03`）**：
   - 将 Go `gate/` 全部测试覆盖迁移至 `crates/conflua-gate` 单测与集成测试（覆盖 CLI、配置/CIDR/TOFU/实例存储、注册表/心跳/多代接管/流背压、配对限流/TTL/设备认证、HTTP 流式/WS 双向/撤销、静态/门户/`/docs/`/CSP、以及真实 TLS 握手端到端测试）；
   - 扩展 `tests/contract/test_remote_access_parity.py` 支持 `CONFLUA_GATE_BIN` 环境变量覆盖网关二进制（未设置时仍默认编译运行 Go `gate`），本轮分别以 **Go `gate`** 与 **Rust `target/debug/conflua-gate`** 两套实现独立实跑全绿，证明 100% 双实现对拍！

## Task decomposition / 子任务拆解

| 子任务 | 文档 | 直接前置依赖 | 可写文件边界 | 集成责任 |
| --- | --- | --- | --- | --- |
| `T01` | [T01-config-instances-cli.md](../task/20270101-rust-conflua-gate-service/T01-config-instances-cli.md) | 无 | `Cargo.toml`、`Cargo.lock`、`scripts/version_calc.py`、`crates/conflua-gate/{Cargo.toml,src/{lib,main,config,instances,http_error}.rs}` | 初始化 crate、配置/实例存储/CLI 并通过基础单测 |
| `T02` | [T02-registry-and-stream-mux.md](../task/20270101-rust-conflua-gate-service/T02-registry-and-stream-mux.md) | `T01` | `crates/conflua-gate/src/registry/{mod,session,stream}.rs` | 完成隧道注册表、多代接管、心跳与 64 并发流背压 |
| `T03` | [T03-pairing-proxy-and-static.md](../task/20270101-rust-conflua-gate-service/T03-pairing-proxy-and-static.md) | `T02` | `crates/conflua-gate/src/{pairing/*,proxy.rs,static_files.rs,server.rs,tls.rs}`、`src/{lib,main}.rs` | 完成配对/设备认证 Broker、HTTP/WS 代理、静态/门户/`/docs/` 与直连 TLS 服务器装配 |
| `T04` | [T04-parity-tests-and-contract-verification.md](../task/20270101-rust-conflua-gate-service/T04-parity-tests-and-contract-verification.md) | `T03` | `crates/conflua-gate/tests/*.rs`、`tests/contract/test_remote_access_parity.py` | 补齐 37 项迁移测试、双实现黑盒对拍、依赖树与全仓门禁收口 |

## Checks and review / 检查与审查记录

- 必跑质量门禁（全部在 `conflua-rust-phase2` worktree 根目录执行）：
  - `cargo tree -p conflua-gate --locked`（确认零 `sqlx`/`conflua-storage`/`conflua-runtimes`/`tauri`/`openssl`）
  - `cargo test -p conflua-gate --locked`
  - `uv run --locked --no-sync python scripts/desktop_build.py --check-version`
  - `make check`
  - `make test`
  - `make gate-test`（确认原 Go `gate/` 零改动且全绿）
  - 双实现契约对拍：
    - Go `gate`：`cargo build -p conflua-cli -p conflua-server --locked && uv run --locked --no-sync pytest tests/contract/test_remote_access_parity.py -v`
    - Rust `conflua-gate`：`cargo build -p conflua-gate --locked && CONFLUA_GATE_BIN="$(pwd)/target/debug/conflua-gate" uv run --locked --no-sync pytest tests/contract/test_remote_access_parity.py -v`
  - `git status --short gate/` 为空，主仓洁净，`git diff --check` 零告警。
