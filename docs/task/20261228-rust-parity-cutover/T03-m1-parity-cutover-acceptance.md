# Task / 子任务 T03：m1-parity-cutover-acceptance

最后修改时间: 2026-12-28 12:41:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[20261228-rust-parity-cutover.md](../../intent/20261228-rust-parity-cutover.md)、[20261228-rust-parity-cutover.md](../../plan/20261228-rust-parity-cutover.md)（修订 1）。
- 交付目标与验收：作为 **M1 分界线守门员** 独立审查 Stage 5 全部真实 diff、执行全仓门禁、双端全量黑盒契约、本机 macOS arm64 真实 Rust sidecar 打包与隔离冒烟（含存量 Python `validate_desktop_archive()` 实测校验真实产出 `.zip`、`codesign`、`lipo`、`otool -L` 零 OpenSSL）、Phase I 终版基准对比数据与文档链接检查，落盘 `docs/verification/20261228-rust-parity-cutover.md`（覆盖 `A01`–`A04`）。
- 严格可写范围：仅 `docs/verification/20261228-rust-parity-cutover.md` 与本任务文档，严禁修改代码。

## Delivery and evidence / 交付与验证证据

- **工作区与基线**：`conflua-pure-rust`（分支 `conflua/pure-rust`，起始基线 `fbca79b7`），本机验收环境 `Darwin arm64`（`macOS-26.5.2`、`rustc 1.98.1`、`Python 3.12.10`）。
- **实际变更与偏差**：按只读约束仅落盘正式验收报告 [20261228-rust-parity-cutover.md](../../verification/20261228-rust-parity-cutover.md) 并回填本任务文档；未修改任何业务/脚本/测试代码，未执行 `git commit` / `git push`。
- **检查结果（全部绿灯）**：
  - M1 红线审计：`src/conflua/**`、`packaging/tauri/backend.spec`、`migrations/**`、`web/**`、`desktop/src/**`、`gate/**` 零改动；0 私人路径泄露、0 断链、CI YAML 合法、`make -n` 双模式展开无误。
  - 全仓门禁与单测：`git diff --check`、`make check`、`cargo test --workspace --locked`（**174 passed**）、`pytest tests/unit/packaging -v`（**145 passed in 2.87s**）全通过。
  - 双端全量黑盒契约对拍：Python 端 **30/30 passed（39.52s）**，Rust → Rust 端 **30/30 passed（21.10s）**。
  - 本机真实打包与冒烟：`make desktop-build` + 隔离 `HOME` 下 `make desktop-smoke` 全绿；`shasum -a 256 -c` OK、`codesign --verify --deep --strict --verbose=2` 通过、`lipo -archs` 双 `arm64`、`otool -L` 零 OpenSSL/外部动态库、`_internal/` 零 Python 运行时，真实 `dist/conflua-0.239.2-macos-arm64.zip`（`23.39 MiB`）通过存量 Python `validate_desktop_archive()` 校验。
  - 终版基准实测：`--version` `6.68 ms`（26.53x）、`migrate` `11.90 ms`（46.82x）、55 工具 `mcp` `7.70 ms`（60.44x）、`desktop-host` 就绪 `23.50 ms`（41.10x）、空载 RSS `16.94 MiB`（15.58x 降低）、ZIP 包体 `23.39 MiB`（较历史 Python ~42 MiB 缩减 ~44.3%）。
- **风险与阻塞**：无 P0/P1 阻塞缺陷（记录 2 项非阻塞 P2 文案观察项）；Windows x64 CI、macOS `amd64`/`.p12` 实机签名与 TCC 延续、真实 `docker build`、`help/` VitePress 构建及在线 PostgreSQL 联调已如实标注为环境受限待补验项。
