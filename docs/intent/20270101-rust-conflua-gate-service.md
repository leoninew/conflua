# Intent / 意图：rust-conflua-gate-service

最后修改时间: 2027-01-01 00:38:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **所属阶段**：[Phase II 核心业务全 Rust 与 Tauri 原生化实施蓝图](../design/20270101-rust-tauri-phase2-roadmap.md) — **阶段三 / Flow 3.2**（前置依赖：Flow 3.1）。
- **目标定位（100% 行为对等实现）**：在工作区新增 `crates/conflua-gate`，以纯 Rust（`axum` + `tokio-tungstenite` + `rustls` + `conflua-protocol`）100% 行为对等复刻现网 Go `gate/`（8,773 行 / 37 项测试）的全部能力，在不删除 Go `gate/` 的前提下完成全量单测、竞态/并发流控测试与真实 `conflua-remote` 黑盒契约对拍验收。
- **现状问题**：公网中继网关 `gate/` 是核心业务中最后一个 Go 服务，需在零行为漂移、零旧 `instances.json` 数据破坏的前提下完成 Rust 对等实现，才能在 Flow 3.3 安全切流并退役 Go 工具链。

## Scope / 范围

- **纳入本轮范围**：
  1. 新增工作区成员 `crates/conflua-gate`（产出独立无头二进制 `conflua-gate`，严格不引入 `conflua-storage`/`sqlx`/`conflua-runtimes`/`tauri` 等业务/桌面依赖）：
     - **CLI 与配置（对标 `gate/cmd/gate`、`gate/internal/config`）**：
       - 完整支持 `serve` 全部 13 个命令行参数（`--config`、`--listen`、`--public-origin`、`--static-dir`、`--portal-dir`、`--docs-dir`、`--instances-file`、`--tls-cert`、`--tls-key`、`--trusted-proxy`、`--allow-insecure-http`、`--auto-register`、`--max-instances`）、JSON 配置文件、全部 `CONFLUA_GATE_*` 环境变量覆盖、直连 TLS（`rustls`）/ 反向代理 CIDR 信任校验 / 本地测试明文 HTTP 模式；
       - 完整支持 `instance <add|list|rotate|revoke>` 子命令、哈希实例存储 JSON 文件格式（100% 兼容既有 `instances.json` 直开读写）与一致的 JSON/TSV 输出契约；
     - **设备注册表与流多路复用（对标 `gate/internal/registry`）**：
       - 出站隧道 WebSocket 鉴权（`AuthHello`/`AuthOk`/`AuthError`）、TOFU 自动注册与实例上限控制、同设备多代连接安全接管（`generation`）、心跳（20s 间隔 / 10s 超时）、每会话 64 并发流、512 KiB 窗口流控背压与 `StreamReset`；
     - **配对与设备认证 Broker（对标 `gate/internal/pairing`）**：
       - 配对发起、6 位确认码、按源 IP/实例限流（每分钟限额、单实例最大待审数）、TTL 与 claim 内存 TTL 清理、配对审批回传与 Cookie 签发、ECDSA 设备挑战与签名交换转发；
     - **HTTP/WS 隧道反代与安全头（对标 `gate/internal/proxy`）**：
       - 流式 HTTP 请求/响应分片转发（`MaxChunkBytes`/`MaxBodyBytes`/`MaxUploadBytes`）、WebSocket 双向消息与关闭帧转发（`MaxWSMessageSize`）、Origin 同源与安全校验、CSP（含允许第三方 `https:` Markdown 图片与严格 `Referrer-Policy`）、`X-Request-Id` 与 13 种标准 JSON 错误响应；
     - **静态门户与文档托管（对标 `gate/internal/static`）**：
       - `web/dist`、可选 `portal/dist` 与 `/docs/`（`help/.vitepress/dist`）静态托管、SPA 回退、缓存与安全响应头。
  2. **全量对等测试与双实现黑盒对拍**：
     - 完整迁移 Go `gate/` 全部 37 项单元测试、竞态与集成场景至 `crates/conflua-gate`；
     - 扩展 `tests/contract/test_remote_access_parity.py` 支持通过环境变量指定 Rust `conflua-gate` 二进制并实测通过全部公网隧道、配对、设备认证、HTTP/WS 代理与撤销契约（本轮同时保持 Go `gate/` 原样可跑，实现双实现同台对拍）。
- **明确不纳入范围**：
  - 不删除 `gate/` Go 源码、不修改 `gate/Dockerfile*` 与 `Makefile` 默认 `gate-*` 入口（留待 Flow 3.3 完成压测切流后统一退役）。

## Acceptance criteria / 验收标准

- **A01（CLI、配置与 `instances.json` 100% 对等兼容）**：`conflua-gate serve` 与 `conflua-gate instance <add|list|rotate|revoke>` 的参数、环境变量、退出码与输出格式与 Go `gate` 100% 一致；可直接读写 Go `gate` 生成的既有 `instances.json`。
- **A02（37 项核心场景与并发安全全覆盖）**：`cargo test -p conflua-gate --locked` 完整覆盖配置校验、实例轮换/吊销、TOFU 与多代接管、心跳超时、并发流与背压窗口、配对限流与 TTL、设备认证挑战/交换、HTTP 大体量流式/WS 双向反代、CSP/安全头与静态/门户/`/docs/` 托管。
- **A03（端到端真实隧道契约 100% 对拍通过）**：使用 Rust `conflua-gate` 替代 Go `gate` 实跑 `tests/contract/test_remote_access_parity.py` 与 Rust `conflua-remote` 全链路联调 100% 全绿；原有 Go `make gate-test` 仍零改动全绿。
- **A04（依赖边界洁净且门禁全绿）**：`cargo tree -p conflua-gate` 零 `sqlx`/`conflua-storage`/`conflua-runtimes`/`tauri`/`openssl` 依赖；`make check` 与 `make test` 全绿。

## Workload and decomposition / 工作量与拆分

- 涉及 5 个内聚子模块与 37 项迁移测试，进入 Plan 时按 4 条清晰子任务拆分（写入 `docs/task/20270101-rust-conflua-gate-service/`）：
  - `T01-config-instances-cli`：配置解析、哈希实例存储、`serve`/`instance` CLI 与基础单测；
  - `T02-registry-and-stream-mux`：设备注册表、TOFU/多代接管、心跳与 64 并发流背压复用；
  - `T03-pairing-proxy-and-static`：配对/设备认证 Broker、HTTP/WS 隧道代理、安全头/CSP 与静态/门户/`/docs/` 托管；
  - `T04-parity-tests-and-contract-verification`：补齐 37 项集成/并发测试、对接 `test_remote_access_parity.py` 双实现实测对拍与验收。

## Questions and decisions / 未决问题与决定

无未决项，全部关键决策已拍板：

- **D01（TLS 与零 OpenSSL 原则）**：`conflua-gate` 的直连 TLS（`--tls-cert` / `--tls-key`）与 WebSocket 栈统一复用 workspace 既有的 `rustls`（`ring` crypto provider）+ `axum` / `tokio-rustls`，严禁引入 OpenSSL 动态库依赖。
- **D02（二进制命名与兼容）**：crate 名为 `conflua-gate`，`[[bin]]` 名为 `conflua-gate`，CLI 帮助头保持兼容 `gate` 用法；Flow 3.3 打包容器与 `make gate-build` 时安装为 `/usr/local/bin/gate` 与 `build/gate`，确保既有部署配置与启动参数 100% 零改动。
- **D03（`instances.json` 哈希兼容）**：严格沿用 Go `gate/internal/config/instances.go` 的 JSON 字段与 SHA-256 哈希算法及前缀提示格式，保证线上存量 `instances.json` 原地无缝切流。

## Risks and review / 风险与审查记录

- **风险**：
  1. HTTP 流式转发与窗口背压（`StreamWindowBytes = 524288`）在慢消费者场景下容易产生死锁或内存堆积，须在 `T02`/`T03` 补充慢消费者与流取消（`StreamReset`）并发单测；
  2. `gate/internal/static` 的路径防穿越、`/docs/` 前缀重写与 `Cache-Control`/CSP 头须逐条对照 Go 源码与 `static_test.go` 精确复刻。
- **来源与审查**：属于 [Phase II 蓝图](../design/20270101-rust-tauri-phase2-roadmap.md) 阶段三 Flow 3.2，前置 Flow 3.1，无待定项。
