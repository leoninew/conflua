# Intent / 意图：rust-gate-cutover-and-go-retirement

最后修改时间: 2027-01-01 00:38:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **所属阶段**：[Phase II 核心业务全 Rust 与 Tauri 原生化实施蓝图](../design/20270101-rust-tauri-phase2-roadmap.md) — **阶段三 / Flow 3.3**（前置依赖：Flow 3.2）。
- **目标定位（对等切流与 Go 工具链退役）**：在完成 Rust `conflua-gate` 的压力、容器与端到端对等核验后，将 `gate` 构建入口、容器镜像与黄金协议向量唯一真源全面切换至 Rust，并彻底移除 Go 源码与 Go 工具链依赖，达成 Conflua **核心业务 100% 纯 Rust 单语言**。
- **现状问题**：Flow 3.2 完成后仓库内并存 Rust 与 Go 两份 `gate` 实现；`web/` 单元测试、`viteRemoteGateMock.ts` 及 4 份 `Dockerfile*` 仍引用 `gate/protocol/v1/fixtures/`；`Makefile` 的 `gate-test`/`gate-build` 与 `gate/Dockerfile*` 仍依赖 Go 编译器。

## Scope / 范围

- **纳入本轮范围**：
  1. **协议黄金向量唯一真源收口**：
     - 将 `web/tests/services/pairingApi.test.ts`、`web/tests/services/remoteContext.test.ts`、`web/scripts/viteRemoteGateMock.ts` 与 `Dockerfile`、`Dockerfile.cn`、`gate/Dockerfile`、`gate/Dockerfile.cn` 中的 `gate/protocol/v1/fixtures` 引用统一切换至 `crates/conflua-protocol/fixtures/v1`；
     - 移除 `conflua-protocol` 中对比旧 Go fixture 目录的过渡断言。
  2. **容器镜像与构建入口切至 Rust `conflua-gate`**：
     - 更新 `gate/Dockerfile` 与 `gate/Dockerfile.cn`：保留现有 `web-build`、`docs-build`、`portal-build` 三个前端构建阶段不变，将 `golang:1.25-alpine` 阶段替换为多阶段 Rust `conflua-gate` 构建（与主 `Dockerfile` 同源 Rust 版本 + `desktop/Cargo.toml` stub 解析 workspace），运行时镜像产出 `/usr/local/bin/gate`、保持非 root 用户 `gate (10001)`、`WORKDIR /var/lib/conflua-gate`、`EXPOSE 8443` 与完全一致的 `ENTRYPOINT`/`CMD` 契约；
     - 更新 `Makefile`：`gate-test` 切为 `cargo test -p conflua-protocol -p conflua-gate --locked`，`gate-build` 切为 `cargo build --release -p conflua-gate --locked` 并复制到 `build/gate$(GATE_BIN_EXT)`，移除 `GATE_CC`/CGO 变量；
     - 更新 `tests/contract/test_remote_access_parity.py` 默认使用 Rust `conflua-gate`（移除对宿主机 `go` 环境的依赖）。
  3. **压测验证与 Go 源码退役**：
     - 编写并实跑 Rust `conflua-gate` 本地压测验证（并发连接、多路并发 HTTP 流下载/上传、WebSocket 双向消息吞吐、心跳超时回收、内存占用与断线重连稳态），将实测指标落盘至验证文档；
     - 删除 Go 源码与模块清单：`gate/cmd/`、`gate/internal/`、`gate/protocol/`、`gate/go.mod`、`gate/go.sum`（保留 `gate/Dockerfile` 与 `gate/Dockerfile.cn` 原路径以兼容既有镜像构建脚本与 Orbit 配置）；
     - 同步更新 `README.md`、`README.en.md`、`Makefile` help 及相关部署/开发文档中关于 Go 工具链的前置说明。
- **明确不纳入范围**：
  - 不改动外部公网域名、Orbit 基础设施路由或容器启动参数契约；
  - 不执行跨业务 crate 的大文件架构拆解（留待阶段四 Flow 4.1）。

## Acceptance criteria / 验收标准

- **A01（容器与构建契约 100% 对等）**：`gate/Dockerfile` 与 `gate/Dockerfile.cn` 保持 `/usr/local/bin/gate`、非 root `gate (10001)`、`EXPOSE 8443` 及全部 `CMD` 参数不变；`make gate-test`、`make gate-build` 在无 Go 环境下独立通过并产出 `build/gate`（零 OpenSSL 动态库依赖）。
- **A02（黄金向量与 Web/容器引用全绿）**：全仓零 `gate/protocol/v1/fixtures` 残留引用；`web` 全量测试（含 `pairingApi.test.ts`、`remoteContext.test.ts`）与 `conflua-protocol` 单测全绿。
- **A03（压测与端到端实测达标）**：并发连接/64 并发流背压/WS 吞吐/心跳超时/断线重连压测全部通过且无句柄或内存泄漏；`tests/contract/test_remote_access_parity.py` 全绿。
- **A04（Go 工具链清零且全仓门禁全绿）**：仓库内零 `.go` / `go.mod` / `go.sum` 文件；`make check`、`make test`、`make gate-test`、`make gate-build` 与文档相对链接校验全绿。

## Workload and decomposition / 工作量与拆分

- 单一计划按 3 个步骤推进：① 迁移黄金向量引用并更新 `gate/Dockerfile*`、`Makefile` 与 `test_remote_access_parity.py`；② 执行本地压测验证与二进制/依赖核验；③ 删除 Go 源码、更新文档并执行全仓回归验收。

## Questions and decisions / 未决问题与决定

无未决项，全部关键决策已拍板：

- **D01（保留 `gate/Dockerfile` 与 `gate/Dockerfile.cn` 路径）**：退役 Go 源码后保留 `gate/` 目录下的两份 Dockerfile 原路径，确保既有镜像构建命令与外部部署流水线无需改路径。
- **D02（无 Go 依赖的契约验收）**：切流后 `tests/contract/test_remote_access_parity.py` 直接编译/调用 `target/{debug,release}/conflua-gate`，消除 CI 与本地测试对 Go SDK 的隐式依赖。

## Risks and review / 风险与审查记录

- **风险**：
  1. 本机若未启动 Docker Daemon 时，真实 `docker build -f gate/Dockerfile .` 可能受环境限制，须做 Dockerfile 语法与阶段 COPY 路径静态校验并在验收报告中如实记录容器实构状态；
  2. 切流前若 `gate/Dockerfile*` 的 Rust 多阶段构建需复用 workspace `Cargo.lock`，须像主 `Dockerfile` 一样构造最小 `desktop/Cargo.toml` stub 避免拉入 Tauri/WebView GUI 依赖。
- **来源与审查**：属于 [Phase II 蓝图](../design/20270101-rust-tauri-phase2-roadmap.md) 阶段三 Flow 3.3，前置 Flow 3.2，无待定项。
