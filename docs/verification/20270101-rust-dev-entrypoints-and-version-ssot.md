# Verification / 验证：rust-dev-entrypoints-and-version-ssot

最后修改时间: 2027-01-01 01:05:30

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **审查基线与对象**：`conflua/rust-phase2` 分支（基线 `b7d8fb50`，当前 `conflua-rust-phase2` worktree 根目录），对照 [意图文档](../intent/20270101-rust-dev-entrypoints-and-version-ssot.md)（`A01`–`A05`、`D01`–`D04`）与 [计划文档](../plan/20270101-rust-dev-entrypoints-and-version-ssot.md) 完成两轮独立审查与实跑复验。
- **实际差异范围**：
  - Rust 后端与配置：`crates/conflua-server/src/main.rs`、`crates/conflua-http/src/state.rs`、`crates/conflua-http/src/runtime_adapter.rs`、`desktop/Cargo.toml`
  - 构建、安装与版本脚本：`Makefile`、`scripts/project_meta.py`（新增）、`scripts/version_calc.py`、`scripts/desktop_build.py`、`scripts/release.py`、`scripts/install_cli.py`、`scripts/uninstall.py`
  - 测试：`tests/contract/conftest.py`、`tests/unit/packaging/test_install_cli.py`（新增）、`tests/unit/packaging/test_{desktop_build,release,uninstall,version_calc}.py`
  - 文档：`README.md`、`README.en.md`、`docs/guide/releases.md`、`docs/plan/20270101-rust-dev-entrypoints-and-version-ssot.md`（新增）
- **红线核查（全部通过）**：
  - 主仓库工作区保持洁净（`git status --short` 为空），零误改；
  - `src/conflua/`、`packaging/tauri/backend.spec`、`plugins/conflua/hooks/export_session_id.py` 均完好保留且零 diff；
  - 全仓 `scripts/` 与 `tests/contract/conftest.py` 扫描零 `from conflua` / `import conflua`；
  - `git diff --check` 零空白/行尾格式告警；全部变更与新增 Markdown 文档相对链接 0 断链、0 宿主机个人绝对路径泄露。
- **两轮审查闭环记录**：
  - **首轮（Blocked）**：检出 2 项 Blocker（无 `CONFLUA_PROFILE` 容器态 `CONFLUA_STATIC__DIRECTORY=./static` 回归为 `404`；计划文档含本机个人绝对路径）、1 项 Major（自定义 `data_root` / `profile=debug` 下 SQLite 调度锁产生嵌套 `data/data/` 目录且与实际 DB 路径脱节）及 1 项 Minor（`scripts/uninstall.py` 调用 `uv` 子进程未透传 `active_env`）。
  - **二轮（Accepted）**：主责已全部收口修复并补充 3 项针对性单测；独立复审真实 diff、重跑容器 `./static` 与 `profile=debug` 调度锁实测及全量门禁，4 项问题均确认彻底关闭。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `Makefile` `webapi` / `migrate` 已切至 `cargo run --locked -p conflua-server` 与 `cargo run --locked -p conflua-cli -- migrate`（透传 `CONFLUA_PROFILE`）。独立实测通过：① `conflua-cli migrate` 在 `CONFLUA_PROFILE=debug` 下连续两次幂等完成迁移且零写入 `~/.conflua`；② `conflua-server` 在 `CONFLUA_PROFILE=debug` 下按 `.env.debug` 正确解析 `CONFLUA_DATA__DIRECTORY`、`CONFLUA_IMAGES__BACKEND` / `CONFLUA_IMAGES__LOCAL__DIRECTORY`、`CONFLUA_STATIC__DIRECTORY`、`CONFLUA_REMOTE_ACCESS__VISIBLE`，零写入 `~/.conflua`，且 SQLite 调度锁紧邻实际 DB 文件（`dev-data/conflua.db.dispatch.lock`，无嵌套 `dev-data/data/`）；③ 模拟无 `CONFLUA_PROFILE` Docker 容器态（`CONFLUA_STATIC__DIRECTORY=./static`）实测 `GET /api/app` 与 `GET /` 均返回 `200`；④ `CONFLUA_DATABASE__AUTO_MIGRATE=false` 跳过自动迁移，非法 `IMAGES__BACKEND` / 布尔配置均立即 Fail-Fast（exit 2）；⑤ `conflua_server`（6 项）与 `conflua_http`（含 `effective_images_root` 与 `resolve_sqlite_dispatch_lock_path_prefers_actual_db_path`）单测全绿。 |
| A02 | 通过 | 隔离目录实测 `scripts/install_cli.py --install-dir <tmp>/bin` 成功编译并安装 Rust `conflua`，`<tmp>/bin/conflua --version` 输出 `conflua, version 0.251.0`（与根 `Cargo.toml` 一致）；二次运行命中源码与 receipt 指纹跳过 `cargo build`；`--force` 强制重装；`scripts/uninstall.py --dry-run --install-dir <tmp>/bin` 准确识别 receipt 校验通过的 Rust 二进制与遗留 `uv tool conflua` 且零写入。单测完整覆盖 `D02` 目录优先级、构建失败不删旧 `uv tool`、SHA-256 不匹配防误删、Windows 进程占用提示以及 `uv` 子进程隔离 `env` 透传（`test_uninstall_forwards_isolated_env_to_uv_subprocesses`）。 |
| A03 | 通过 | `grep -rnE "from conflua\|import conflua" scripts/ tests/contract/conftest.py` 返回空；根 `Cargo.toml` `[workspace.package].version`（`0.251.0`）确立为唯一真源，`desktop/Cargo.toml` 改为 `version.workspace = true`；`scripts/project_meta.py` 仅使用标准库且插件/marketplace 校验与 `src/conflua/resources.py` 100% 对齐；`version_calc.py`、`desktop_build.py --check-version`、`release.py` 在有/无 `src/conflua/__init__.py` 与 `version.workspace = true` 场景下均有单测覆盖并实跑通过。 |
| A04 | 通过 | 二轮修复后独立重跑 `make check`、`make test`（Python + Web + 全工作区 Rust）、`scripts/desktop_build.py --check-version`、`scripts/version_calc.py` 与 `git diff --check` 全绿。 |
| A05 | 通过 | `Makefile` help、`README.md`、`README.en.md`、`docs/guide/releases.md` 与实现完全一致；`docs/plan/20270101-rust-dev-entrypoints-and-version-ssot.md` 已清理个人绝对路径；全部变更/新增 Markdown 文档相对链接 0 断链、0 个人绝对路径泄露。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| 红线与仓库状态核查（主仓 `git status`、保留文件 diff、`grep from/import conflua`、`git diff --check`） | 二轮复验通过：主仓洁净；`src/conflua/`、`packaging/tauri/backend.spec`、`plugins/conflua/hooks/export_session_id.py` 无改动；`scripts/` 与 `tests/contract/conftest.py` 零 `from conflua` / `import conflua`；`git diff --check` 零告警。 |
| `uv run --locked --no-sync python scripts/desktop_build.py --check-version` | 二轮复验通过（exit 0，输出 `0.251.0`）。 |
| `uv run --locked --no-sync python scripts/version_calc.py` | 通过（exit 0，推导 `version: 0.279.1`、`android_version_code: 279001`，默认 dry-run 未改文件）。 |
| `make check` | 二轮复验通过（exit 0）：`mypy src tests`（588 文件）、`mypy migrations`（12 文件）、`mypy` 7 个维护脚本（含 `scripts/project_meta.py`）、`ruff check` / `ruff format --check`（1535 文件）、`web` `vue-tsc` / `eslint` / `prettier --check`、`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings` 全绿。 |
| `make test` | 二轮复验通过（exit 0）：`pytest tests/unit scripts/test_agent.py`（1779 passed, 2 skipped，含新增 `test_uninstall_forwards_isolated_env_to_uv_subprocesses`）、`web` Vitest（210 files / 1428 passed）、`cargo test --workspace --locked`（全工作区 444 passed, 0 failed，含 `conflua_server` 6 项与 `conflua_http` 74 项）。 |
| 隔离实测 `conflua-server`（二轮复测 Blocker 1：无 `CONFLUA_PROFILE` + `CONFLUA_STATIC__DIRECTORY=./static` 容器态） | 通过：`GET /api/app` 返回 `200`（`version="0.251.0"`, `remoteAccessVisible=true`），`GET /` 返回 `200` 并正确响应 `./static/index.html`。 |
| 隔离实测 `conflua-server`（二轮复测 Major 3：`CONFLUA_PROFILE=debug` + 自定义 `CONFLUA_DATA__DIRECTORY=./dev-data`） | 通过：`GET /api/app`（`remoteAccessVisible=false`）与 `GET /` 均返回 `200`，隔离 `HOME/.conflua` 未被创建，生成 `dev-data/conflua.db.dispatch.lock` 且无 `dev-data/data/` 嵌套目录。 |
| 隔离实测 `conflua-cli migrate`、`AUTO_MIGRATE=false` 与非法配置 Fail-Fast（首轮已实测，二轮未改相关分支） | 通过：`conflua-cli migrate` 连续两次 exit 0 幂等迁移且不碰 `~/.conflua`；`AUTO_MIGRATE=false` 跳过迁移（空库表列表 `[]`）；非法 `IMAGES__BACKEND=s3`、`AUTO_MIGRATE=maybe`、`VISIBLE=nope` 均 exit 2 Fail-Fast。 |
| 隔离实测 `scripts/install_cli.py --install-dir <tmp>/bin` 与 `scripts/uninstall.py --dry-run --install-dir <tmp>/bin` | 通过：首装产出 `conflua`（`conflua, version 0.251.0`）与 `.conflua-cli-receipt.json`；二次命中指纹跳过编译；`--force` 强制重装；`uninstall.py --dry-run` 准确预览移除计划且零写入。 |
| Markdown 相对链接与本机绝对路径扫描 | 二轮复验通过：`README.md`、`README.en.md`、`docs/guide/releases.md` 与 `docs/{intent,plan,verification}/20270101-rust-dev-entrypoints-and-version-ssot.md` 相对链接 0 断链、0 个人绝对路径泄露。 |

## Resolved findings / 首轮问题收口确认

| 编号 | 级别 | 位置 | 修复与复验状态 |
| --- | --- | --- | --- |
| #1 | Blocker | [crates/conflua-server/src/main.rs](../../crates/conflua-server/src/main.rs#L145-L148) | **已关闭**：显式 `CONFLUA_STATIC__DIRECTORY` 改按 `cwd` 解析并补充 `no_profile_container_static_dir_resolves_against_cwd`；二轮实测容器态 `GET /` 返回 `200`。 |
| #2 | Blocker | [docs/plan/20270101-rust-dev-entrypoints-and-version-ssot.md](../plan/20270101-rust-dev-entrypoints-and-version-ssot.md#L14) | **已关闭**：第 14、61 行已改为通用工作区表述，全量文档扫描 0 个人路径泄露。 |
| #3 | Major | [crates/conflua-http/src/runtime_adapter.rs](../../crates/conflua-http/src/runtime_adapter.rs#L2198-L2240) | **已关闭**：新增 `resolve_sqlite_dispatch_lock_path` 并由 `conflua-server` 透传实际 SQLite DB 路径，补充 `resolve_sqlite_dispatch_lock_path_prefers_actual_db_path`；二轮实测锁文件位于 `dev-data/conflua.db.dispatch.lock` 且无嵌套 `dev-data/data/`。 |
| #4 | Minor | [scripts/uninstall.py](../../scripts/uninstall.py#L73-L120) | **已关闭**：所有 `uv` 子进程调用均透传 `env=dict(active_env)`，新增 `test_uninstall_forwards_isolated_env_to_uv_subprocesses` 并通过。 |

## Risks and conclusion / 风险与结论

- **验收结论**：**`Accepted`**（`A01`–`A05` 与 `D01`–`D04` 全部满足，可以进入提交流程；本验收未执行 `git commit` / `git push`）。
- **低优先级剩余观察项（不阻塞本轮交付）**：
  - `crates/conflua-server/src/main.rs` 中既有数字/布尔项（`CONFLUA_SERVER__PORT`、`CONFLUA_DATABASE__SQLITE_BUSY_TIMEOUT_MS`、`CONFLUA_DATABASE__TSID_NODE`、`CONFLUA_REMOTE_ACCESS__ENABLED`）非法值仍沿用静默回退默认行为，与新增配置项的严格 Fail-Fast（exit 2）略有口径差异，可在后续配置收敛时统一。
  - Windows 上正在运行的 `conflua mcp` 锁定 `conflua.exe` 时的替换/卸载错误提示路径在 macOS 审查环境下已完成源码审计与单测覆盖，后续可由 Windows CI / 实机持续保障。
