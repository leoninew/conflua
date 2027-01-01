# Intent / 意图：rust-dev-entrypoints-and-version-ssot

最后修改时间: 2027-01-01 00:36:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **所属阶段**：[Phase II 核心业务全 Rust 与 Tauri 原生化实施蓝图](../design/20270101-rust-tauri-phase2-roadmap.md) — **阶段一 / Flow 1.1**。
- **目标定位（对等实现）**：将本地开发入口（`make webapi`、`make migrate`、`make install`、`make uninstall`）与全仓版本唯一真源 100% 对等切换至 Rust，彻底解除 `scripts/` 与 `tests/contract/` 对 `src/conflua/` 的导入耦合，为 Flow 1.3 退役 `src/conflua/` 扫清前置依赖。
- **现状问题**：
  1. `Makefile` 中 `make webapi`、`make migrate`、`make install`、`make uninstall` 仍调用已停更分叉的 Python `src/conflua/` 与 `uv tool`；
  2. `crates/conflua-server/src/main.rs` 尚未消费 `.env.<profile>` 的 `CONFLUA_DATA__DIRECTORY`、`CONFLUA_IMAGES__BACKEND`、`CONFLUA_IMAGES__LOCAL__DIRECTORY`、`CONFLUA_DATABASE__AUTO_MIGRATE`、`CONFLUA_REMOTE_ACCESS__VISIBLE`，在 `make webapi profile=debug` 下会误写宿主机 `~/.conflua`；
  3. `scripts/version_calc.py`、`scripts/desktop_build.py`、`scripts/release.py` 与 `tests/contract/conftest.py` 仍以 `src/conflua/__init__.py` 为版本真源并导入 `conflua` / `conflua.resources`。

## Scope / 范围

- **纳入本轮范围**：
  1. **开发服务与迁移入口对等切至 Rust**：
     - `Makefile`：`make webapi` 切为 `cargo run --locked -p conflua-server`；`make migrate` 切为 `cargo run --locked -p conflua-cli -- migrate`（均透传 `CONFLUA_PROFILE=$(profile)`）；
     - 补齐 `crates/conflua-server/src/main.rs` 与 `crates/conflua-http/src/state.rs`（`AppConfig`）对 `.env.<profile>` / 环境变量的配置解析与相对 `path_root` 解析：`CONFLUA_DATA__DIRECTORY`、`CONFLUA_IMAGES__BACKEND`、`CONFLUA_IMAGES__LOCAL__DIRECTORY`、`CONFLUA_DATABASE__AUTO_MIGRATE`、`CONFLUA_REMOTE_ACCESS__VISIBLE`（保持无 `CONFLUA_PROFILE` 时容器与默认目录行为不变）。
  2. **本地 CLI 安装与卸载对等切至 Rust**：
     - 改造 `scripts/install_cli.py`（`make install [force=1]`）：以 `cargo build --release -p conflua-cli --locked` 编译并安装 Rust 可执行文件为 `conflua`（Windows 为 `conflua.exe`）；检测并卸载历史遗留 `uv tool conflua` shim 以防 `$PATH` 遮蔽；支持指纹增量跳过、`force=1` 强制重装与 Windows 进程占用提示；
     - 改造 `scripts/uninstall.py`（`make uninstall`）：移除 Rust 安装的 `conflua` 二进制（并兼容清理历史 `uv tool conflua`），保留插件与 marketplace 卸载逻辑及 `--dry-run`。
  3. **版本唯一真源迁至根 `Cargo.toml` 并解耦 `src/conflua` 导入**：
     - 确立根 `Cargo.toml` `[workspace.package].version` 为唯一版本真源；`desktop/Cargo.toml` 切为 `version.workspace = true`；
     - 新增轻量脚本辅助模块（位于 `scripts/`）承接原 `conflua.resources` 中的版本读取、插件清单版本校验与 marketplace 校验；移除 `scripts/desktop_build.py` 与 `tests/contract/conftest.py` 中的全部 `from conflua` / `import conflua`；
     - 更新 `scripts/version_calc.py` 与 `scripts/release.py` 从根 `Cargo.toml` 读取与校验版本；在 Flow 1.3 删除 `src/conflua/` 前，若 `src/conflua/__init__.py` 仍存在则作为可选从属文件同步更新，缺失时自动跳过。
  4. **单测与文档对齐**：更新 `tests/unit/packaging/`（含新增 `test_install_cli.py` 及适配 `test_version_calc.py`/`test_desktop_build.py`/`test_release.py`/`test_uninstall.py`）、`crates/conflua-server` 配置单测，以及 `Makefile` help、`README.md`、`README.en.md`、`docs/guide/releases.md`。
- **明确不纳入范围**：
  - 删除 `src/conflua/`、`packaging/tauri/backend.spec`、`alembic.ini` 或遗留 Python 后端单测（Flow 1.3）；
  - 替换 `plugins/conflua/hooks/export_session_id.py`（Flow 1.2）；
  - 修改 Tauri 桌面双进程 sidecar 架构与 `/local/desktop/*`（阶段二）。

## Acceptance criteria / 验收标准

- **A01（`make webapi` / `make migrate` 对等 Rust 化与数据隔离）**：`make webapi profile=debug` 启动 Rust `conflua-server`，按 `.env.debug` 正确解析 `CONFLUA_DATA__DIRECTORY`、`CONFLUA_IMAGES__BACKEND`/`CONFLUA_IMAGES__LOCAL__DIRECTORY`、`CONFLUA_DATABASE__AUTO_MIGRATE` 与 `CONFLUA_REMOTE_ACCESS__VISIBLE`（不写入 `~/.conflua`）；`make migrate profile=debug` 通过 Rust `conflua-cli migrate` 幂等完成迁移；`conflua-server` 配置解析有独立单测覆盖。
- **A02（`make install` / `make uninstall` 对等 Rust 化且零旧 shim 遮蔽）**：`make install` 安装 Rust `conflua` 并清理遗留 `uv tool conflua` shim，`conflua --version` 由 Rust 二进制输出且与根 `Cargo.toml` 一致；重复运行支持指纹跳过，`force=1` 强制重装；`make uninstall`（含 `--dry-run`）干净移除 Rust `conflua` 与插件/marketplace。
- **A03（版本真源迁至 `Cargo.toml` 且零 `src/conflua` 导入）**：`scripts/` 与 `tests/contract/conftest.py` 扫描零 `from conflua` / `import conflua`；`version_calc.py`、`desktop_build.py --check-version`、`release.py` 均以根 `Cargo.toml` 为真源，且在无 `src/conflua/__init__.py` 的隔离临时仓库单测中全部通过。
- **A04（全仓门禁不回归）**：`make check`、`make test`（含 `tests/unit/packaging` 与全量 `cargo test --workspace --locked`）及 `scripts/desktop_build.py --check-version` 全绿。
- **A05（文档口径一致）**：`Makefile` help、`README.md`、`README.en.md`、`docs/guide/releases.md` 与实现一致且 0 断链。

## Workload and decomposition / 工作量与拆分

- 单一计划实施（按 3 个连续步骤推进：① `conflua-server` 配置补齐与 `Makefile` 切流；② `install_cli.py`/`uninstall.py` Rust 化；③ 版本真源迁 `Cargo.toml` 与脚本解耦 + 测试文档收口），不拆分 `docs/task/`。

## Questions and decisions / 未决问题与决定

无未决项，全部关键决策已拍板：

- **D01（`src/conflua/__init__.py` 过渡期兼容）**：在 Flow 1.3 删除 `src/conflua/` 前，若该文件存在，`version_calc.py --no-dry-run` 与 `release.py` 将其作为可选从属文件同步更新；删除后自动跳过不报错。
- **D02（`make install` 安装目录与防遮蔽策略）**：目录优先级固定为 `CONFLUA_INSTALL_DIR` → 既有 `uv tool dir --bin`（如 `~/.local/bin`，复用现有 `$PATH`）→ `$CARGO_HOME/bin`（或 `~/.cargo/bin`）；安装前自动检测并执行 `uv tool uninstall conflua` 消除旧 Python shim 遮蔽。
- **D03（开发与安装构建配置）**：`make webapi` 与 `make migrate` 固定采用 `cargo run --locked`（debug 增量编译快）；`make install` 固定采用 `cargo build --release -p conflua-cli --locked`（确保终端与 MCP ~6ms 冷启）。
- **D04（`desktop/Cargo.toml` 版本继承）**：`desktop/Cargo.toml` 改为 `version.workspace = true`，`version_calc.py` 与 `desktop_build.py` 校验其继承自根 `Cargo.toml` `[workspace.package].version`，不再维护双份硬编码版本号。

## Risks and review / 风险与审查记录

- **风险**：
  1. 容器无 `CONFLUA_PROFILE` 部署时若显式配置 `CONFLUA_DATA__DIRECTORY`，须同时兼容绝对路径与相对 `path_root` 解析；
  2. Windows 上正在运行的 `conflua mcp` 进程会锁定 `conflua.exe`，替换/删除失败时须给出清晰关闭会话重试提示。
- **来源与审查**：属于 [Phase II 蓝图](../design/20270101-rust-tauri-phase2-roadmap.md) 阶段一 Flow 1.1，全部设计已拍板无待定项，待用户一次确认后自主推进 Plan → Implementation → Verification → Commit。
