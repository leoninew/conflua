# Plan / 计划：rust-dev-entrypoints-and-version-ssot

最后修改时间: 2027-01-01 00:46:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：[20270101-rust-dev-entrypoints-and-version-ssot.md](../intent/20270101-rust-dev-entrypoints-and-version-ssot.md)（`Accepted`）
- 所属频道与任务：`0SPX3FT540FPG` / `T1`（`0SPX3R17W0D9T`）
- 验收标准映射：`A01`–`A05`
- 工作目录与基线：`conflua-rust-phase2` worktree 根目录（分支 `conflua/rust-phase2`，基线 `b7d8fb50`）

## Technical decisions / 技术设计与决策

1. **`conflua-server` 开发配置对齐（`A01`）**：
   - 在 `crates/conflua-http/src/state.rs` 的 `AppConfig` 增加 `pub images_root: Option<PathBuf>`（默认 `None`，回退 `user_root.join("data").join("rooms")`）；
   - 在 `crates/conflua-server/src/main.rs` 抽取可单测的 `ServerRuntimeConfig::from_env_and_dotenv(...)`：
     - `CONFLUA_DATA__DIRECTORY`：显式配置时相对 `path_root` 解析并作为本次运行的 `data_root`（传给 `AppConfig.user_root`、`prepare_remote_access`、`start_live_runtimes_with_schema`）；当设置了 `CONFLUA_PROFILE` 且未显式配置 `CONFLUA_DATA__DIRECTORY` 时，默认 `path_root.join("data")` 以确保 `make webapi profile=debug` 彻底隔离于宿主机 `~/.conflua`；无 `CONFLUA_PROFILE` 且未设该变量时保持原 `default_user_data_root()`；
     - `CONFLUA_IMAGES__BACKEND`：默认 `"local"`，非 `"local"` 启动期 Fail-Fast（exit 2）；
     - `CONFLUA_IMAGES__LOCAL__DIRECTORY`：显式非空时相对 `path_root` 解析；留空时，若使用自定义/profile `data_root` 则为 `data_root.join("rooms")`，否则保持 `user_root.join("data").join("rooms")`；
     - `CONFLUA_DATABASE__AUTO_MIGRATE`：默认 `true`，支持布尔解析，非法值 Fail-Fast（exit 2），为 `false` 时跳过启动自动迁移；
     - `CONFLUA_REMOTE_ACCESS__VISIBLE`：显式设置时解析布尔（非法值 exit 2），未设置时默认 `true`（保持与既有 `conflua-server` 契约一致）；
     - `CONFLUA_STATIC__DIRECTORY`：显式设置时统一相对 `cwd` 解析（兼容容器 `WORKDIR /app` + `./static` 与 profile 调试模式）。
2. **版本唯一真源与脚本解耦（`A03`）**：
   - 确立根 `Cargo.toml` `[workspace.package].version` 为唯一版本真源；`desktop/Cargo.toml` `[package]` 改为 `version.workspace = true`（确保 `cargo check --workspace --locked` 不破坏 `Cargo.lock`）；
   - 新增独立脚本辅助模块 `scripts/project_meta.py`（纳入 `Makefile` 的 `MAINTAINED_SCRIPTS` 接受 `mypy`/`ruff` 门禁），仅使用 Python 标准库（`tomllib`/`json`/`pathlib`）提供：
     - `read_workspace_version(repo_root)`、`read_tauri_cargo_version(repo_root)`（支持 `version.workspace = true` 校验与显式 `version = "..."` 两种写法）；
     - `CONFLUA_MARKETPLACE`、`CONFLUA_PLUGIN_DIR`、`CONFLUA_PLUGIN_MANIFESTS`、`validate_conflua_plugin_versions`、`validate_conflua_marketplace`（与原 `src/conflua/resources.py` 100% 行为一致）；
   - 更新 `scripts/desktop_build.py`、`scripts/version_calc.py`、`scripts/release.py` 与 `tests/contract/conftest.py` 彻底移除 `from conflua` / `import conflua`；`version_calc.py` 仅要求根 `Cargo.toml` 存在，对 `desktop/Cargo.toml` 识别 `version.workspace = true`（无需覆盖写回）并对 `src/conflua/__init__.py` 做存在即同步、缺失自动跳过处理（`D01`）。
3. **本地 CLI 安装与卸载 Rust 化（`A02`）**：
   - 改造 `scripts/install_cli.py`：
     - 目标目录按 `D02` 优先级：`--install-dir` / `CONFLUA_INSTALL_DIR` → `uv tool dir --bin`（如 `~/.local/bin`）→ `$CARGO_HOME/bin` → `~/.cargo/bin`；
     - 目标文件名：Windows `conflua.exe`、POSIX `conflua`；
     - 安装前检测遗留 `uv tool conflua`，存在则先执行 `uv tool uninstall conflua` 避免旧 Python shim 遮蔽；
     - 使用 `cargo build --release -p conflua-cli --locked` 编译产出 `target/release/conflua-cli[.exe]`，结合已安装二进制 SHA-256 与源码指纹（或最新编译产物对比）在非 `--force` 且最新时跳过重建；原子写入临时文件并 `os.replace`（POSIX 设 `0o755`，Windows 遇 `PermissionError` 输出关闭运行中 `conflua mcp` 会话提示）；写入轻量安装记录避免误删非本工具二进制；
   - 改造 `scripts/uninstall.py`：移除 Rust 安装的 `conflua[.exe]` 并兼容卸载历史遗留 `uv tool conflua`；解除对 `pyproject.toml` 的硬依赖；完整保留插件与 marketplace 卸载流程及 `--dry-run`。
4. **`Makefile` 入口切换（`A01`/`A02`/`A05`）**：
   - `make webapi` → `cargo run --locked -p conflua-server`；
   - `make migrate` → `cargo run --locked -p conflua-cli -- migrate`；
   - `MAINTAINED_SCRIPTS` 加入 `scripts/project_meta.py`；同步更新 `help` 文案。

## Implementation steps / 实施步骤

1. **后端配置与 `Makefile` 切流**：
   - 修改 `crates/conflua-http/src/state.rs`、`crates/conflua-server/src/main.rs` 并补充配置解析 Rust 单元测试；
   - 更新 `Makefile` 的 `webapi`、`migrate`、`MAINTAINED_SCRIPTS` 与 `help`。
2. **版本真源与脚本解耦**：
   - 修改 `desktop/Cargo.toml` 使用 `version.workspace = true`；
   - 新增 `scripts/project_meta.py`；
   - 改造 `scripts/version_calc.py`、`scripts/desktop_build.py`、`scripts/release.py`、`tests/contract/conftest.py` 清零 `from conflua` / `import conflua`。
3. **`install_cli.py` / `uninstall.py` Rust 化、测试与文档收口**：
   - 改造 `scripts/install_cli.py` 与 `scripts/uninstall.py`；
   - 新增 `tests/unit/packaging/test_install_cli.py`，更新 `test_version_calc.py`、`test_desktop_build.py`、`test_release.py`、`test_uninstall.py`（含无 `src/conflua/__init__.py` 场景）；
   - 更新 `README.md`、`README.en.md`、`docs/guide/releases.md`。

## Checks and review / 检查与审查记录

- 必跑质量门禁（全部在 `conflua-rust-phase2` worktree 根目录执行）：
  - `make check`
  - `make test`
  - `uv run --locked --no-sync python scripts/desktop_build.py --check-version`
  - `uv run --locked --no-sync python scripts/version_calc.py`
  - `grep -rnE "from conflua|import conflua" scripts/ tests/contract/conftest.py`（须为空）
  - 隔离目录实测 `scripts/install_cli.py --install-dir <tmp>` 与 `scripts/uninstall.py --dry-run`、以及 `cargo run --locked -p conflua-cli -- migrate` 隔离验证
  - `git diff --check`
