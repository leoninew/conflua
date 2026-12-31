# Plan / 计划：rust-gate-cutover-and-go-retirement

最后修改时间: 2027-01-01 03:50:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：[20270101-rust-gate-cutover-and-go-retirement.md](../intent/20270101-rust-gate-cutover-and-go-retirement.md)（`Accepted`）
- 所属频道与任务：`0SPX3FT540FPG` / `T9`（`0SPX3VST00F22`）
- 验收标准映射：`A01`–`A04`、`D01`–`D02`
- 工作目录与基线：`conflua-rust-phase2` worktree 根目录（分支 `conflua/rust-phase2`，基线 `01337e45`）

## Technical decisions / 技术设计与决策

1. **协议黄金向量唯一真源收口（`A02`）**：
   - 将全仓全部 7 处 `gate/protocol/v1/fixtures` 引用统一切换至 `crates/conflua-protocol/fixtures/v1`：
     - `web/tests/services/pairingApi.test.ts`
     - `web/tests/services/remoteContext.test.ts`
     - `web/scripts/viteRemoteGateMock.ts`
     - `Dockerfile`、`Dockerfile.cn`、`gate/Dockerfile`、`gate/Dockerfile.cn`
   - 在 `crates/conflua-protocol/tests/golden_fixtures.rs` 移除对比即将删除的 `gate/protocol/v1/fixtures/` 的过渡断言，保留 `crates/conflua-protocol/fixtures/v1/` 全部黄金向量契约校验作为全仓唯一真源。
2. **容器镜像、Makefile 与契约测试切至 Rust `conflua-gate`（`A01` / `D01` / `D02`）**：
   - `gate/Dockerfile` 与 `gate/Dockerfile.cn`（保留原路径 `D01`）：
     - 保留 `web-build`、`docs-build`、`portal-build` 三个前端构建阶段不变（仅更新 `COPY crates/conflua-protocol/fixtures/v1 /src/crates/conflua-protocol/fixtures/v1`）；
     - 将 Go 构建阶段替换为与根 `Dockerfile` / `Dockerfile.cn` 同源的 `rust:1.90-slim-bookworm`（`.cn` 使用 `docker.m.daocloud.io/library/rust:1.90-slim-bookworm` + `rsproxy.cn` 镜像源，与 `debian:bookworm-slim` 达成严格 glibc 2.36 ABI 对等），采用 `desktop/Cargo.toml` stub 解析 workspace 成员而不拉入 GUI 依赖，执行 `cargo build --release -p conflua-gate --locked`；
     - 运行时基础镜像由 `alpine:3.21` 切为与 Rust 构建阶段 glibc ABI 严格匹配的 `debian:bookworm-slim`（`.cn` 用 `docker.m.daocloud.io/library/debian:bookworm-slim`），安装 `ca-certificates` 与 `tzdata`，创建非 root 用户 `gate (uid 10001, home /var/lib/conflua-gate)`，将 `/src/target/release/conflua-gate` 安装至 `/usr/local/bin/gate`，完整保持 `WORKDIR /var/lib/conflua-gate`、`USER gate`、`EXPOSE 8443`、`ENTRYPOINT ["/usr/local/bin/gate"]` 与全部 `CMD` 启动参数 100% 不变；
   - `Makefile`：移除 `GATE_CC` 变量；将 `gate-test` 切为 `cargo test -p conflua-protocol -p conflua-gate --locked`；将 `gate-build` 切为 `mkdir -p build && cargo build --release -p conflua-gate --locked && cp target/release/conflua-gate$(GATE_BIN_EXT) build/gate$(GATE_BIN_EXT)`；同步更新 `make help` 说明；
   - `tests/contract/test_remote_access_parity.py`：移除对 `go` 工具链的隐式依赖（`D02`），默认直接定位或按需 `cargo build -p conflua-gate --locked` 构建 `target/{release,debug}/conflua-gate`（仍保留 `CONFLUA_GATE_BIN` 覆盖能力）。
3. **压测与稳态验证（`A03`）**：
   - 新增 `crates/conflua-gate/tests/stress_and_stability.rs`，实测并记录可复现的压测与稳态指标：
     - 多实例并发隧道接入（`>= 8` 个独立 PC 实例并发建连与隔离访问）；
     - 满载 64 并发 HTTP 流式上传/下载（含超过 512 KiB 窗口背压的流控载荷）及流槽位 100% 回收；
     - WebSocket 双向高吞吐突发消息（`>= 1,000` 条文本/二进制帧校验完整性与顺序）；
     - 心跳超时自动清理与断线重连多代接管稳态（`generation` 递增、旧连接清理、零残留句柄）；
   - 核验 `make gate-build` 产出的 `build/gate` 二进制体量与 `otool -L build/gate` 零动态 OpenSSL 依赖。
4. **Go 源码彻底退役与文档收敛（`A04`）**：
   - 彻底删除 `gate/cmd/`、`gate/internal/`、`gate/protocol/`、`gate/go.mod`、`gate/go.sum`（仅保留 `gate/Dockerfile` 与 `gate/Dockerfile.cn`）；
   - 全仓检索核实零 `.go` / `go.mod` / `go.sum` 文件且非归档代码/配置中零 `gate/protocol/v1/fixtures` 残留引用；
   - 更新 `README.md` 与 `README.en.md` 移除 Go 1.24+ 前置依赖说明并将 `make gate-build` 改为 Rust Gate 口径。

## Implementation steps / 实施步骤

1. 切换 7 处黄金向量引用（`web/` 3 处 + 4 份 `Dockerfile*`），移除 `conflua-protocol` 跨目录过渡断言，改造 `gate/Dockerfile`、`gate/Dockerfile.cn`、`Makefile` 与 `tests/contract/test_remote_access_parity.py`；
2. 编写并实跑 `crates/conflua-gate/tests/stress_and_stability.rs` 压测稳态套件，执行 `make gate-test`、`make gate-build` 与 `otool -L build/gate`；
3. 删除全部 Go 源码与模块文件（`gate/{cmd,internal,protocol,go.mod,go.sum}`），更新 `README.md`/`README.en.md`，执行全仓门禁、契约测试与 Dockerfile 静态检查（若本机无运行中的 Docker daemon 则如实记录）。

## Checks and review / 检查与审查记录

- 必跑质量门禁（全部在 `conflua-rust-phase2` worktree 根目录执行）：
  - `make gate-test`
  - `make gate-build` + `otool -L build/gate`（确认零 OpenSSL）+ `build/gate --help`
  - `cargo test -p conflua-gate --test stress_and_stability --locked -- --nocapture`
  - `make check`
  - `make test`
  - `cargo build -p conflua-cli -p conflua-server -p conflua-gate --locked && uv run --locked --no-sync pytest tests/contract -v`
  - 核查全仓零 `.go` / `go.mod` / `go.sum` 文件、代码/Web/Dockerfile 零 `gate/protocol/v1/fixtures` 引用、`gate/` 仅保留 `Dockerfile` 与 `Dockerfile.cn`、主仓洁净、`git diff --check` 零告警。
