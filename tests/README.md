# Conflua 测试规范与目录说明

本仓当前为**纯 Rust 后端 / CLI / Gate + Vue Web + Python 打包维护脚本 + Android** 四端架构。默认测试入口遵循快、稳、面向明确端口的原则，不混入压测、重集成测试或覆盖率门槛。

## 1. 测试分层边界

| 层级 | 位置 | 允许依赖 | 默认是否运行 |
| --- | --- | --- | --- |
| **纯单元测试** | `crates/*/src/`、`desktop/src/`、`web/tests/`、`tests/unit/packaging/`、`scripts/test_agent.py`、`mobile/android/app/src/test/` | 内存替身、`tmp_path`、fake adapter/runner/clock | 是（`make test` / `make android-test`） |
| **最小持久化 / 协议集成测试** | `crates/*/tests/`（含 `conflua-http/tests/`、`conflua-cli/tests/`、`conflua-storage/tests/`、`conflua-protocol/tests/`、`conflua-remote/tests/`、`conflua-gate/tests/`、`conflua-desktop-host/tests/`） | 仅验证内存替身无法证明的真实边界：SQL 参数绑定、约束/外键冲突、事务回滚、迁移、路由/错误信封、TLS/协议帧、Hook 与 updater 边界 | 是（`cargo test --workspace --locked` / `make gate-test`） |
| **按需压测与稳定性验证** | `crates/conflua-gate/tests/stress_and_stability.rs`（`#[ignore]`） | 并发设备、窗口背压、长流/WS 突发、重连稳定性 | 否，仅按需执行 `make gate-stress` |
| **声明式 E2E 验收流** | 独立隔离端口与测试数据（如 Playwright / `pomelo-pw`） | 仅守核心跨端主链路；核验测试数据幂等清理归零、服务端日志零 `Error`/`Fatal`，完成后清理临时登录态与报告 | 否，独立于默认单测入口 |

> **说明**：原 Python 黑盒契约套件 `tests/contract/` 已退役移除，全部高价值契约已由 `crates/conflua-http/tests/`（`http_boundaries_and_static.rs`、`external_session_and_guards.rs`、`protocol_and_lifecycle.rs`）、`crates/conflua-cli/tests/`（`cli_and_mcp_contract.rs`、`hook_claude_session_start.rs`）及其他 `crates/*/tests/` 集成测试全面承接。

## 2. 五不做红线（评审发现即不合规）

1. **不做依赖真实设施的单元测试**：纯单测严禁依赖真实数据库、内存 SQLite、完整应用宿主、整页挂载（Router + Store + API）、真实 HTTP 管道、真实外部服务或子进程；不用 mock 或测试专用生产分支遮掩依赖。真实持久化/协议边界归入 `crates/*/tests/` 独立集成测试层。
2. **不做无依据的并发、压测或性能单测**：不在默认单测里写 `sleep`、多线程竞态或耗时断言；压测统一标为 `#[ignore]` 并经独立入口（如 `make gate-stress`）执行。
3. **不做静态布局、目录镜像或实现复述测试**：不为目录结构、文件名清单、命名规则或类型移动写镜像测试；不断言私有实现细节或内部调用顺序。
4. **不为清理工作新增反向断言测试**：删除旧逻辑、废弃字段或兼容层后，直接删除失效测试并迁移有效断言，严禁新增“断言旧行为不存在”的反向测试。
5. **不追覆盖率数字、不设覆盖率门槛**：不为刷覆盖率补测试，不向默认单测入口添加覆盖率脚本或门槛。

## 3. 各端命令与显式警告排查门禁

### 默认质量与测试入口

- **全量检查**：`make check`（Python `mypy` / `ruff`、Web `typecheck` / `lint` / `format`、Rust `cargo fmt --check` / `cargo clippy --workspace --all-targets -- -D warnings`）
- **默认三端测试**：`make test`（依次执行 `test-python`、`test-web`、`test-rust`）

### 分端命令与警告排查

| 端 | 常用命令 | 显式警告 / 静态检查门禁 |
| --- | --- | --- |
| **Rust 后端 / CLI / Gate / Desktop** | `cargo test --workspace --locked`；Gate 定向 `make gate-test`；按需压测 `make gate-stress` | `cargo clippy --workspace --all-targets -- -D warnings` 零警告（同时保持 `cargo fmt --all --check` 通过） |
| **Vue Web** | `cd web && corepack pnpm run test` | 排查隐藏警告必须运行 `cd web && corepack pnpm test -- --reporter=default --silent=false --no-color`，要求**零 Vue / 运行时警告**，严禁全局静默 `console` 或框架警告 |
| **Python 打包与维护脚本** | `uv run --locked --no-sync pytest tests/unit/packaging scripts/test_agent.py` | `make check-python`（`mypy --strict` + `ruff check` + `ruff format --check`）；本机跨平台单测须 0 failed，不得用 `skip` 掩盖核心逻辑缺陷 |
| **Android** | `make android-test` | 保持 Gradle 单元测试隔离内存替身，不依赖真机或外部网络 |

## 4. 变更与漂移清理纪律

- 生产接口、脚本参数或打包资源变更后，同步更新或删除失效测试、过期 fixture 与遗留 helper，不以旧测试反推已退役需求。
- 失败用例须定位根因（修生产实现或修测试替身/环境），不得通过弱化断言、新增兼容别名或跳过核心用例掩盖问题。
- 交付验证需列明保留/新增/删除的测试、五不做红线核对、警告是否清零，以及实际执行的命令与真实结果。
