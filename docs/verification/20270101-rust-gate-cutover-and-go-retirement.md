# Verification / 验证：rust-gate-cutover-and-go-retirement

最后修改时间: 2027-01-01 03:52:30

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **审查基线与对象**：`conflua/rust-phase2` 分支（基线 `01337e45`，当前 `conflua-rust-phase2` worktree 根目录），对照 [意图文档](../intent/20270101-rust-gate-cutover-and-go-retirement.md)（`A01`–`A04`、`D01`–`D02`）与 [计划文档](../plan/20270101-rust-gate-cutover-and-go-retirement.md)，完成两轮独立审查与全量验证。
- **切流与退役核对摘要**：
  - **黄金协议向量（`A02`）**：全仓 7 处引用（`web/tests/services/{pairingApi,remoteContext}.test.ts`、`web/scripts/viteRemoteGateMock.ts`、`Dockerfile`、`Dockerfile.cn`、`gate/Dockerfile`、`gate/Dockerfile.cn`）均已切换至 `crates/conflua-protocol/fixtures/v1`，非归档代码/配置/Web/Dockerfile 零 `gate/protocol/v1/fixtures` 残留；`crates/conflua-protocol/tests/golden_fixtures.rs` 已移除旧 Go fixture 跨目录过渡断言，7 项契约单测全绿。
  - **Go 源码清零（`A04` / `D01` / `D02`）**：`gate/` 仅保留 `gate/Dockerfile` 与 `gate/Dockerfile.cn`，全仓（排除 `web/node_modules`、`.git`、`target`）零 `.go` / `go.mod` / `go.sum` 文件；`Makefile` 已移除 `GATE_CC` 并将 `gate-test` / `gate-build` 与 `help` 切至 Rust；`tests/contract/test_remote_access_parity.py` 零 Go 工具链依赖。
  - **容器静态核查（`A01`）**：本机未运行 Docker Daemon（已如实记录，无法执行实机 `docker build`）；4 份 Dockerfile（`gate/Dockerfile`、`gate/Dockerfile.cn`、`Dockerfile`、`Dockerfile.cn`）均已显式锁定构建镜像为 `rust:1.90-slim-bookworm`（`.cn` 使用 `docker.m.daocloud.io/library/rust:1.90-slim-bookworm`），与运行时 `debian:bookworm-slim` 达成严格 glibc 2.36 ABI 对等；独立临时工作区模拟 `Cargo.toml` + `Cargo.lock` + `crates/` + `desktop/Cargo.toml` + `desktop/src/main.rs` stub 下 `cargo check -p conflua-gate --locked --offline` 通过（`rc=0`，不触发 Tauri/GUI 依赖）；`/usr/local/bin/gate`、非 root `gate (uid 10001)`、`WORKDIR /var/lib/conflua-gate`、`EXPOSE 8443`、`ENTRYPOINT` 与 `CMD` 以及 `web-build` / `docs-build` / `portal-build` 产物路径与旧 Go 镜像 100% 一致。
  - **文档与门户一致性**：`README.md`、`README.en.md`、内置于 Gate `/docs/` 的中英文自建手册（`help/content/{,en/}multi-device/self-host-gate.md`，原路由保留）及 `help/.vitepress/config.mts`、`help/content/guide/remote-access.md`、`help/content/{,en/}index.md`、`portal/src/index.{zh,en}.html` 均已切至 Rust 1.90+ / `crates/conflua-gate/` / `Gate`，零 `Go Gate` / `Go 1.24+` 过期文案残留。
- **红线核查（全部通过）**：主仓洁净、`git diff --check` 零告警、T9 文档/`README*.md`/改动 `help/` 文档 0 断链且 0 宿主机个人绝对路径泄露。

## Round-1 Findings Closure / 首轮缺陷二轮闭环核验

| 编号 | 原级别 | 位置 | 二轮核验结果与回归证据 |
| --- | --- | --- | --- |
| #1 | Blocker | [crates/conflua-gate/tests/stress_and_stability.rs](../../crates/conflua-gate/tests/stress_and_stability.rs#L421-L423) & [L601-L623](../../crates/conflua-gate/tests/stress_and_stability.rs#L601-L623) | **已闭环**：已改为 `const { assert!(PAYLOAD_BYTES > STREAM_WINDOW_BYTES); }` 及 `seq.is_multiple_of(2)` / `received.is_multiple_of(2)`；二轮独立实跑 `make check`（含 `cargo clippy --workspace --all-targets -- -D warnings`）零告警通过。 |
| #2 | Blocker | [gate/Dockerfile](../../gate/Dockerfile#L35)、[gate/Dockerfile.cn](../../gate/Dockerfile.cn#L38)、[Dockerfile](../../Dockerfile#L16)、[Dockerfile.cn](../../Dockerfile.cn#L18) | **已闭环**：全部 4 份 Dockerfile 构建阶段均已显式锁定为 `rust:1.90-slim-bookworm`（`.cn` 锁定为 `docker.m.daocloud.io/library/rust:1.90-slim-bookworm`），与 `debian:bookworm-slim` 达成严格 glibc 2.36 ABI 对等（计划文档已同步更新）。 |
| #3 | Major | [help/content/multi-device/self-host-gate.md](../../help/content/multi-device/self-host-gate.md)、[help/content/en/multi-device/self-host-gate.md](../../help/content/en/multi-device/self-host-gate.md)、[help/.vitepress/config.mts](../../help/.vitepress/config.mts)、[portal/src/index.zh.html](../../portal/src/index.zh.html)、[portal/src/index.en.html](../../portal/src/index.en.html) | **已闭环**：中英文自建手册已更新为 **Node.js + pnpm** 与 **Rust 1.90+**（源码指向 `crates/conflua-gate/`，路由名 `self-host-gate.md` 保持不变），关联侧边栏/索引/门户页全部清理 `Go Gate` 过期文案；`make portal-build` 实测通过且全仓 `help/`、`portal/`、`docs/guide/`、`README*.md` 零 `Go Gate` / `Go 1.2x` 残留。 |

## Stress & Stability Metrics / 本地压测实测指标（`--release`）

二轮命令：`cargo test -p conflua-gate --test stress_and_stability --release --locked -- --nocapture`（4 passed, 0 failed, 总耗时 `0.46s`）

| 压测维度 | 实测配置与规模 | 实测指标（二轮） | 回收/完整性结论 |
| --- | --- | --- | --- |
| 多实例并发接入与隔离 | 12 独立 PC 实例并发建连 + 60 并发 HTTP 代理请求 | 建连 `4.3 ms`；代理 `10.1 ms`（`5,959 req/s`） | 跨实例 Cookie 严格返回 `401`，隔离完整 |
| 64 并发流大载荷背压 | 64 并发双向上传/回显下载，单流 `600 KiB`（`> 512 KiB` 窗口），总双工 `75.0 MiB` | `447.4 ms`（`167.6 MiB/s`） | 上下行 SHA-256 100% 校验一致；流槽位 `64/64` 全回收 |
| WebSocket 双向高吞吐突发 | 单连接连续突发 `1,200` 帧（600 文本 + 600 二进制，`FLAG_BINARY=0x2`） | `17.2 ms`（`69,902 msg/s`） | 严格 FIFO 顺序与载荷字节级 100% 完整 |
| 多代接管与心跳超时回收 | 20 代连续重连接管 + 8 个静默 PC 心跳超时自动清理 + 断后重连恢复 | 20 代接管 `18.7 ms`；8/8 心跳清理 `124.7 ms` | 每代旧连接均收到关闭码 `4001`；清理后 `/gate/access` 报 `offline`，重连 `generation=2` 恢复正常 |

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `gate/Dockerfile` 与 `gate/Dockerfile.cn`（及根 `Dockerfile*`）已显式锁定 `rust:1.90-slim-bookworm` + `debian:bookworm-slim`（glibc 2.36 严格匹配），`/usr/local/bin/gate`、`gate:10001`、`EXPOSE 8443`、`ENTRYPOINT`/`CMD` 与 workspace stub 静态/模拟验证全通过（本机无 Docker Daemon 已如实记录）；`make gate-test`（52 passed）、`make gate-build`（产出 `7.0M` `arm64` `build/gate`，`otool -L` 仅系统库零 OpenSSL，`./build/gate --help` 契约一致）全绿。 |
| A02 | 通过 | 全仓非归档代码/Web/Dockerfile 零 `gate/protocol/v1/fixtures` 残留；`conflua-protocol` 7 项黄金向量单测与 `web` 全部 210 文件 / 1428 项测试（含 `pairingApi.test.ts` 与 `remoteContext.test.ts`）全绿。 |
| A03 | 通过 | `stress_and_stability.rs` 4 项 `--release` 压测全通过且零槽位泄漏；`tests/contract/test_remote_access_parity.py`（二轮 `3 passed in 2.38s`）及全量 `tests/contract`（`94 passed in 46.85s`）直连 Rust `conflua-gate` 全绿。 |
| A04 | 通过 | 仓库内零 `.go` / `go.mod` / `go.sum` 文件，`gate/` 仅留 `Dockerfile` / `Dockerfile.cn`；`make check`、`make test`（`pytest` 214、`web` 210 files / 1428、Cargo workspace `503 passed, 0 failed`）、`make gate-test`、`make gate-build`、`make portal-build` 与全部文档链接校验全绿。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `make check`（二轮） | 通过（exit 0）：`mypy`（14 源文件）、`ruff check`/`ruff format --check`（990 文件）、`web`（`vue-tsc`/`eslint`/`prettier --check`）、`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings` 全部零告警通过。 |
| `make gate-test`（二轮） | 通过（exit 0）：`conflua-gate` 45 passed（含 4 项压测）+ `conflua-protocol` 7 passed，共 52 passed, 0 failed。 |
| `make gate-build` + `ls -lh` + `otool -L` + `./build/gate --help`（二轮） | 通过（exit 0）：产出 `build/gate`（`7.0M`，`Mach-O 64-bit executable arm64`），`otool -L` 仅链接 `CoreFoundation`、`libiconv.2.dylib`、`libSystem.B.dylib`（零 OpenSSL），`--help` 契约一致。 |
| `cargo test -p conflua-gate --test stress_and_stability --release --locked -- --nocapture`（二轮） | 通过（exit 0）：4 passed, 0 failed in `0.46s`（详指标见上表）。 |
| `make portal-build`（二轮） | 通过（exit 0）：`Built portal/dist (9 images, ZH + EN landing pages)`。 |
| `gate/Dockerfile*` & `Dockerfile*` 静态核查 + workspace stub 模拟 | 通过（本机无运行中 Docker Daemon，未实跑 `docker build`）：4 份 Dockerfile 均已显式锁定 `rust:1.90-slim-bookworm` + `debian:bookworm-slim`；临时目录模拟 stub 下 `cargo check -p conflua-gate --locked --offline` 通过（`rc=0`）。 |
| `make test`（首轮基线，二轮仅改动测试 lint/Dockerfile/文档且 `make gate-test` 全通过） | 通过（exit 0）：`pytest` 214 passed in `4.56s`、`web` Vitest 210 files / 1428 passed、`cargo test --workspace --locked` 503 passed, 0 failed。 |
| `uv run --locked --no-sync pytest tests/contract/test_remote_access_parity.py -v`（二轮） / 全量 `tests/contract`（首轮） | 全部通过：二轮 `test_remote_access_parity.py` `3 passed in 2.38s`；首轮全量 `tests/contract` `94 passed in 46.85s`。 |
| 红线、Go 退役与文档校验（二轮） | 全部通过：`gate/` 仅存 `Dockerfile` / `Dockerfile.cn`；全仓零 `.go` / `go.mod` / `go.sum`；`help/` 与 `portal/` 零 `Go Gate` / `Go 1.2x` 残留；主仓洁净；`git diff --check` 零告警；全部变更文档 0 断链、0 宿主机个人绝对路径泄露。 |

## Risks and conclusion / 风险与结论

- **剩余说明**：本机未运行 Docker Daemon，容器层已完成全量静态核查（含 Docker Hub `rust:1.90-slim-bookworm` 摘要对齐核验与独立临时工作区 stub 编译核验），首次 CI / 远端镜像构建节点执行 `docker build -f gate/Dockerfile .` 时将完成最终容器实构验证。
- **最终结论**：**`Accepted`** — T9（Flow 3.3 `rust-gate-cutover-and-go-retirement`）`A01`–`A04` 与 `D01`–`D02` 全部满足，首轮 2 项 Blocker 与 1 项 Major 已全部闭环，Conflua 核心业务正式达成 **100% 纯 Rust 单语言**，可安全进入提交收口与阶段四（Flow 4.1）。
