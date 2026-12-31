# Verification / 验证：rust-core-architecture-debt-cleanup

最后修改时间: 2027-01-01 04:29:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **审查基线与对象**：`conflua/rust-phase2` 分支（基线 `d837406c`，当前 `conflua-rust-phase2` worktree 根目录），对照 [意图文档](../intent/20270101-rust-core-architecture-debt-cleanup.md)（`A01`–`A04`、`D01`–`D03`）、[总计划](../plan/20270101-rust-core-architecture-debt-cleanup.md) 及 4 份子任务交付记录（`T01`–`T04`），完成两轮独立审查与全栈终局实测。
- **子任务核对摘要**：
  - **`T01`（`conflua-storage` 3 处巨型仓储拆解）**：**通过**。`messages.rs`（7,843 行）、`rooms.rs`（3,876 行）、`member_ops.rs`（3,417 行）已拆为 20 个生产子文件（最大 `1,066` 行，全部 `≤ 1,200` 行）+ 3 个 `tests.rs`；全量函数定义数（74/56/36）、`#[cfg]` 分支与单测数（6/3/6）100% 逐一等价，无内联测试残留，SQL 与事务行为零漂移。
  - **`T02`（`conflua-http` 4 处 + `conflua-runtimes` 3 处巨型模块拆解）**：**通过**。`routes/members/mod.rs`（5,985）、`routes/rooms.rs`（4,972）、`routes/messages.rs`（3,222）、`runtime_adapter.rs`（3,904）、`codex/adapter.rs`（4,409）、`manager.rs`（3,501）、`acp/adapter.rs`（3,095）已拆为 32 个生产子文件（最大 `1,009` 行，全部 `≤ 1,200` 行）+ 7 个 `tests.rs`；全量函数定义数（124/84/59/97/76/93/76）、`#[cfg(unix/windows)]` 分支（1/1/0/3/0/3/0）与单测数（7/10/6/8/9/9/14）100% 逐一等价，`mod.rs` 再导出完整。
  - **`T03`（废弃 `sidecar.rs` 清零、`#[allow]` 审查与 Workspace 依赖统一）**：**通过**。`crates/conflua-domain/src/sidecar.rs` 已彻底删除；5 项活跃桌面壳符号迁至 `crates/conflua-domain/src/desktop_shell.rs`（`WindowGeometry` camelCase 字段与 `shell_messages` 8 键完全等价；删除 3 项旧 sidecar 单测 + 新增 2 项 `desktop_shell` 单测，解释工作区测试数 `503 → 502`）；全仓零 `conflua_domain::sidecar` / `SidecarEvent` / `ReadyPayload` / `ErrorPayload` 残留；12 个 `crates/*/Cargo.toml` 实现 0 处非 workspace 直接依赖，`desktop/Cargo.toml` 继承 `serde`/`serde_json`/`url`，`Cargo.lock` 零无谓改动；独立临时工作区模拟 `gate/Dockerfile*` stub 执行 `cargo check -p conflua-gate --locked --offline` 通过（`rc=0`）。
  - **`T04`（文档终版收敛与全栈终局实测）**：**通过**。全栈实跑门禁、黑盒契约测试与隔离 `HOME` 桌面打包冒烟一次通过；首轮检出的 2 项文档事实偏差（`backend-architecture.md` 依赖图/文件路径/锁名、`help/content/{,en/}reference/cli.md` 过期命令）已于二轮全部闭环并通过脚本自动化校验。
- **红线核查（全部通过）**：主仓洁净、`git diff --check` 零告警、58 份活跃及 T10 文档 0 断链、0 宿主机个人绝对路径泄露。

## Round-1 Findings Closure / 首轮缺陷二轮闭环核验

| 编号 | 原级别 | 位置 | 二轮核验结果与回归证据 |
| --- | --- | --- | --- |
| #1 | Major | [docs/design/backend-architecture.md](../../docs/design/backend-architecture.md#L36-L76) & [L103](../../docs/design/backend-architecture.md#L103) | **已闭环**：<br>1. 自动化解析脚本逐一比对 Mermaid 依赖图与全部 13 个真实 `Cargo.toml` 非 dev 直接依赖，确认 **`MERMAID_EXACT_MATCH (13 crates)`**（含 `RT --> D & S`、`RM --> D & P & S`、`H --> D & S & W & DH & RM & RT`、`DR --> D & S & W & DH & RM & RT & H`、`SRV --> D & S & W & DH & H`）；<br>2. 目录树已修正为真实的 `src/remote_routes.rs` 与 `src/desktop_routes.rs`；<br>3. 文件锁名已修正为 `<db_path>.dispatch.lock`（默认库 `conflua.db.dispatch.lock`）。 |
| #2 | Major | [help/content/reference/cli.md](../../help/content/reference/cli.md#L16)、[help/content/en/reference/cli.md](../../help/content/en/reference/cli.md#L16) | **已闭环**：中英文第 16 行均已移除已失效的 `uv run --locked conflua`，更新为 `cargo run --locked -p conflua-cli -- ...`（或先执行 `make install` 安装本地 `conflua` 命令）；全仓活跃文档巡检零 `uv run (--locked )?conflua` / `python -m conflua` 残留。 |

## Decomposition & Dependency Audit / 10 处拆解与 `cargo tree -d` 独立核验

### 1. 10 处目标模块拆解独立核对（全部达标）

| 原目标文件 | 基线行数 | 生产子文件数 | 最大生产子文件行数 | 函数定义数（前→后） | `#[cfg(unix/windows)]`（前→后） | 单测数（前→后） |
| --- | ---: | ---: | ---: | :---: | :---: | :---: |
| `conflua-storage/src/repo/messages.rs` | `7,843` | 9 | `1,066` (`queries.rs`) | `74 → 74` | `0 → 0` | `6 → 6` |
| `conflua-storage/src/repo/rooms.rs` | `3,876` | 6 | `854` (`lifecycle.rs`) | `56 → 56` | `0 → 0` | `3 → 3` |
| `conflua-storage/src/repo/member_ops.rs` | `3,417` | 5 | `963` (`presence.rs`) | `36 → 36` | `0 → 0` | `6 → 6` |
| `conflua-http/src/routes/members/mod.rs` | `5,985` | 6 | `886` (`binding.rs`) | `124 → 124` | `1 → 1` | `7 → 7` |
| `conflua-http/src/routes/rooms.rs` | `4,972` | 4 | `1,009` (`channels.rs`) | `84 → 84` | `1 → 1` | `10 → 10` |
| `conflua-http/src/routes/messages.rs` | `3,222` | 4 | `497` (`inbox_queue.rs`) | `59 → 59` | `0 → 0` | `6 → 6` |
| `conflua-http/src/runtime_adapter.rs` | `3,904` | 5 | `976` (`delivery.rs`) | `97 → 97` | `3 → 3` | `8 → 8` |
| `conflua-runtimes/src/codex/adapter.rs` | `4,409` | 5 | `860` (`session.rs`) | `76 → 76` | `0 → 0` | `9 → 9` |
| `conflua-runtimes/src/manager.rs` | `3,501` | 5 | `726` (`lifecycle.rs`) | `93 → 93` | `3 → 3` | `9 → 9` |
| `conflua-runtimes/src/acp/adapter.rs` | `3,095` | 3 | `818` (`worker.rs`) | `76 → 76` | `0 → 0` | `14 → 14` |

### 2. `cargo tree --workspace -d --depth 1 --locked` 独立审计归档（遵循 `D03`）

- **直接依赖收口结果**：12 个 `crates/*/Cargo.toml` 全部 0 处非 workspace 直接依赖；`desktop/Cargo.toml` 已继承 `serde`/`serde_json`/`url`（保留 `tauri*` 与 `windows-sys`）；`Cargo.lock` 零无谓改动。
- **剩余多版本分叉（全部源于上游第三方传递依赖锁定，不强行 patch/fork）**：
  - 加密与随机族：`base64`（`0.21.7` / `0.22.1` / `0.23.1`）、`getrandom`（`0.2.17` / `0.3.4` / `0.4.4`）、`rand`（`0.8.8` / `0.9.5`）、`rand_core`（`0.6.4` / `0.9.5`）、`rand_chacha`（`0.3.1` / `0.9.0`）、`digest`（`0.10.7` / `0.11.3`）、`sha2`（`0.10.9` / `0.11.3`）、`crypto-common`（`0.1.7` / `0.2.2`）、`block-buffer`（`0.10.4` / `0.12.3`）、`cpufeatures`（`0.2.17` / `0.3.2`）、`const-oid`（`0.9.6` / `0.10.3`）；
  - 容器与解析族：`hashbrown`（`0.12.3` / `0.15.5` / `0.17.2`）、`indexmap`（`1.9.3` / `2.15.0`）、`foldhash`（`0.1.5` / `0.2.0`）、`miniz_oxide`（`0.8.9` / `0.9.1`）；
  - 宏与根证书族：`syn`（`2.0.119` 由 `tauri-codegen`/`schemars` 拉入，`3.0.12` 由 `tokio-macros`/`serde_derive`/`thiserror-impl` 拉入）、`webpki-roots`（`0.26.11` 兼容桥接层至 `1.0.12`）；
  - 同版本因 host build-dep 与 target dep 或 feature 集不同重复出现：`bitflags`、`byteorder`、`fastrand`、`libc`、`log`、`objc2`、`objc2-foundation`、`serde`、`serde_core`、`serde_json`、`smallvec`、`stable_deref_trait`、`tauri-utils`、`time`、`typenum`、`uuid`。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | 全部 10 处超长 Rust 模块拆分为 52 个生产子文件（最大 `1,066` 行，均 `≤ 1,200` 行）+ 10 个独立 `tests.rs`；函数定义数、`#[cfg]` 分支与单测 100% 逐一等价，`mod.rs` 再导出完整，全量契约测试零漂移。 |
| A02 | 通过 | `crates/conflua-domain/src/sidecar.rs` 已删除并迁出 5 项桌面壳符号至 `desktop_shell.rs`，全仓零 `sidecar` 残留；12 个业务 crate 零非 workspace 直接依赖、`Cargo.lock` 无变动、Dockerfile stub 模拟编译通过、`cargo tree -d` 已独立归档、`clippy -D warnings` 零告警。 |
| A03 | 通过 | 全栈终局命令全部一次通过：`make check`、`make test`（`214` / `1,428` / `502`）、`make gate-test`（`52`）、`make gate-build`（`7.01 MiB` 零 OpenSSL）、`pytest tests/contract`（`94 passed`）、隔离 `HOME` 下 `make desktop-build` 与 `make desktop-smoke`（`readyMs=31.29`、`rssMib=30.56`，`shasum` 与 `codesign` 均通过）。 |
| A04 | 通过 | 全部架构与用户文档统一收敛为纯 Rust + Tauri 2 单进程唯一口径：`backend-architecture.md` 13 crate 依赖图与真实 `Cargo.toml` 精确匹配、目录树与锁名准确；中英文 `help/content/` 与 `docs/guide/` 零过期 Python/Go/sidecar/CLI 命令；58 份文档 0 断链、0 宿主机个人绝对路径泄露。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `make check` | 通过（exit 0）：`mypy`（14 源文件）、`ruff check`/`ruff format --check`（996 文件）、`web`（`vue-tsc`/`eslint`/`prettier --check`）、`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings` 全绿。 |
| `make test` | 通过（exit 0）：`pytest` 214 passed in `4.29s`、`web` Vitest 210 files / `1,428 passed`、`cargo test --workspace --locked` **502 passed, 0 failed**。 |
| `make gate-test` | 通过（exit 0）：`conflua-gate` 45 + `conflua-protocol` 7，共 52 passed, 0 failed。 |
| `make gate-build && otool -L build/gate && ./build/gate --help` | 通过（exit 0）：产出 `build/gate`（`7,353,584` bytes / `7.01 MiB`），`otool -L` 仅依赖系统 `CoreFoundation`、`libiconv.2.dylib`、`libSystem.B.dylib`（零 OpenSSL），`--help` 契约一致。 |
| `cargo build -p conflua-cli -p conflua-server -p conflua-gate --locked && uv run --locked --no-sync pytest tests/contract -v` | 通过（exit 0）：**94 passed in 43.46s**。 |
| 隔离 `HOME`/`USERPROFILE` 下 `make desktop-build` & `make desktop-smoke` + 签名/哈希核验 | 通过（exit 0）：产出 `dist/conflua-0.251.0-macos-arm64.zip`（`29,966,783` bytes / `28.58 MiB`）、`dist/Conflua.app`（`71M`，主程序 `39.06 MiB`、薄 CLI `11.67 MiB`）；冒烟通过（**`readyMs=31.29`、`rssMib=30.56`**）；`shasum -a 256 -c` OK、`codesign --verify --deep --strict` OK；临时目录已清理，未触碰宿主机应用。 |
| `gate/Dockerfile*` stub 模拟 + `cargo tree --workspace -d --depth 1 --locked` | 通过：独立临时目录 stub `cargo check -p conflua-gate --locked --offline` exit 0；`cargo tree -d` 已核对归档。 |
| 二轮文档实景核验、链接与红线检查 | 全部通过：Mermaid 依赖图与全部 13 个 `Cargo.toml` 精确匹配（`MERMAID_EXACT_MATCH`）；活跃文档零 `uv run (--locked )?conflua` / `python -m conflua` 残留；58 份文档 0 断链、0 宿主机个人绝对路径；主仓洁净、`git diff --check` 零告警。 |

## Risks and conclusion / 风险与结论

- **最终结论**：**`Accepted`** — T10（Flow 4.1 `rust-core-architecture-debt-cleanup`）`A01`–`A04` 与 `D01`–`D03` 全部满足，首轮 2 项文档事实偏差已彻底闭环，Phase II 全部 4 阶段 / 10 个 Flow 均已高质量达成收口条件，可安全进入最终提交。
